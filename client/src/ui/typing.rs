//! Who is typing in which thread, and the bubble that shows it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    IntoElement, ParentElement, Styled, TimedTransformation, Transformation, div,
    prelude::FluentBuilder, px, svg,
};

use crate::api::{Conversation, Participant};
use crate::ui::MessagesApp;

/// Typing ends by itself after this long, because the phone may never say that it stopped.
const EXPIRES_AFTER: Duration = Duration::from_secs(60);

const DOTS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 28 8"><circle cx="4" cy="4" r="3"/><circle cx="14" cy="4" r="3"/><circle cx="24" cy="4" r="3"/></svg>"#;

/// The participants typing in each thread and when they started. An empty ID is somebody unknown.
#[derive(Debug, Default)]
pub(crate) struct Typing(HashMap<String, Vec<(String, Instant)>>);

impl Typing {
    pub(crate) fn set(&mut self, thread_id: &str, who: String, typing: bool, now: Instant) {
        self.stop(thread_id, &who);
        if typing {
            let people = self.0.entry(thread_id.to_owned()).or_default();
            people.push((who, now));
        }
    }

    /// The message may come before the news that its sender stopped typing.
    pub(crate) fn message_arrived(&mut self, thread_id: &str, sender_id: &str) {
        self.stop(thread_id, sender_id);
        self.stop(thread_id, "");
    }

    fn stop(&mut self, thread_id: &str, who: &str) {
        if let Some(people) = self.0.get_mut(thread_id) {
            people.retain(|(id, _)| id != who);
            if people.is_empty() {
                self.0.remove(thread_id);
            }
        }
    }

    pub(crate) fn forget_thread(&mut self, thread_id: &str) {
        self.0.remove(thread_id);
    }

    /// Returns whether anybody was dropped.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let mut expired = false;
        self.0.retain(|_, people| {
            let before = people.len();
            people.retain(|(_, since)| now.duration_since(*since) < EXPIRES_AFTER);
            expired |= people.len() < before;
            !people.is_empty()
        });
        expired
    }

    pub(crate) fn in_thread(&self, thread_id: &str) -> bool {
        self.0.contains_key(thread_id)
    }

    /// Such as "Alex and Sam are typing".
    fn label(&self, conv: &Conversation) -> String {
        let people = self.0.get(&conv.id).map(Vec::as_slice).unwrap_or_default();
        let name = |id: &str| {
            conv.participants
                .iter()
                .find(|p| p.id == id)
                .map_or("Someone", short_name)
        };
        match people {
            [] => String::new(),
            [(one, _)] => format!("{} is typing", name(one)),
            [(one, _), (two, _)] => format!("{} and {} are typing", name(one), name(two)),
            more => format!("{} people are typing", more.len()),
        }
    }
}

fn short_name(p: &Participant) -> &str {
    [&p.first_name, &p.name, &p.formatted_phone, &p.phone]
        .into_iter()
        .find(|name| !name.is_empty())
        .map_or("Someone", String::as_str)
}

/// A bubble with three dots. In a group it says whose it is.
pub(crate) fn render_typing(app: &MessagesApp, conv: &Conversation) -> Option<impl IntoElement> {
    if !app.typing.in_thread(&conv.id) {
        return None;
    }
    let p = &app.appearance.palette;
    // This animates without drawing the window again.
    let pulse = TimedTransformation::new(Duration::from_millis(700))
        .from(Transformation::alpha(0.35))
        .to(Transformation::alpha(1.0))
        .alternate()
        .with_max_fps(30.0);
    Some(
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(2.0))
            .when(conv.is_group, |el| {
                // In line with the bubbles, which have an avatar beside them.
                let el = el.pl(px(34.0));
                el.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted_fg)
                        .child(app.typing.label(conv)),
                )
            })
            .child(
                div()
                    .px(px(12.0))
                    .py(px(12.0))
                    .rounded(px(12.0))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.card_border)
                    .child(
                        svg()
                            .data(DOTS)
                            .w(px(28.0))
                            .h(px(8.0))
                            .text_color(p.muted_fg)
                            .with_timed_transformation(pulse),
                    ),
            ),
    )
}

#[cfg(test)]
#[path = "typing_tests.rs"]
mod tests;
