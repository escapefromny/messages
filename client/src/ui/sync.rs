//! Background daemon polling, message/media fetching, and SSE event handling.

use std::sync::Arc;

use gpui::{Context, Image, ImageFormat};

use crate::api::{Conversation, DaemonEvent, Message};
use crate::ui::event_decode::{
    apply_status_payload, decode_one_or_many, extract_deleted_message_id,
    resolve_preview_fetch_url, upsert_message_in_list,
};
use crate::ui::history::{PAGE_SIZE, belongs_in_list};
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
            if let Ok((health_res, conv_res)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    app.loading = false;
                    let health_ok = health_res.is_ok();
                    let conv_ok = conv_res.is_ok();
                    match health_res {
                        Ok(h) => app.health = h,
                        Err(err) => app.error_banner = Some(format!("Daemon unreachable: {err}")),
                    }
                    match conv_res {
                        Ok(list) => {
                            if health_ok
                                && conv_ok
                                && app.error_banner.as_deref().is_some_and(|e| {
                                    e.starts_with("Daemon unreachable:")
                                        || e.starts_with("Failed to load threads:")
                                })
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
                        } else if app.synced_ranges.get(&conv_id) != read_in.as_ref() {
                            // Read before another fetch synced this thread, so it may lack what
                            // that brought. The next poll reads it again.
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

    pub(crate) fn handle_daemon_event(&mut self, evt: DaemonEvent, cx: &mut Context<Self>) {
        if evt.seq > self.health.latest_seq {
            self.health.latest_seq = evt.seq;
        }
        match evt.kind.as_str() {
            "status" => {
                apply_status_payload(&mut self.health, &evt.payload);
                cx.notify();
            }
            "conversation" => {
                let convs = decode_one_or_many::<Conversation>(evt.payload);
                if !convs.is_empty() {
                    for conv in convs {
                        for pt in &conv.participants {
                            if !pt.is_me && !pt.avatar_url.is_empty() {
                                self.ensure_media_url(
                                    pt.avatar_url.clone(),
                                    "image/jpeg".to_owned(),
                                    cx,
                                );
                            }
                        }
                        if let Some(existing) =
                            self.conversations.iter_mut().find(|c| c.id == conv.id)
                        {
                            *existing = conv;
                        } else {
                            self.conversations.insert(0, conv);
                        }
                    }
                    self.conversations
                        .sort_by_key(|c| std::cmp::Reverse(c.last_message_at_ms));
                    cx.notify();
                }
            }
            "conversation_deleted" => {
                if let Some(id) = evt.payload.get("id").and_then(|v| v.as_str()) {
                    self.conversations.retain(|c| c.id != id);
                    self.messages.remove(id);
                    self.older_pages.remove(id);
                    self.synced_ranges.remove(id);
                    self.last_read.remove(id);
                    if self.selected_id.as_deref() == Some(id) {
                        self.selected_id = self.conversations.first().map(|c| c.id.clone());
                    }
                    cx.notify();
                }
            }
            "message" => {
                let msgs = decode_one_or_many::<Message>(evt.payload);
                if !msgs.is_empty() {
                    self.ensure_media_for_messages(&msgs, cx);
                    self.ensure_link_previews_for_messages(&msgs, cx);
                    for msg in msgs {
                        if !msg.tmp_id.is_empty()
                            && msg.id != msg.tmp_id
                            && self.selected_message_id.as_deref() == Some(msg.tmp_id.as_str())
                        {
                            self.selected_message_id = Some(msg.id.clone());
                        }
                        let conv_id = msg.conversation_id.clone();
                        let is_active = self.selected_id.as_deref() == Some(conv_id.as_str());
                        let near_bottom = self.is_near_bottom();
                        let list = self.messages.entry(conv_id).or_default();
                        if !belongs_in_list(list, &msg) {
                            continue;
                        }
                        if upsert_message_in_list(list, msg) && is_active && near_bottom {
                            self.scroll_to_bottom_pending = true;
                        }
                    }
                    cx.notify();
                }
            }
            "message_deleted" => {
                if let Some(mid) = extract_deleted_message_id(&evt.payload) {
                    for list in self.messages.values_mut() {
                        list.retain(|m| m.id != mid);
                    }
                    if self.selected_message_id.as_deref() == Some(mid) {
                        self.selected_message_id = None;
                    }
                    cx.notify();
                }
            }
            "contacts_updated" => {
                self.spawn_fetch_contacts(false, cx);
            }
            _ => {}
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
