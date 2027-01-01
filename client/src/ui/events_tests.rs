use gpui::TestAppContext;

use super::*;
use crate::ui::test_app::open_app;

fn status(state: &str, account: &str) -> Health {
    Health {
        state: state.to_owned(),
        detail: String::new(),
        account: account.to_owned(),
    }
}

fn message(id: &str, tmp_id: &str, timestamp_ms: i64) -> Message {
    Message {
        id: id.to_owned(),
        tmp_id: tmp_id.to_owned(),
        conversation_id: "c1".to_owned(),
        timestamp_ms,
        ..Message::default()
    }
}

#[test]
fn the_account_is_kept_until_the_phone_is_unpaired() {
    let mut health = status("connected", "user@example.com");
    apply_status(&mut health, status("reconnecting", ""));
    assert_eq!(health, status("reconnecting", "user@example.com"));
    apply_status(&mut health, status("connected", "other@example.com"));
    assert_eq!(health, status("connected", "other@example.com"));
    apply_status(&mut health, status("unpaired", "other@example.com"));
    assert_eq!(health, status("unpaired", ""));
}

#[gpui::test]
fn changed_conversations_replace_their_old_version_newest_first(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update(cx, |app, cx| {
        let conversation = |id: &str, name: &str, last_message_at_ms| Conversation {
            id: id.to_owned(),
            name: name.to_owned(),
            last_message_at_ms,
            ..Conversation::default()
        };
        let changed = vec![conversation("c2", "Samuel", 9), conversation("c3", "Kim", 5)];
        app.handle_backend_event(BackendEvent::Conversations(changed), cx);
        let names: Vec<&str> = app.conversations.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Samuel", "Kim", "Alex"]);
    });
}

#[gpui::test]
fn a_selected_message_stays_selected_when_confirmed_and_not_when_deleted(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update(cx, |app, cx| {
        let sending = vec![message("1", "", 1), message("tmp", "tmp", 2)];
        app.handle_backend_event(BackendEvent::Messages(sending), cx);
        app.selected_message_id = Some("tmp".to_owned());

        let confirmed = vec![message("7", "tmp", 3)];
        app.handle_backend_event(BackendEvent::Messages(confirmed), cx);
        let ids: Vec<&str> = app.messages["c1"].iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["7", "1"]);
        assert_eq!(app.selected_message_id.as_deref(), Some("7"));

        app.handle_backend_event(BackendEvent::MessageDeleted("7".to_owned()), cx);
        assert_eq!(app.messages["c1"].len(), 1);
        assert_eq!(app.selected_message_id, None);
    });
}
