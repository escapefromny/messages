//! Root GPUI view wiring the desktop's appearance, backend calls, and live events.

mod actions;
mod anchored_rows;
mod attachment_file;
mod attachment_tray;
mod attachments;
mod bubble;
mod composer;
mod context_menu;
mod drafts;
mod events;
mod format;
mod history;
mod icons;
mod links;
mod new_message;
mod outgoing;
mod sidebar;
mod sync;
#[cfg(test)]
mod test_app;
mod thread;
mod typing;
mod updates;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable, Image,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, ParentElement,
    Render, ScrollHandle, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};

use crate::api::{Contact, Conversation, Health, LinkPreview, Message};
use crate::appearance::{Appearance, read_font_family, watch_font_family};
use crate::backend::BackendClient;
use crate::window_state::{UiState, clamp_sidebar_width};

pub(crate) const SKELETON_DELAY: Duration = Duration::from_millis(150);

#[derive(Clone)]
pub(crate) enum MediaState {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

#[derive(Clone, Debug)]
pub(crate) struct DraftRecipient {
    pub(crate) name: String,
    pub(crate) phone: String,
}

#[derive(Clone)]
pub(crate) enum LinkPreviewState {
    Loading,
    Ready(LinkPreview),
    Failed,
}

pub struct MessagesApp {
    pub(crate) appearance: Appearance,
    pub(crate) client: BackendClient,
    pub(crate) health: Health,
    pub(crate) conversations: Vec<Conversation>,
    pub(crate) contacts: Vec<Contact>,
    pub(crate) selected_id: Option<String>,
    pub(crate) composing_new: bool,
    pub(crate) show_contact_picker: bool,
    pub(crate) search_input: Entity<InputState>,
    pub(crate) to_input: Entity<InputState>,
    pub(crate) group_name_input: Entity<InputState>,
    pub(crate) draft_recipients: Vec<DraftRecipient>,
    pub(crate) messages: HashMap<String, Vec<Message>>,
    pub(crate) older_pages: HashMap<String, history::OlderPage>,
    /// The part of each thread that the phone confirmed to have no gaps.
    pub(crate) synced_ranges: HashMap<String, history::SyncedRange>,
    /// The newest message marked read in each thread.
    pub(crate) last_read: HashMap<String, String>,
    pub(crate) media: HashMap<String, MediaState>,
    pub(crate) link_previews: HashMap<String, LinkPreviewState>,
    pub(crate) selected_message_id: Option<String>,
    pub(crate) context_menu: Option<context_menu::ContextMenuState>,
    pub(crate) composer: Entity<TextareaState>,
    /// The thread whose text is in the composer.
    pub(crate) composer_thread: Option<String>,
    /// By thread.
    pub(crate) drafts: HashMap<String, drafts::Draft>,
    pub(crate) typing: typing::Typing,
    pub(crate) loading: bool,
    pub(crate) error_banner: Option<String>,
    pub(crate) scroll_handle: ScrollHandle,
    pub(crate) scroll_anchor: anchored_rows::ScrollAnchor,
    pub(crate) scroll_to_bottom_pending: bool,
    pub(crate) thread_loading_since: Option<(String, Instant)>,
    pub(crate) sidebar_width: f32,
    dragging_sidebar: bool,
    window_size: (f32, f32),
    state_dirty: bool,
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
    pub fn new(
        client: BackendClient,
        ui_state: UiState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let appearance = Appearance {
            palette: efnyui::theme::Theme::get(cx).into(),
            font_family: read_font_family(),
        };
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
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        cx.subscribe_in(&search_input, window, |_, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let to_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Name or phone number"));
        cx.subscribe_in(&to_input, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.submit_to_input(window, cx),
                _ => {}
            }
        })
        .detach();
        let group_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Group name (optional)"));
        let initial_seq = client.latest_seq();
        let rx_events = client.spawn_event_stream(initial_seq);

