//! Root GPUI view wiring libadwaita appearance, daemon HTTP calls, and SSE events.

mod actions;
mod bubble;
mod composer;
mod context_menu;
mod format;
mod links;
mod sidebar;
mod sync;
mod thread;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable, Image,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle, Styled,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, TextareaState};

use crate::adwaita::{Appearance, read_appearance, watch_appearance};
use crate::api::{Conversation, Health, LinkPreview, Message};
use crate::http::{DaemonClient, spawn_event_stream};

pub(crate) const SKELETON_DELAY: Duration = Duration::from_millis(150);

#[derive(Clone)]
pub(crate) enum MediaState {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

#[derive(Clone)]
pub(crate) enum LinkPreviewState {
    Loading,
    Ready(LinkPreview),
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
    pub(crate) link_previews: HashMap<String, LinkPreviewState>,
    pub(crate) selected_message_id: Option<String>,
    pub(crate) context_menu: Option<context_menu::ContextMenuState>,
    pub(crate) replying_to: Option<Message>,
    pub(crate) composer: Entity<TextareaState>,
    pub(crate) loading: bool,
    pub(crate) error_banner: Option<String>,
    pub(crate) scroll_handle: ScrollHandle,
    pub(crate) scroll_to_bottom_pending: bool,
    pub(crate) thread_loading_since: Option<(String, Instant)>,
    last_placeholder: &'static str,
    pub(crate) fast_poll_until: Option<Instant>,
    pub(crate) last_poll_at: Instant,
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

        let app = Self {
            appearance,
            client,
            health: Health::default(),
            conversations: Vec::new(),
            selected_id: None,
            messages: HashMap::new(),
            media: HashMap::new(),
            link_previews: HashMap::new(),
            selected_message_id: None,
            context_menu: None,
            replying_to: None,
            composer,
            loading: true,
            error_banner: None,
            scroll_handle: ScrollHandle::new(),
            scroll_to_bottom_pending: false,
            thread_loading_since: None,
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

    pub(crate) fn find_message(&self, msg_id: &str) -> Option<&Message> {
        let conv_id = self.selected_id.as_deref()?;
        self.messages
            .get(conv_id)?
            .iter()
            .find(|m| m.id == msg_id)
    }

    pub(crate) fn is_near_bottom(&self) -> bool {
        let max_y = self.scroll_handle.max_offset().y;
        let offset_y = self.scroll_handle.offset().y;
        max_y <= px(0.0) || max_y + offset_y <= px(80.0)
    }

    pub(crate) fn show_thread_skeleton(&self, conv_id: &str) -> bool {
        match &self.thread_loading_since {
            Some((id, since)) if id == conv_id => since.elapsed() >= SKELETON_DELAY,
            _ => false,
        }
    }

    fn on_shell_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

impl Render for MessagesApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.scroll_to_bottom_pending {
            self.scroll_to_bottom_pending = false;
            self.scroll_handle.scroll_to_bottom();
        }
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
