//! Root GPUI view wiring libadwaita appearance, daemon HTTP calls, and SSE events.

mod bubble;
mod composer;
mod context_menu;
mod format;
mod sidebar;
mod thread;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable, Image, ImageFormat,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Point, Render, Styled,
    Window, div, prelude::FluentBuilder,
};

use crate::adwaita::{Appearance, read_appearance, watch_appearance};
use crate::api::{Conversation, DaemonEvent, Health, Message};
use crate::http::{DaemonClient, spawn_event_stream};
use gpui_component::input::{InputEvent, TextareaState};
use gpui_component::message_scroller::MessageScrollerState;

#[derive(Clone)]
pub(crate) enum MediaState {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

pub struct MessagesApp {
    pub(crate) appearance: Appearance,
    pub(crate) client: DaemonClient,
    pub(crate) health: Health,
    pub(crate) conversations: Vec<Conversation>,
    pub(crate) selected_id: Option<String>,
    pub(crate) messages: HashMap<String, Vec<Message>>,
    pub(crate) media: HashMap<String, MediaState>,
    pub(crate) selected_message_id: Option<String>,
    pub(crate) context_menu: Option<context_menu::ContextMenuState>,
    pub(crate) replying_to: Option<Message>,
    pub(crate) composer: Entity<TextareaState>,
    pub(crate) loading: bool,
    pub(crate) error_banner: Option<String>,
    pub(crate) scroller: Entity<MessageScrollerState>,
    last_placeholder: &'static str,
    fast_poll_until: Option<Instant>,
    last_poll_at: Instant,
    focus_handle: FocusHandle,
}

impl Focusable for MessagesApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MessagesApp {
    pub fn new(daemon_url: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let appearance = read_appearance();
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 5)
                .soft_wrap(true)
                .submit_on_enter(true)
                .placeholder("Message...")
        });
        cx.subscribe_in(&composer, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { shift: false, .. } => this.send_draft(window, cx),
                _ => {}
            }
        })
        .detach();
        let client = DaemonClient::new(daemon_url.clone());

        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        let app = Self {
            appearance,
            client,
            health: Health::default(),
            conversations: Vec::new(),
            selected_id: None,
            messages: HashMap::new(),
            media: HashMap::new(),
            selected_message_id: None,
            context_menu: None,
            replying_to: None,
            composer,
            loading: true,
            error_banner: None,
            scroller,
            last_placeholder: "Message...",
            fast_poll_until: None,
            last_poll_at: Instant::now(),
            focus_handle,
        };

        let rx_theme = watch_appearance();
        cx.spawn(async move |this, cx| {
            while let Ok(next) = rx_theme.recv().await {
                if this
                    .update(cx, |app, cx| {
                        let pal = next.palette;
                        app.appearance = next;
                        crate::theme_sync::apply(&pal, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let rx_sse = spawn_event_stream(daemon_url, 0);
        cx.spawn(async move |this, cx| {
            while let Ok(evt) = rx_sse.recv().await {
                if this
                    .update(cx, |app, cx| {
                        app.handle_daemon_event(evt, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        // 1s ticker: poll every 1s during the post-send burst, otherwise every 5s.
        let (poll_tx, poll_rx) = async_channel::bounded::<()>(1);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if poll_tx.is_closed() {
                    return;
                }
                let _ = poll_tx.try_send(());
            }
        });
        cx.spawn(async move |this, cx| {
            while poll_rx.recv().await.is_ok() {
                if this
                    .update(cx, |app, cx| {
                        let now = Instant::now();
                        let fast = app.fast_poll_until.is_some_and(|until| now < until);
                        if !fast {
                            app.fast_poll_until = None;
                        }
                        if fast || now.duration_since(app.last_poll_at) >= Duration::from_secs(5) {
                            app.last_poll_at = now;
                            app.spawn_refresh(cx);
                            if let Some(id) = app.selected_id.clone() {
                                app.spawn_fetch_messages(id, false, cx);
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        app.spawn_refresh(cx);
        app
    }

    pub(crate) fn active_conversation(&self) -> Option<&Conversation> {
        let id = self.selected_id.as_deref()?;
        self.conversations.iter().find(|c| c.id == id)
    }

    pub(crate) fn composer_is_empty(&self, cx: &gpui::App) -> bool {
        self.composer.read(cx).value().trim().is_empty()
    }

    fn spawn_refresh(&self, cx: &mut Context<Self>) {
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
                    match health_res {
                        Ok(h) => app.health = h,
                        Err(err) => app.error_banner = Some(format!("Daemon unreachable: {err}")),
                    }
                    match conv_res {
                        Ok(list) => {
                            let first_id = list.first().map(|c| c.id.clone());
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

    pub(crate) fn select_conversation(&mut self, conv_id: String, cx: &mut Context<Self>) {
        self.selected_id = Some(conv_id.clone());
        self.selected_message_id = None;
        self.context_menu = None;
        self.replying_to = None;
        let len = self.messages.get(&conv_id).map_or(0, Vec::len);
        self.scroller.update(cx, |s, cx| {
            s.reset(len, cx);
            s.scroll_to_end(cx);
        });
        cx.notify();
        self.spawn_fetch_messages(conv_id, true, cx);
    }

    fn spawn_fetch_messages(&self, conv_id: String, scroll_on_load: bool, cx: &mut Context<Self>) {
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
                    if let Ok(list) = res {
                        let prev_latest = app
                            .messages
                            .get(&id)
                            .and_then(|m| m.first())
                            .map(|m| m.id.clone());
                        let next_latest = list.first().map(|m| m.id.clone());
                        let has_new = next_latest != prev_latest;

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
                        let is_selected = app.selected_id.as_deref() == Some(id.as_str());
                        let new_len = list.len();
                        app.ensure_media_for_messages(&list, cx);
                        app.messages.insert(id, list);
                        if is_selected {
                            app.scroller.update(cx, |s, cx| {
                                if s.item_count() != new_len || scroll_on_load {
                                    let follow = scroll_on_load || has_new || s.is_following_tail();
                                    s.reset(new_len, cx);
                                    if follow {
                                        s.scroll_to_end(cx);
                                    }
                                } else {
                                    s.remeasure(cx);
                                }
                            });
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn ensure_media_for_messages(&mut self, list: &[Message], cx: &mut Context<Self>) {
        for msg in list {
            for att in &msg.attachments {
                if !att.mime_type.starts_with("image/") || att.url.is_empty() {
                    continue;
                }
                if self.media.contains_key(&att.url) {
                    continue;
                }
                let url = att.url.clone();
                let fallback_mime = att.mime_type.clone();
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
                        let _ = this.update(cx, |app, cx| {
                            app.media.insert(key, state);
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
        }
    }

    pub(crate) fn takeover(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send_blocking(client.takeover_session());
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(h) => {
                            app.health = h;
                            app.error_banner = None;
                            app.spawn_refresh(cx);
                        }
                        Err(err) => app.error_banner = Some(format!("Takeover failed: {err}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn send_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conv_id) = self.selected_id.clone() else {
            return;
        };
        let text = self.composer.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let reply_to_id = self.replying_to.take().map(|m| m.id);
        self.composer
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();

        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        let id = conv_id.clone();
        std::thread::spawn(move || {
            let res = client.send_message(&id, &text, reply_to_id.as_deref());
            let _ = tx.send_blocking((id, res));
        });
        cx.spawn(async move |this, cx| {
            if let Ok((id, res)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(_) => {
                            let now = Instant::now();
                            app.fast_poll_until = Some(now + Duration::from_secs(10));
                            app.last_poll_at = now;
                            app.spawn_fetch_messages(id, true, cx);
                            app.spawn_refresh(cx);
                        }
                        Err(err) => app.error_banner = Some(format!("Send failed: {err}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn handle_daemon_event(&mut self, evt: DaemonEvent, cx: &mut Context<Self>) {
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
                cx.notify();
            }
            "conversation" => {
                if let Ok(conv) = serde_json::from_value::<Conversation>(evt.payload) {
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
            "message" => {
                if let Ok(msg) = serde_json::from_value::<Message>(evt.payload) {
                    let list = self.messages.entry(msg.conversation_id.clone()).or_default();
                    if let Some(existing) = list.iter_mut().find(|m| m.id == msg.id) {
                        *existing = msg;
                    } else {
                        let is_active =
                            self.selected_id.as_deref() == Some(msg.conversation_id.as_str());
                        list.insert(0, msg);
                        list.sort_by_key(|m| std::cmp::Reverse(m.timestamp_ms));
                        let new_len = list.len();
                        if is_active {
                            self.scroller.update(cx, |s, cx| {
                                let follow = s.is_following_tail();
                                s.reset(new_len, cx);
                                if follow {
                                    s.scroll_to_end(cx);
                                }
                            });
                        }
                    }
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    pub(crate) fn find_message(&self, msg_id: &str) -> Option<&Message> {
        let conv_id = self.selected_id.as_deref()?;
        self.messages
            .get(conv_id)?
            .iter()
            .find(|m| m.id == msg_id)
    }

    pub(crate) fn select_message(
        &mut self,
        msg_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_message_id = Some(msg_id);
        self.context_menu = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn open_context_menu(
        &mut self,
        msg_id: String,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_message_id = Some(msg_id.clone());
        self.context_menu = Some(context_menu::ContextMenuState {
            message_id: msg_id,
            position,
        });
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn start_reply(
        &mut self,
        msg: Message,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replying_to = Some(msg);
        self.context_menu = None;
        let handle = self.composer.read(cx).focus_handle(cx).clone();
        handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        if self.replying_to.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn delete_message(&mut self, msg_id: String, cx: &mut Context<Self>) {
        self.context_menu = None;
        if self.selected_message_id.as_deref() == Some(msg_id.as_str()) {
            self.selected_message_id = None;
        }
        if let Some(conv_id) = &self.selected_id
            && let Some(list) = self.messages.get_mut(conv_id)
        {
            list.retain(|m| m.id != msg_id);
        }
        cx.notify();
        let client = self.client.clone();
        let conv_id = self.selected_id.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let res = client.delete_message(&msg_id);
            let _ = tx.send_blocking(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    if let Err(err) = res {
                        app.error_banner = Some(format!("Delete failed: {err}"));
                        if let Some(id) = conv_id {
                            app.spawn_fetch_messages(id, false, cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn react_to_message(
        &mut self,
        msg_id: String,
        emoji: String,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        cx.notify();
        let client = self.client.clone();
        let conv_id = self.selected_id.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let res = client.send_reaction(&msg_id, &emoji, false);
            let _ = tx.send_blocking(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(()) => {
                            if let Some(id) = conv_id {
                                let now = Instant::now();
                                app.fast_poll_until = Some(now + Duration::from_secs(10));
                                app.last_poll_at = now;
                                app.spawn_fetch_messages(id, false, cx);
                            }
                        }
                        Err(err) => app.error_banner = Some(format!("Reaction failed: {err}")),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn open_image_url(&self, url: &str) {
        if let Some(MediaState::Ready(image)) = self.media.get(url) {
            context_menu::open_bytes_externally(url, image.format(), image.bytes());
            return;
        }
        let client = self.client.clone();
        let url = url.to_owned();
        std::thread::spawn(move || {
            if let Ok((ct, bytes)) = client.fetch_media(&url)
                && let Some(fmt) = image_format_from_mime(&ct)
            {
                context_menu::open_bytes_externally(&url, fmt, &bytes);
            }
        });
    }

    fn on_shell_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Ignore when the composer input owns focus.
        if self.composer.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        match key {
            "escape" => {
                if self.context_menu.take().is_some() || self.selected_message_id.take().is_some() {
                    cx.notify();
                }
            }
            "space" if !mods.control && !mods.alt && !mods.platform => {
                if let Some(id) = self.selected_message_id.clone()
                    && let Some(msg) = self.find_message(&id)
                    && let Some(url) = context_menu::first_image_url(msg)
                {
                    self.open_image_url(&url);
                }
            }
            "c" if mods.control && !mods.alt && !mods.platform => {
                if let Some(id) = self.selected_message_id.clone()
                    && let Some(msg) = self.find_message(&id)
                    && !msg.text.is_empty()
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(msg.text.clone()));
                }
            }
            _ => {}
        }
    }
}

fn image_format_from_mime(mime: &str) -> Option<ImageFormat> {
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

impl Render for MessagesApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desired_ph = match self.active_conversation() {
            Some(c) if c.is_rcs => "RCS message",
            Some(_) => "Text message",
            None => "Message...",
        };
        if desired_ph != self.last_placeholder {
            self.last_placeholder = desired_ph;
            self.composer
                .update(cx, |input, cx| input.set_placeholder(desired_ph, window, cx));
        }
        let p = &self.appearance.palette;
        let font = self.appearance.font_family.clone();
        let frame = crate::window_frame::WindowFrame::of(window);
        let corners = frame.inner_corners();

        let shell = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_shell_key_down))
            .relative()
            .size_full()
            .flex()
            .bg(p.window_bg)
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .overflow_hidden()
            .text_color(p.window_fg)
            .font_family(font)
            .child(sidebar::render_sidebar(self, corners, window, cx))
            .child(thread::render_thread(self, corners, cx))
            .when_some(context_menu::render_context_menu(self, cx), |el, menu| {
                el.child(menu)
            });

        frame.wrap(shell, p.card_border, window)
    }
}
