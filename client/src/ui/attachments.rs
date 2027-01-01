//! Files waiting in the composer: putting them in, taking them out, and sending them.

use std::path::PathBuf;

use gpui::{ClipboardEntry, ClipboardItem, Context, Focusable, PathPromptOptions, Window};

use crate::ui::MessagesApp;
use crate::ui::attachment_file::{DraftAttachment, Source};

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
    /// Attaches files to the selected thread.
    pub(crate) fn attach_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(thread_id) = self.selected_id.clone() {
            let sources = paths.into_iter().map(Source::File).collect();
            self.attach(thread_id, sources, window, cx);
        }
    }

    /// Attaches the files or pictures on the clipboard. Returns false for anything else. Programs
    /// offer a picture of copied text too, so text wins over pictures.
    pub(crate) fn paste_attachments(
        &mut self,
        clipboard: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(thread_id) = self.selected_id.clone() else {
            return false;
        };
        let (mut files, mut pictures, mut has_text) = (Vec::new(), Vec::new(), false);
        for entry in clipboard.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => {
                    files.extend(paths.paths().iter().cloned().map(Source::File));
                }
                ClipboardEntry::Image(image) => pictures.push(Source::Pasted(image.clone())),
                ClipboardEntry::String(_) => has_text = true,
            }
        }
        let sources = match (files.is_empty(), has_text) {
            (false, _) => files,
            (true, false) => pictures,
            (true, true) => Vec::new(),
        };
        let found = !sources.is_empty();
        self.attach(thread_id, sources, window, cx);
        found
    }

    /// Reads attachments in the background and adds them to a thread's draft, in order.
    fn attach(
        &mut self,
        thread_id: String,
        sources: Vec<Source>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            return;
        }
        self.draft_mut(&thread_id).loading += sources.len();
        if self.selected_id.as_ref() == Some(&thread_id) {
            self.keep_bottom_in_view();
            let handle = self.composer.read(cx).focus_handle(cx).clone();
            handle.focus(window, cx);
        }
        cx.notify();

        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            for source in sources {
                let _ = tx.send_blocking(source.read());
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    // The thread may have been deleted in the meantime.
                    let Some(draft) = app.drafts.get_mut(&thread_id) else {
                        return;
                    };
                    draft.loading = draft.loading.saturating_sub(1);
                    match res {
                        Ok(attachment) => draft.attachments.push(attachment),
                        Err(err) => app.error_banner = Some(format!("Can't attach: {err}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.selected_id.clone() else {
            return;
        };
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
                Ok(paths) => {
                    let paths = paths.unwrap_or_default();
                    let sources = paths.into_iter().map(Source::File).collect();
                    app.attach(thread_id, sources, window, cx);
                }
                Err(err) => {
                    app.error_banner = Some(format!("Can't open the file picker: {err}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Takes an attachment out of the selected thread's draft.
    pub(crate) fn remove_attachment(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(thread_id) = self.selected_id.as_ref() else {
            return;
        };
        if let Some(draft) = self.drafts.get_mut(thread_id)
            && index < draft.attachments.len()
        {
            draft.attachments.remove(index);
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
