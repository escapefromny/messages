//! User actions triggered from the UI: conversation switching, sending, reactions, menus.

use std::time::{Duration, Instant};

use gpui::{Context, Focusable, Point, Pixels, Window};

use crate::api::Message;
use crate::ui::attachments::send_each;
use crate::ui::context_menu;
use crate::ui::sync::image_format_from_mime;
use crate::ui::{MediaState, MessagesApp, SKELETON_DELAY};

impl MessagesApp {
    pub(crate) fn select_conversation(&mut self, conv_id: String, cx: &mut Context<Self>) {
        if self.selected_id.as_deref() == Some(conv_id.as_str()) && !self.composing_new {
            return;
        }
        self.composing_new = false;
        self.show_contact_picker = false;
        self.selected_id = Some(conv_id.clone());
        self.selected_message_id = None;
        self.context_menu = None;
        self.scroll_to_bottom_pending = true;

        if !self.messages.contains_key(&conv_id) {
            self.thread_loading_since = Some((conv_id.clone(), Instant::now()));
            let delay_id = conv_id.clone();
            let (tx, rx) = async_channel::bounded::<()>(1);
            std::thread::spawn(move || {
                std::thread::sleep(SKELETON_DELAY);
                let _ = tx.try_send(());
            });
            cx.spawn(async move |this, cx| {
                if rx.recv().await.is_ok() {
                    let _ = this.update(cx, |app, cx| {
                        let still_waiting = app
                            .thread_loading_since
                            .as_ref()
                            .is_some_and(|(id, _)| id == &delay_id)
                            && !app.messages.contains_key(&delay_id);
                        if still_waiting {
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        } else {
            self.thread_loading_since = None;
        }

        cx.notify();
        self.spawn_fetch_messages(conv_id, true, cx);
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
        self.sync_composer(window, cx);
        let Some(conv_id) = self.selected_id.clone() else {
            return;
        };
        if !self.can_send(cx) {
            return;
        }
        let text = self.composer.read(cx).value().trim().to_owned();
        let draft = self.draft_mut(&conv_id);
        let attachments = std::mem::take(&mut draft.attachments);
        let sending = attachments.len();
        draft.sending += sending;
        let reply_to_id = draft.replying_to.take().map(|m| m.id);
        self.composer
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();

        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        let id = conv_id.clone();
        let sent_text = text.clone();
        std::thread::spawn(move || {
            let reply_to_id = reply_to_id.as_deref();
            let res = if attachments.is_empty() {
                client
                    .send_message(&id, &text, reply_to_id)
                    .map(|_| ())
                    .map_err(|err| (Vec::new(), err))
            } else {
                send_each(attachments, &text, reply_to_id, |input| {
                    client.send_attachment(&id, input)
                })
            };
            let _ = tx.send_blocking((id, res));
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok((id, res)) = rx.recv().await {
                let _ = this.update_in(cx, |app, window, cx| {
                    if let Some(draft) = app.drafts.get_mut(&id) {
                        draft.sending = draft.sending.saturating_sub(sending);
                    }
                    match res {
                        Ok(()) => {
                            let now = Instant::now();
                            app.fast_poll_until = Some(now + Duration::from_secs(10));
                            app.last_poll_at = now;
                            app.error_banner = None;
                            app.spawn_fetch_messages(id, true, cx);
                            app.spawn_refresh(cx);
                        }
                        Err((unsent, err)) => {
                            app.restore_draft(&id, &sent_text, unsent, window, cx);
                            let elsewhere = app.selected_id.as_ref() != Some(&id);
                            let thread = app.conversations.iter().find(|c| c.id == id);
                            app.error_banner = Some(match thread {
                                Some(thread) if elsewhere => {
                                    format!("Sending to {} failed: {err}", thread.display_name())
                                }
                                _ => format!("Send failed: {err}"),
                            });
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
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
        let thread_id = msg.conversation_id.clone();
        self.draft_mut(&thread_id).replying_to = Some(msg);
        self.context_menu = None;
        let handle = self.composer.read(cx).focus_handle(cx).clone();
        handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        if let Some(thread_id) = self.selected_id.clone() {
            self.draft_mut(&thread_id).replying_to = None;
            cx.notify();
        }
    }

    pub(crate) fn delete_message(&mut self, msg_id: String, cx: &mut Context<Self>) {
        self.context_menu = None;
        if self.selected_message_id.as_deref() == Some(msg_id.as_str()) {
            self.selected_message_id = None;
        }
        let removed = self
            .selected_id
            .as_ref()
            .and_then(|conv_id| self.messages.get_mut(conv_id))
            .and_then(|list| {
                let at = list.iter().position(|m| m.id == msg_id)?;
                Some(list.remove(at))
            });
        cx.notify();
        let client = self.client.clone();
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
                        if let Some(msg) = removed {
                            app.restore_message(msg);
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

    pub(crate) fn start_new_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composing_new = true;
        self.show_contact_picker = false;
        self.draft_recipients.clear();
        self.context_menu = None;
        self.selected_message_id = None;
        self.to_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.group_name_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let handle = self.to_input.read(cx).focus_handle(cx).clone();
        handle.focus(window, cx);
        if self.contacts.is_empty() {
            self.spawn_fetch_contacts(false, cx);
        }
        cx.notify();
    }

    pub(crate) fn add_draft_recipient(
        &mut self,
        name: String,
        phone: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let phone = phone.trim().to_owned();
        if phone.is_empty() {
            return;
        }
        let digits = crate::ui::new_message::only_digits(&phone);
        let already_added = self.draft_recipients.iter().any(|r| {
            !digits.is_empty() && crate::ui::new_message::only_digits(&r.phone) == digits
        });
        if !already_added {
            let label = if name.trim().is_empty() {
                phone.clone()
            } else {
                name
            };
            self.draft_recipients
                .push(crate::ui::DraftRecipient { name: label, phone });
        }
        self.show_contact_picker = false;
        self.to_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let handle = self.to_input.read(cx).focus_handle(cx).clone();
        handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn remove_draft_recipient(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.draft_recipients.len() {
            self.draft_recipients.remove(index);
            cx.notify();
        }
    }

    pub(crate) fn submit_to_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.to_input.read(cx).value().trim().to_owned();
        if query.is_empty() {
            if !self.draft_recipients.is_empty() {
                self.create_draft_conversation(cx);
            }
            return;
        }
        let matches = crate::ui::new_message::filter_contacts(&self.contacts, &query);
        if let Some(first) = matches.first() {
            let name = first.name.clone();
            let phone = first.phone.clone();
            self.add_draft_recipient(name, phone, window, cx);
        } else if crate::ui::new_message::only_digits(&query).len() >= 7 {
            self.add_draft_recipient(query.clone(), query, window, cx);
        }
    }

    pub(crate) fn create_draft_conversation(&mut self, cx: &mut Context<Self>) {
        if self.draft_recipients.is_empty() {
            return;
        }
        let phones: Vec<String> = self
            .draft_recipients
            .iter()
            .map(|r| r.phone.clone())
            .collect();
        let group_name = (phones.len() > 1)
            .then(|| self.group_name_input.read(cx).value().trim().to_owned())
            .filter(|s| !s.is_empty());
        self.draft_recipients.clear();
        self.composing_new = false;
        self.show_contact_picker = false;
        cx.notify();

        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let res = client.create_conversation(&phones, group_name.as_deref());
            let _ = tx.send_blocking(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(conv) => {
                            let id = conv.id.clone();
                            if !app.conversations.iter().any(|c| c.id == id) {
                                app.conversations.insert(0, conv);
                            }
                            app.select_conversation(id, cx);
                            app.spawn_refresh(cx);
                        }
                        Err(err) => {
                            app.error_banner =
                                Some(format!("Failed to start conversation: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn start_conversation_with_phone(
        &mut self,
        phone: String,
        cx: &mut Context<Self>,
    ) {
        let phone = phone.trim().to_owned();
        if phone.is_empty() {
            return;
        }
        self.composing_new = false;
        self.show_contact_picker = false;
        cx.notify();

        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let res = client.create_conversation(&[phone], None);
            let _ = tx.send_blocking(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(conv) => {
                            let id = conv.id.clone();
                            if !app.conversations.iter().any(|c| c.id == id) {
                                app.conversations.insert(0, conv);
                            }
                            app.select_conversation(id, cx);
                            app.spawn_refresh(cx);
                        }
                        Err(err) => {
                            app.error_banner =
                                Some(format!("Failed to start conversation: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
