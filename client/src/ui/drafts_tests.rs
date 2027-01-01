use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;
use crate::ui::test_app::{draft, names, open_app, wait_until, write};

fn select(app: &Entity<MessagesApp>, cx: &mut VisualTestContext, thread_id: &str) {
    app.update(cx, |app, cx| app.select_conversation(thread_id.to_owned(), cx));
    cx.run_until_parked();
}

fn composer_text(app: &Entity<MessagesApp>, cx: &VisualTestContext) -> String {
    app.read_with(cx, |app, cx| app.composer.read(cx).value().to_string())
}

fn write_text(app: &Entity<MessagesApp>, cx: &mut VisualTestContext, text: &str) {
    app.update_in(cx, |app, window, cx| app.set_composer_text(text, window, cx));
}

fn message(id: &str) -> Message {
    let json = serde_json::json!({ "id": id, "conversation_id": "c1" });
    serde_json::from_value(json).expect("message")
}

#[gpui::test]
fn each_thread_keeps_its_own_draft(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    write_text(&app, cx, "for alex");
    app.update_in(cx, |app, window, cx| {
        app.draft_mut("c1").attachments = vec![draft("photo")];
        app.start_reply(message("m1"), window, cx);
    });

    select(&app, cx, "c2");
    assert_eq!(composer_text(&app, cx), "");
    app.read_with(cx, |app, cx| {
        assert!(app.draft().attachments.is_empty());
        assert!(app.draft().replying_to.is_none());
        assert!(!app.can_send(cx));
    });
    write_text(&app, cx, "for sam");

    select(&app, cx, "c1");
    assert_eq!(composer_text(&app, cx), "for alex");
    app.read_with(cx, |app, _| {
        assert_eq!(names(&app.draft().attachments), ["photo"]);
        let reply = app.draft().replying_to.as_ref().expect("reply");
        assert_eq!(reply.id, "m1");
    });
    select(&app, cx, "c2");
    assert_eq!(composer_text(&app, cx), "for sam");
}

#[gpui::test]
fn typing_goes_on_at_the_end_of_a_draft(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    write_text(&app, cx, "hé");
    select(&app, cx, "c2");
    select(&app, cx, "c1");
    app.update_in(cx, |app, window, cx| {
        app.composer.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.run_until_parked();
    cx.simulate_input("llo");
    assert_eq!(composer_text(&app, cx), "héllo");
}

#[gpui::test]
fn sending_right_after_switching_does_not_send_the_other_draft(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    write_text(&app, cx, "for alex");
    app.update_in(cx, |app, window, cx| {
        app.select_conversation("c2".to_owned(), cx);
        // Nothing was drawn in between, so the composer still holds the other text.
        app.send_draft(window, cx);
        assert_eq!(app.drafts["c1"].text, "for alex");
        assert!(app.composer.read(cx).value().is_empty());
    });
}

#[gpui::test]
fn files_go_to_the_thread_they_were_dropped_on(cx: &mut TestAppContext) {
    let (app, cx, dir) = open_app(cx);
    let file = write(&dir, "a.txt", b"a");
    app.update_in(cx, |app, window, cx| {
        app.attach_files(vec![file], window, cx);
        app.select_conversation("c2".to_owned(), cx);
    });
    wait_until(&app, cx, |app| app.drafts["c1"].loading == 0);
    app.read_with(cx, |app, _| {
        assert_eq!(names(&app.drafts["c1"].attachments), ["a.txt"]);
        assert!(app.draft().attachments.is_empty());
    });
}

#[gpui::test]
fn a_failed_send_goes_back_to_the_thread_it_was_for(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    write_text(&app, cx, "for alex");
    app.update_in(cx, |app, window, cx| {
        app.draft_mut("c1").attachments = vec![draft("photo")];
        app.send_draft(window, cx);
        app.select_conversation("c2".to_owned(), cx);
    });
    wait_until(&app, cx, |app| app.drafts["c1"].sending == 0);
    assert_eq!(composer_text(&app, cx), "");
    app.read_with(cx, |app, _| {
        assert!(app.draft().attachments.is_empty());
        let error = app.error_banner.as_deref().expect("error");
        assert!(error.starts_with("Sending to Alex failed"), "{error}");
    });
    select(&app, cx, "c1");
    assert_eq!(composer_text(&app, cx), "for alex");
    app.read_with(cx, |app, _| {
        assert_eq!(names(&app.draft().attachments), ["photo"]);
    });
}

#[gpui::test]
fn a_failed_send_does_not_replace_what_was_written_since(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    write_text(&app, cx, "first");
    app.update_in(cx, |app, window, cx| {
        app.send_draft(window, cx);
        app.set_composer_text("second", window, cx);
    });
    wait_until(&app, cx, |app| app.error_banner.is_some());
    assert_eq!(composer_text(&app, cx), "second");
}

#[gpui::test]
fn deleting_a_thread_drops_its_draft(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    write_text(&app, cx, "for alex");
    app.update(cx, |app, cx| {
        app.draft_mut("c1").attachments = vec![draft("photo")];
        let event = serde_json::json!({
            "seq": 1, "type": "conversation_deleted", "payload": { "id": "c1" },
        });
        app.handle_backend_event(serde_json::from_value(event).expect("event"), cx);
    });
    cx.run_until_parked();
    assert_eq!(composer_text(&app, cx), "");
    app.read_with(cx, |app, _| {
        assert_eq!(app.selected_id.as_deref(), Some("c2"));
        assert!(!app.drafts.contains_key("c1"));
    });
}
