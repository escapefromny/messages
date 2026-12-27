//! Root GPUI view wiring libadwaita appearance, daemon HTTP calls, and SSE events.

mod format;
mod sidebar;
mod thread;

use std::collections::HashMap;

use gpui::{
    Context, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div,
};

use crate::adwaita::{Appearance, read_appearance, watch_appearance};
use crate::api::{Conversation, DaemonEvent, Health, Message};
use crate::http::{DaemonClient, spawn_event_stream};

pub struct MessagesApp {
    pub(crate) appearance: Appearance,
    pub(crate) client: DaemonClient,
    pub(crate) health: Health,
    pub(crate) conversations: Vec<Conversation>,
    pub(crate) selected_id: Option<String>,
    pub(crate) messages: HashMap<String, Vec<Message>>,
    pub(crate) drafts: HashMap<String, String>,
    pub(crate) loading: bool,
    pub(crate) error_banner: Option<String>,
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
        let client = DaemonClient::new(daemon_url.clone());

        let app = Self {
            appearance,
            client,
            health: Health::default(),
            conversations: Vec::new(),
            selected_id: None,
            messages: HashMap::new(),
            drafts: HashMap::new(),
            loading: true,
            error_banner: None,
            focus_handle,
        };

        let rx_theme = watch_appearance();
        cx.spawn(async move |this, cx| {
            while let Ok(next) = rx_theme.recv().await {
                if this
                    .update(cx, |app, cx| {
                        app.appearance = next;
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

        app.spawn_refresh(cx);
        app
    }

    pub(crate) fn active_conversation(&self) -> Option<&Conversation> {
        let id = self.selected_id.as_deref()?;
        self.conversations.iter().find(|c| c.id == id)
    }

    pub(crate) fn current_draft(&self) -> &str {
        self.selected_id
            .as_deref()
            .and_then(|id| self.drafts.get(id))
            .map(String::as_str)
            .unwrap_or("")
    }

    pub(crate) fn refresh_all(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error_banner = None;
        cx.notify();
        self.spawn_refresh(cx);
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
        cx.notify();
        self.spawn_fetch_messages(conv_id, cx);
    }

    fn spawn_fetch_messages(&self, conv_id: String, cx: &mut Context<Self>) {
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
                        if let Some(latest) = list.first().map(|m| m.id.clone())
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
                        app.messages.insert(id, list);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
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

    pub(crate) fn send_draft(&mut self, cx: &mut Context<Self>) {
        let Some(conv_id) = self.selected_id.clone() else {
            return;
        };
        let text = self
            .drafts
            .get(&conv_id)
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if text.is_empty() {
            return;
        }
        self.drafts.insert(conv_id.clone(), String::new());
        cx.notify();

        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        let id = conv_id.clone();
        std::thread::spawn(move || {
            let res = client.send_message(&id, &text);
            let _ = tx.send_blocking((id, res));
        });
        cx.spawn(async move |this, cx| {
            if let Ok((id, res)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(_) => app.spawn_fetch_messages(id, cx),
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
                        list.insert(0, msg);
                        list.sort_by_key(|m| std::cmp::Reverse(m.timestamp_ms));
                    }
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(conv_id) = self.selected_id.clone() else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform {
            return;
        }
        match key {
            "enter" if !mods.shift => self.send_draft(cx),
            "enter" => {
                self.drafts.entry(conv_id).or_default().push('\n');
                cx.notify();
            }
            "backspace" => {
                self.drafts.entry(conv_id).or_default().pop();
                cx.notify();
            }
            _ => {
                if let Some(ch) = &event.keystroke.key_char {
                    self.drafts.entry(conv_id).or_default().push_str(ch);
                    cx.notify();
                }
            }
        }
    }
}

impl Render for MessagesApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.appearance.palette;
        let font = self.appearance.font_family.clone();
        let frame = crate::window_frame::WindowFrame::of(window);
        let corners = frame.inner_corners();

        let shell = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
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
            .child(thread::render_thread(self, corners, cx));

        frame.wrap(shell, p.card_border, window)
    }
}
