//! Background polling and message/media fetching.

use std::sync::Arc;

use gpui::{Context, Image, ImageFormat};

use crate::api::Message;
use crate::ui::history::PAGE_SIZE;
use crate::ui::updates::resolve_preview_fetch_url;
use crate::ui::{LinkPreviewState, MediaState, MessagesApp};

impl MessagesApp {
    pub(crate) fn spawn_fetch_contacts(&self, refresh: bool, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let res = client.list_contacts("", refresh);
            let _ = tx.send_blocking(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(list)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    for c in &list {
                        if !c.avatar_url.is_empty() {
                            app.ensure_media_url(
                                c.avatar_url.clone(),
                                "image/jpeg".to_owned(),
                                cx,
                            );
                        }
                    }
                    app.contacts = list;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn spawn_refresh(&self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let health = client.health();
            let convs = client.list_conversations(50);
            let _ = tx.send_blocking((health, convs));
        });
        cx.spawn(async move |this, cx| {
            if let Ok((health, conv_res)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    app.loading = false;
                    app.health = health;
                    match conv_res {
                        Ok(list) => {
                            if app
                                .error_banner
                                .as_deref()
                                .is_some_and(|e| e.starts_with("Failed to load threads:"))
                            {
                                app.error_banner = None;
                            }
                            let first_id = list.first().map(|c| c.id.clone());
                            for conv in &list {
                                for pt in &conv.participants {
                                    if !pt.is_me && !pt.avatar_url.is_empty() {
                                        app.ensure_media_url(
                                            pt.avatar_url.clone(),
                                            "image/jpeg".to_owned(),
                                            cx,
                                        );
                                    }
                                }
                            }
                            app.conversations = list;
                            if app.selected_id.is_none()
                                && let Some(id) = first_id
                            {
                                app.select_conversation(id, cx);
                            }
                        }
                        Err(err) => {
                            if app.error_banner.is_none() {
                                app.error_banner = Some(format!("Failed to load threads: {err}"));
                            }
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn spawn_fetch_messages(
        &self,
        conv_id: String,
        scroll_on_load: bool,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(2);
        let id = conv_id.clone();
        let read_in = self.synced_ranges.get(&conv_id).cloned();
        std::thread::spawn(move || {
            let _ = tx.send_blocking((client.fetch_messages(&id, PAGE_SIZE), false));
            // Local messages show at once; the phone's follow when this thread needs a sync.
            if let Ok(Some(synced)) = client.sync_messages(&id, PAGE_SIZE) {
                let _ = tx.send_blocking((Ok(synced), true));
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok((res, synced)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    if app
                        .thread_loading_since
                        .as_ref()
                        .is_some_and(|(lid, _)| *lid == conv_id)
                    {
                        app.thread_loading_since = None;
                    }
                    if let Ok(newest) = res {
                        if synced {
                            app.extend_synced_range(&conv_id, &newest);
                        } else if app.is_outdated(&conv_id, read_in.as_ref()) {
                            return;
                        }
                        app.apply_newest_page(conv_id.clone(), newest, scroll_on_load, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn ensure_media_for_messages(&mut self, list: &[Message], cx: &mut Context<Self>) {
        for msg in list {
            for att in &msg.attachments {
                if !att.mime_type.starts_with("image/") || att.url.is_empty() {
                    continue;
                }
                self.ensure_media_url(att.url.clone(), att.mime_type.clone(), cx);
            }
        }
    }

    pub(crate) fn ensure_media_url(
        &mut self,
        url: String,
        fallback_mime: String,
        cx: &mut Context<Self>,
    ) {
        if url.is_empty() || self.media.contains_key(&url) {
            return;
        }
        self.media.insert(url.clone(), MediaState::Loading);

        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        let req_url = url.clone();
        std::thread::spawn(move || {
            let res = client.fetch_media(&req_url);
            let _ = tx.send_blocking((req_url, res));
        });
        cx.spawn(async move |this, cx| {
            if let Ok((key, res)) = rx.recv().await {
                let state = match res {
                    Ok((ct, bytes)) => {
                        let mime = if ct.is_empty() {
                            fallback_mime.as_str()
                        } else {
                            ct.as_str()
                        };
                        match image_format_from_mime(mime) {
                            Some(fmt) => MediaState::Ready(Arc::new(Image::from_bytes(fmt, bytes))),
                            None => MediaState::Failed,
                        }
                    }
                    Err(_) => MediaState::Failed,
                };
                let is_ready = matches!(state, MediaState::Ready(_));
                let _ = this.update(cx, |app, cx| {
                    if is_ready && app.is_near_bottom() {
                        app.scroll_to_bottom_pending = true;
                    }
                    app.media.insert(key, state);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn ensure_link_previews_for_messages(
        &mut self,
        list: &[Message],
        cx: &mut Context<Self>,
    ) {
        for msg in list {
            if let Some(lp) = msg.link_preview.as_ref()
                && !lp.image_url.is_empty()
            {
                self.ensure_media_url(lp.image_url.clone(), "image/jpeg".to_owned(), cx);
                continue;
            }
            let Some(url) = resolve_preview_fetch_url(msg) else {
                continue;
            };
            if self.link_previews.contains_key(&url) {
                continue;
            }
            self.link_previews.insert(url.clone(), LinkPreviewState::Loading);
            let client = self.client.clone();
            let (tx, rx) = async_channel::bounded(1);
            let req_url = url.clone();
            std::thread::spawn(move || {
                let res = client.fetch_link_preview(&req_url);
                let _ = tx.send_blocking((req_url, res));
            });
            cx.spawn(async move |this, cx| {
                if let Ok((key, res)) = rx.recv().await {
                    let _ = this.update(cx, |app, cx| {
                        match res {
                            Ok(preview) => {
                                let has_content = !preview.title.is_empty()
                                    || !preview.description.is_empty()
                                    || !preview.image_url.is_empty();
                                if !preview.image_url.is_empty() {
                                    app.ensure_media_url(
                                        preview.image_url.clone(),
                                        "image/jpeg".to_owned(),
                                        cx,
                                    );
                                }
                                if has_content && app.is_near_bottom() {
                                    app.scroll_to_bottom_pending = true;
                                }
                                app.link_previews
                                    .insert(key, LinkPreviewState::Ready(preview));
                            }
                            Err(_) => {
                                app.link_previews.insert(key, LinkPreviewState::Failed);
                            }
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }
}

pub(crate) fn image_format_from_mime(mime: &str) -> Option<ImageFormat> {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" | "image/jpg" => Some(ImageFormat::Jpeg),
        "image/webp" => Some(ImageFormat::Webp),
        "image/gif" => Some(ImageFormat::Gif),
        "image/svg+xml" => Some(ImageFormat::Svg),
        "image/bmp" => Some(ImageFormat::Bmp),
        "image/tiff" => Some(ImageFormat::Tiff),
        "image/x-icon" | "image/vnd.microsoft.icon" => Some(ImageFormat::Ico),
        _ => None,
    }
}
