use rusqlite::{Connection, params};

use super::*;
use crate::backend::history_tests::connected_client_with_live_message;

fn attachments(mime_types: &[&str]) -> Vec<grcs::Attachment> {
    let attachment = |mime_type: &&str| grcs::Attachment {
        id: "a".to_owned(),
        media_id: "a".to_owned(),
        mime_type: (*mime_type).to_owned(),
        file_name: None,
        size_bytes: 1,
        width: None,
        height: None,
    };
    mime_types.iter().map(attachment).collect()
}

#[test]
fn attachments_are_counted_by_what_they_are() {
    let described = |mime_types: &[&str]| describe(&attachments(mime_types));
    assert_eq!(described(&["image/jpeg"]), "Attachment: 1 photo");
    assert_eq!(described(&["image/jpeg", "image/png"]), "Attachment: 2 photos");
    assert_eq!(described(&["image/gif"]), "Attachment: 1 GIF");
    assert_eq!(described(&["video/mp4"]), "Attachment: 1 video");
    assert_eq!(described(&["audio/amr"]), "Attachment: 1 audio clip");
    assert_eq!(described(&["text/vcard"]), "Attachment: 1 contact");
    assert_eq!(described(&["application/pdf"]), "Attachment: 1 file");
    assert_eq!(described(&["image/png", "video/mp4"]), "Attachment: 2 files");
    assert_eq!(described(&[]), "");
}

fn thread(id: &str, preview: &str, last_message_at_ms: i64) -> grcs::Thread {
    grcs::Thread {
        id: id.to_owned(),
        name: String::new(),
        is_group: false,
        is_rcs: true,
        last_message_preview: preview.to_owned(),
        last_message_at_ms,
        last_message_from_me: true,
        last_message_status: grcs::MessageStatus::Sent,
        unread: false,
        archived: false,
        pinned: false,
        avatar_hex: String::new(),
        group_avatar_url: None,
        participants: Vec::new(),
    }
}

#[test]
fn a_blank_preview_is_filled_in_without_asking_the_phone() {
    // Message 3 of thread `c1` is stored. Make it a picture without text.
    let (relay, client, dir) = connected_client_with_live_message();
    let conn = Connection::open(dir.path().join("grcs.db")).unwrap();
    let stored: String = conn
        .query_row("SELECT data_json FROM messages WHERE id = '3'", [], |r| r.get(0))
        .unwrap();
    let mut message: grcs::Message = serde_json::from_str(&stored).unwrap();
    message.text.clear();
    message.attachments = attachments(&["image/jpeg"]);
    conn.execute(
        "UPDATE messages SET text = '', data_json = ?1 WHERE id = '3'",
        params![serde_json::to_string(&message).unwrap()],
    )
    .unwrap();

    let history_requests = || relay.actions_seen().iter().filter(|a| **a == 2).count();
    let before = history_requests();
    let preview = |thread| conversation(&client, thread).last_message_preview;
    assert_eq!(preview(thread("c1", "", 3)), "Attachment: 1 photo");
    assert_eq!(preview(thread("c1", "hello", 3)), "hello");
    assert_eq!(preview(thread("c1", "", 9)), "Attachment", "a newer one than stored");
    assert_eq!(preview(thread("unopened", "", 9)), "Attachment");
    assert_eq!(preview(thread("new", "", 0)), "", "nothing was sent yet");
    assert_eq!(history_requests(), before);
}
