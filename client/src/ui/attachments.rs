//! Files waiting in the composer: reading them, sending them, and taking them back out.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, ensure};
use gpui::{Context, Focusable, Image, ImageFormat, PathPromptOptions, Window};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};

use crate::ui::MessagesApp;

/// What Google Messages accepts for an RCS chat.
const MAX_BYTES: u64 = 100 * 1024 * 1024;
/// Twice the size a thumbnail is drawn at, for high density screens.
const THUMBNAIL_PIXELS: u32 = 256;

#[derive(Clone, Debug)]
pub(crate) struct DraftAttachment {
    pub(crate) file_name: String,
    pub(crate) data: Arc<Vec<u8>>,
    /// Missing for files that are not pictures, and for pictures we can't decode.
    pub(crate) thumbnail: Option<Arc<Image>>,
    mime_type: String,
    dimensions: Option<(u32, u32)>,
}

impl DraftAttachment {
    fn read(path: &Path) -> anyhow::Result<Self> {
        let file_name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
            .into_owned();
        let meta = fs::metadata(path).with_context(|| format!("can't read {file_name}"))?;
        ensure!(meta.is_file(), "{file_name} is not a file");
        ensure!(meta.len() > 0, "{file_name} is empty");
        ensure!(meta.len() <= MAX_BYTES, "{file_name} is larger than 100 MB");
        let data = fs::read(path).with_context(|| format!("can't read {file_name}"))?;

        let mime_type = mime_type(path, &data);
        let (dimensions, thumbnail) = mime_type
            .starts_with("image/")
            .then(|| preview(&data))
            .flatten()
            .unzip();
        Ok(Self {
            file_name,
            data: Arc::new(data),
            thumbnail: thumbnail.map(Arc::new),
            mime_type,
            dimensions,
        })
    }

    fn to_input(&self) -> grcs::AttachmentInput {
        let (name, mime) = (self.file_name.as_str(), self.mime_type.as_str());
        let mut input = grcs::AttachmentInput::new(name, mime, self.data.to_vec());
        (input.width, input.height) = self.dimensions.unzip();
        input
    }
}

fn mime_type(path: &Path, data: &[u8]) -> String {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let known = match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "3gp" => "video/3gpp",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "amr" => "audio/amr",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" => "text/plain",
        "html" | "htm" => "text/html",
        "vcf" => "text/vcard",
        "ics" => "text/calendar",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "apk" => "application/vnd.android.package-archive",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    image::guess_format(data)
        .map_or("application/octet-stream", |format| format.to_mime_type())
        .to_owned()
}

/// The size a picture is shown at, and a small version of it.
fn preview(data: &[u8]) -> Option<((u32, u32), Image)> {
    let reader = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    // Phones store photos as the sensor saw them, with a note on how to turn them.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    let mut png = Cursor::new(Vec::new());
    picture
        .thumbnail(THUMBNAIL_PIXELS, THUMBNAIL_PIXELS)
        .to_rgba8()
        .write_to(&mut png, image::ImageFormat::Png)
        .ok()?;
    let thumbnail = Image::from_bytes(ImageFormat::Png, png.into_inner());
    Some(((picture.width(), picture.height()), thumbnail))
}

/// Sends each attachment as a message of its own. The first one carries the reply and the last one
/// the text. An error comes with the attachments that were not sent; the text was not either.
pub(crate) fn send_each(
    mut attachments: Vec<DraftAttachment>,
    text: &str,
    reply_to_id: Option<&str>,
    mut send: impl FnMut(grcs::AttachmentInput) -> anyhow::Result<()>,
) -> Result<(), (Vec<DraftAttachment>, anyhow::Error)> {
    let last = attachments.len().saturating_sub(1);
    for at in 0..attachments.len() {
        let mut input = attachments[at].to_input();
        if at == 0 {
            input.reply_to_message_id = reply_to_id.map(str::to_owned);
        }
        if at == last && !text.is_empty() {
            input.caption = Some(text.to_owned());
        }
        if let Err(err) = send(input) {
            return Err((attachments.split_off(at), err));
        }
    }
    Ok(())
}

impl MessagesApp {
    /// Reads files in the background and puts them in the composer, in order.
    pub(crate) fn attach_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        self.attachments_loading += paths.len();
        self.keep_bottom_in_view();
        let handle = self.composer.read(cx).focus_handle(cx).clone();
        handle.focus(window, cx);
        cx.notify();

        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            for path in paths {
                let _ = tx.send_blocking(DraftAttachment::read(&path));
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    app.attachments_loading -= 1;
                    match res {
                        Ok(attachment) => app.attachments.push(attachment),
                        Err(err) => app.error_banner = Some(format!("Can't attach: {err}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(res) = picked.await else {
                return;
            };
            let _ = this.update_in(cx, |app, window, cx| match res {
                Ok(paths) => app.attach_files(paths.unwrap_or_default(), window, cx),
                Err(err) => {
                    app.error_banner = Some(format!("Can't open the file picker: {err}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn remove_attachment(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.attachments.len() {
            self.attachments.remove(index);
            cx.notify();
        }
    }

    /// The tray takes room from the messages, so the newest one would slide under it.
    fn keep_bottom_in_view(&mut self) {
        if self.is_near_bottom() {
            self.scroll_to_bottom_pending = true;
        }
    }
}

#[cfg(test)]
#[path = "attachments_tests.rs"]
mod tests;
