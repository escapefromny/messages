//! Background daemon polling, message/media fetching, and SSE event handling.

use std::sync::Arc;

use gpui::{Context, Image, ImageFormat};

use crate::api::{Conversation, DaemonEvent, Message};
use crate::ui::links;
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
        let (tx, rx) = async_channel::bounded(1);
        let id = conv_id.clone();
        std::thread::spawn(move || {
            let res = client.fetch_messages(&id, 50);
            let _ = tx.send_blocking((id, res));
        });
        cx.spawn(async move |this, cx| {
            if let Ok((id, res)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    if app
                        .thread_loading_since
                        .as_ref()
                        .is_some_and(|(lid, _)| lid == &id)
                    {
                        app.thread_loading_since = None;
                    }
                    if let Ok(list) = res {
                        let prev_latest = app
                            .messages
                            .get(&id)
                            .and_then(|m| m.first())
                            .map(|m| m.id.clone());
                        let next_latest = list.first().map(|m| m.id.clone());
                        let has_new = prev_latest.is_some() && next_latest != prev_latest;
                        let was_uncached = !app.messages.contains_key(&id);

                        if let Some(latest) = next_latest
                            && let Some(conv) = app.conversations.iter_mut().find(|c| c.id == id)
                            && conv.unread
                        {
                            conv.unread = false;
                            let client = app.client.clone();
                            let conv_id = id.clone();
                            std::thread::spawn(move || {
                                let _ = client.mark_read(&conv_id, &latest);
                            });
                        }
                        if app.selected_id.as_deref() == Some(id.as_str())
                            && ((scroll_on_load && was_uncached)
                                || (scroll_on_load && app.is_near_bottom())
                                || (has_new && app.is_near_bottom()))
                        {
                            app.scroll_to_bottom_pending = true;
                        }
                        app.ensure_media_for_messages(&list, cx);
                        app.ensure_link_previews_for_messages(&list, cx);
                        app.messages.insert(id, list);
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
            if let Some(lp) = msg.link_preview.as_ref() {
                if !lp.image_url.is_empty() {
                    self.ensure_media_url(lp.image_url.clone(), "image/jpeg".to_owned(), cx);
                }
                continue;
            }
            let Some(url) = links::first_url(&msg.text) else {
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
                if let Some(st) = evt.payload.get("state").and_then(|v| v.as_str()) {
                    self.health.state = st.to_owned();
                }
                if let Some(d) = evt.payload.get("detail").and_then(|v| v.as_str()) {
                    self.health.detail = d.to_owned();
                }
                if let Some(acc) = evt.payload.get("account").and_then(|v| v.as_str())
                    && !acc.is_empty()
                {
                    self.health.account = acc.to_owned();
                }
                cx.notify();
            }
            "conversation" => {
                if let Ok(conv) = serde_json::from_value::<Conversation>(evt.payload) {
                    for pt in &conv.participants {
                        if !pt.is_me && !pt.avatar_url.is_empty() {
                            self.ensure_media_url(
                                pt.avatar_url.clone(),
                                "image/jpeg".to_owned(),
                                cx,
                            );
                        }
                    }
                    if let Some(existing) = self.conversations.iter_mut().find(|c| c.id == conv.id)
                    {
                        *existing = conv;
                    } else {
                        self.conversations.insert(0, conv);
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
                    if self.selected_id.as_deref() == Some(id) {
                        self.selected_id = self.conversations.first().map(|c| c.id.clone());
                    }
                    cx.notify();
                }
            }
            "message" => {
                if let Ok(msg) = serde_json::from_value::<Message>(evt.payload) {
                    self.ensure_media_for_messages(std::slice::from_ref(&msg), cx);
                    self.ensure_link_previews_for_messages(std::slice::from_ref(&msg), cx);
                    let list = self.messages.entry(msg.conversation_id.clone()).or_default();
                    if let Some(existing) = list.iter_mut().find(|m| m.id == msg.id) {
                        *existing = msg;
                    } else {
                        let is_active =
                            self.selected_id.as_deref() == Some(msg.conversation_id.as_str());
                        list.insert(0, msg);
                        list.sort_by_key(|m| std::cmp::Reverse(m.timestamp_ms));
                        if is_active && self.is_near_bottom() {
                            self.scroll_to_bottom_pending = true;
                        }
                    }
                    cx.notify();
                }
            }
            "message_deleted" => {
                if let Some(mid) = evt.payload.get("message_id").and_then(|v| v.as_str()) {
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
