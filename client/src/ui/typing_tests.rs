use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;
use crate::api::{BackendEvent, Message};
use crate::ui::test_app::open_app;

fn participant(id: &str, first_name: &str, phone: &str) -> Participant {
    Participant {
        id: id.to_owned(),
        first_name: first_name.to_owned(),
        phone: phone.to_owned(),
        ..Participant::default()
    }
}

#[test]
fn the_label_names_up_to_two_people() {
    let conv = Conversation {
        id: "c1".to_owned(),
        participants: vec![
            participant("p1", "Alex", "+15550100001"),
            participant("p2", "", "+15550100002"),
        ],
        ..Conversation::default()
    };
    let (mut typing, now) = (Typing::default(), Instant::now());
    let mut label_after = |who: &str| {
        typing.set("c1", who.to_owned(), true, now);
        typing.label(&conv)
    };
    assert_eq!(label_after("p1"), "Alex is typing");
    assert_eq!(label_after("p1"), "Alex is typing", "said twice");
    assert_eq!(label_after("p2"), "Alex and +15550100002 are typing");
    assert_eq!(label_after("stranger"), "3 people are typing");
}

#[test]
fn typing_ends_when_told_or_after_a_while() {
    let (mut typing, start) = (Typing::default(), Instant::now());
    typing.set("c1", "p1".to_owned(), true, start);
    typing.set("c1", "p1".to_owned(), false, start);
    assert!(!typing.in_thread("c1"));

    typing.set("c1", "p1".to_owned(), true, start);
    typing.set("c2", "p2".to_owned(), true, start + Duration::from_secs(10));
    assert!(!typing.expire(start + Duration::from_secs(59)));
    assert!(typing.expire(start + Duration::from_secs(60)));
    assert!(!typing.in_thread("c1"));
    assert!(typing.in_thread("c2"));
}

#[test]
fn typing_again_starts_the_wait_over() {
    let (mut typing, start) = (Typing::default(), Instant::now());
    typing.set("c1", "p1".to_owned(), true, start);
    typing.set("c1", "p1".to_owned(), true, start + Duration::from_secs(50));
    assert!(!typing.expire(start + Duration::from_secs(70)));
    assert!(typing.in_thread("c1"));
}

fn start_typing(app: &Entity<MessagesApp>, cx: &mut VisualTestContext, who: &str) {
    app.update(cx, |app, cx| {
        let event = BackendEvent::Typing {
            conversation_id: "c1".to_owned(),
            participant_id: who.to_owned(),
            typing: true,
        };
        app.handle_backend_event(event, cx);
    });
    cx.run_until_parked();
}

fn receive(app: &Entity<MessagesApp>, cx: &mut VisualTestContext, id: &str, from: &str) {
    app.update(cx, |app, cx| {
        let message = Message {
            id: id.to_owned(),
            conversation_id: "c1".to_owned(),
            sender_id: from.to_owned(),
            from_me: from == "me",
            timestamp_ms: 1,
            text: "hi".to_owned(),
            ..Message::default()
        };
        app.handle_backend_event(BackendEvent::Messages(vec![message]), cx);
    });
    cx.run_until_parked();
}

fn dots_drawn(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, _| {
        let scene = window.rendered_scene();
        let size = gpui::size(px(28.0), px(8.0)).scale(window.scale_factor());
        let sprites = scene.monochrome_sprites.iter();
        sprites.filter(|s| s.bounds.size == size).count()
    })
}

#[gpui::test]
fn the_bubble_goes_when_the_message_arrives(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    receive(&app, cx, "1", "p1");
    assert_eq!(dots_drawn(cx), 0);
    start_typing(&app, cx, "p1");
    assert_eq!(dots_drawn(cx), 1);

    receive(&app, cx, "2", "me");
    assert_eq!(dots_drawn(cx), 1, "sending something does not stop them");
    receive(&app, cx, "1", "p1");
    assert_eq!(dots_drawn(cx), 1, "an update to an old message does not either");
    receive(&app, cx, "3", "p1");
    assert_eq!(dots_drawn(cx), 0);
}

#[gpui::test]
fn somebody_unknown_stops_typing_with_any_message(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    start_typing(&app, cx, "");
    assert_eq!(dots_drawn(cx), 1);
    receive(&app, cx, "1", "p1");
    assert_eq!(dots_drawn(cx), 0);
}

#[gpui::test]
fn another_thread_does_not_show_it(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    start_typing(&app, cx, "p1");
    app.update(cx, |app, cx| app.select_conversation("c2".to_owned(), cx));
    cx.run_until_parked();
    assert_eq!(dots_drawn(cx), 0);
}
