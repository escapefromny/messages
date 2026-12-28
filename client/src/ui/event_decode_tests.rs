use serde_json::json;

use super::*;
use crate::api::{Conversation, LinkPreview};

#[test]
fn decodes_single_and_array_sse_payloads_and_deleted_ids() {
    let single_convs: Vec<Conversation> =
        decode_one_or_many(json!({"id": "c1", "name": "One"}));
    assert_eq!(single_convs.len(), 1);
    assert_eq!(single_convs[0].id, "c1");

    let array_msgs: Vec<Message> = decode_one_or_many(json!([
        {"id": "m1", "conversation_id": "c1", "text": "a"},
        {"id": "m2", "conversation_id": "c1", "text": "b"}
    ]));
    assert_eq!(array_msgs.len(), 2);
    assert_eq!(array_msgs[1].id, "m2");

    assert_eq!(
        extract_deleted_message_id(&json!({"id": "remote-del-1"})),
        Some("remote-del-1")
    );
    assert_eq!(
        extract_deleted_message_id(&json!({"message_id": "emb-del-2"})),
        Some("emb-del-2")
    );
}

#[test]
fn clears_account_on_unpaired_and_maps_disconnected_banner() {
    let mut health = Health {
        state: "connected".into(),
        detail: String::new(),
        account: "user@example.com".into(),
        latest_seq: 5,
    };
    apply_status_payload(&mut health, &json!({"state": "unpaired", "detail": ""}));
    assert_eq!(health.state, "unpaired");
    assert_eq!(health.account, "");

    let disc = status_banner_spec("disconnected").unwrap();
    assert!(disc.label.contains("Offline"));
    assert!(!disc.show_takeover);
    assert!(status_banner_spec("displaced").unwrap().show_takeover);
    assert!(status_banner_spec("connected").is_none());
}

#[test]
fn preview_fetch_url_falls_through_when_native_image_url_is_empty() {
    let mut msg = Message {
        id: "m1".into(),
        tmp_id: String::new(),
        conversation_id: "c1".into(),
        sender_id: String::new(),
        sender_name: String::new(),
        from_me: false,
        is_system: false,
        text: "check https://fallback.example/x".into(),
        timestamp_ms: 0,
        status: String::new(),
        is_rcs: true,
        reply_to_id: String::new(),
        reactions: Vec::new(),
        attachments: Vec::new(),
        link_preview: Some(LinkPreview {
            url: "https://native.example/p".into(),
            title: "Native".into(),
            description: String::new(),
            site_name: String::new(),
            image_url: String::new(),
        }),
    };
    assert_eq!(
        resolve_preview_fetch_url(&msg).as_deref(),
        Some("https://native.example/p")
    );

    msg.link_preview.as_mut().unwrap().image_url = "/v1/media/lp-cached".into();
    assert_eq!(resolve_preview_fetch_url(&msg), None);
}

fn sample_ui_msg(id: &str, tmp_id: &str, ts_ms: i64, status: &str, text: &str) -> Message {
    Message {
        id: id.into(),
        tmp_id: tmp_id.into(),
        conversation_id: "c1".into(),
        sender_id: "me".into(),
        sender_name: String::new(),
        from_me: true,
        is_system: false,
        text: text.into(),
        timestamp_ms: ts_ms,
        status: status.into(),
        is_rcs: true,
        reply_to_id: String::new(),
        reactions: Vec::new(),
        attachments: Vec::new(),
        link_preview: None,
    }
}

#[test]
fn optimistic_sending_promotes_to_sent_and_delivered_in_place_without_duplicate() {
    let tmp_uuid = "6c4216c0-4a8e-4e92-9f0c-112233445566";
    let mut list = Vec::new();

    // 1. Optimistic Sending bubble arrives: list len becomes 1.
    let inserted = upsert_message_in_list(
        &mut list,
        sample_ui_msg(tmp_uuid, tmp_uuid, 1_000, "sending", "hello"),
    );
    assert!(inserted);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, tmp_uuid);
    assert_eq!(list[0].status, "sending");

    // 2. Phone confirms Sent (id="171", tmp_id=tmp_uuid): updates in-place, len stays 1!
    let inserted_confirm = upsert_message_in_list(
        &mut list,
        sample_ui_msg("171", tmp_uuid, 1_005, "sent", "hello"),
    );
    assert!(!inserted_confirm);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "171");
    assert_eq!(list[0].tmp_id, tmp_uuid);
    assert_eq!(list[0].status, "sent");
    assert_eq!(list[0].timestamp_ms, 1_005);

    // 3. Subsequent Delivered receipt (even with empty tmp_id) updates in-place & preserves tmp_id.
    assert!(!upsert_message_in_list(
        &mut list,
        sample_ui_msg("171", "", 1_005, "delivered", "hello"),
    ));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, "delivered");
    assert_eq!(list[0].tmp_id, tmp_uuid);

    // 4. Out-of-order late Sending for same tmp_uuid never downgrades or duplicates "171".
    assert!(!upsert_message_in_list(
        &mut list,
        sample_ui_msg(tmp_uuid, tmp_uuid, 1_000, "sending", "hello"),
    ));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "171");
    assert_eq!(list[0].status, "delivered");

    // 5. Residual duplicate entries collapse cleanly and tie-break by (timestamp_ms DESC, id DESC).
    let mut messy = vec![
        sample_ui_msg("170", "", 2_000, "read", "older id tie"),
        sample_ui_msg("172", "", 2_000, "sent", "server copy"),
        sample_ui_msg("tmp-dup", "tmp-dup", 1_999, "sending", "stale opt"),
    ];
    assert!(!upsert_message_in_list(
        &mut messy,
        sample_ui_msg("172", "tmp-dup", 2_000, "delivered", "server copy"),
    ));
    assert_eq!(messy.len(), 2);
    assert_eq!(messy[0].id, "172");
    assert_eq!(messy[1].id, "170");

    let mapped = crate::backend::mapper::map_message(grcs::Message {
        id: "171".into(),
        tmp_id: Some(tmp_uuid.into()),
        thread_id: "c1".into(),
        sender_id: "me".into(),
        sender_name: String::new(),
        from_me: true,
        is_system: false,
        text: "hello".into(),
        timestamp_ms: 1_005,
        status: grcs::MessageStatus::Sent,
        is_rcs: true,
        reply_to_id: None,
        reactions: Vec::new(),
        attachments: Vec::new(),
        link_preview: None,
    });
    assert_eq!(mapped.tmp_id, tmp_uuid);
}