        let app = Self {
            appearance,
            client,
            health: Health::default(),
            conversations: Vec::new(),
            contacts: Vec::new(),
            selected_id: None,
            composing_new: false,
            show_contact_picker: false,
            search_input,
            to_input,
            group_name_input,
            draft_recipients: Vec::new(),
            messages: HashMap::new(),
            older_pages: HashMap::new(),
            synced_ranges: HashMap::new(),
            last_read: HashMap::new(),
            media: HashMap::new(),
            link_previews: HashMap::new(),
            selected_message_id: None,
            context_menu: None,
            composer,
            composer_thread: None,
            drafts: HashMap::new(),
            typing: typing::Typing::default(),
            loading: true,
            error_banner: None,
            scroll_handle: ScrollHandle::new(),
            scroll_anchor: anchored_rows::ScrollAnchor::default(),
            scroll_to_bottom_pending: false,
            thread_loading_since: None,
            sidebar_width: ui_state.sidebar_width,
            dragging_sidebar: false,
            window_size: (ui_state.window_width, ui_state.window_height),
            state_dirty: false,
            last_placeholder: "Message...",
            fast_poll_until: None,
            last_poll_at: Instant::now(),
            focus_handle,
        };

        cx.observe_global::<efnyui::theme::Theme>(|app, cx| {
            app.appearance.palette = efnyui::theme::Theme::get(cx).into();
            crate::theme_sync::apply(&app.appearance.palette, cx);
            cx.notify();
        })
        .detach();
        cx.observe_button_layout_changed(window, |_, _, cx| cx.notify()).detach();
        let rx_font = watch_font_family();
        cx.spawn(async move |this, cx| {
            while let Ok(next) = rx_font.recv().await {
                if this
                    .update(cx, |app, cx| {
                        app.appearance.font_family = next;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            while let Ok(evt) = rx_events.recv().await {
                if this
                    .update(cx, |app, cx| {
                        app.handle_backend_event(evt, cx);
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
                        if app.typing.expire(now) {
                            cx.notify();
                        }
                        if app.state_dirty {
                            app.state_dirty = false;
                            app.save_ui_state();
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
        app.spawn_fetch_contacts(false, cx);
        app
    }

    pub(crate) fn active_conversation(&self) -> Option<&Conversation> {
        let id = self.selected_id.as_deref()?;
        self.conversations.iter().find(|c| c.id == id)
    }

    /// Files still being read hold a send back, so that it does not leave without them.
    pub(crate) fn can_send(&self, cx: &gpui::App) -> bool {
        let draft = self.draft();
        draft.loading == 0
            && (!draft.attachments.is_empty() || !self.composer.read(cx).value().trim().is_empty())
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

    fn save_ui_state(&self) {
        UiState {
            sidebar_width: self.sidebar_width,
            window_width: self.window_size.0,
            window_height: self.window_size.1,
        }
        .save();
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
        if self.composer.read(cx).focus_handle(cx).is_focused(window)
            || self.search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.to_input.read(cx).focus_handle(cx).is_focused(window)
            || self
                .group_name_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        {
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
        self.sync_composer(window, cx);
        if self.scroll_to_bottom_pending {
            self.scroll_to_bottom_pending = false;
            self.scroll_handle.scroll_to_bottom();
            self.scroll_anchor.skip_next_frame();
        } else {
            self.load_older_if_near_top(cx);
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
        self.appearance.palette.in_use(window.is_window_active());
        let p = &self.appearance.palette;
        let font = self.appearance.font_family.clone();
        let frame = crate::window_frame::WindowFrame::of(window);
        let corners = frame.inner_corners();
        let inner = frame.inner_size(window.viewport_size());
        let (win_w, win_h) = (f32::from(inner.width).round(), f32::from(inner.height).round());
        let left_margin = f32::from(frame.margins().left);
        if left_margin > 0.0
            && win_w > 0.0
            && win_h > 0.0
            && (win_w != self.window_size.0 || win_h != self.window_size.1)
        {
            self.window_size = (win_w, win_h);
            self.state_dirty = true;
        }
        let sidebar_width = self.sidebar_width;

        let shell = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_shell_key_down))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if !this.dragging_sidebar {
                    return;
                }
                let next = clamp_sidebar_width(f32::from(event.position.x) - left_margin);
                if (next - this.sidebar_width).abs() >= 1.0 {
                    this.sidebar_width = next;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_sidebar {
                        this.dragging_sidebar = false;
                        this.save_ui_state();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_sidebar {
                        this.dragging_sidebar = false;
                        this.save_ui_state();
                        cx.notify();
                    }
                }),
            )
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
            .child(thread::render_thread(self, corners, window, cx))
            .child(
                div()
                    .id("sidebar-resize-handle")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(sidebar_width - 3.0))
                    .w(px(6.0))
                    .cursor_col_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.dragging_sidebar = true;
                            cx.notify();
                        }),
                    ),
            )
            .when_some(context_menu::render_context_menu(self, cx), |el, menu| {
                el.child(menu)
            });

        frame.wrap(shell, p.card_border, window)
    }
}
