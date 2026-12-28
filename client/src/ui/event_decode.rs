//! Pure event decoding, link-preview URL resolution, and status-banner helpers for UI sync/render.

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::api::{Health, Message};
use crate::ui::links;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BannerTone {
    Warning,
    Destructive,
    Neutral,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StatusBannerSpec {
    pub label: &'static str,
    pub show_takeover: bool,
    pub tone: BannerTone,
}

pub(crate) fn status_banner_spec(state: &str) -> Option<StatusBannerSpec> {
    match state {
        "displaced" => Some(StatusBannerSpec {
            label: "Messages is open in another window.",
            show_takeover: true,
            tone: BannerTone::Warning,
        }),
        "phone_offline" => Some(StatusBannerSpec {
            label: "Phone is not responding — sends may fail until it reconnects.",
            show_takeover: false,
            tone: BannerTone::Warning,
        }),
        "auth_expired" => Some(StatusBannerSpec {
            label: "Session expired — run `efny-messages pair` to reconnect.",
            show_takeover: false,
            tone: BannerTone::Destructive,
        }),
        "reconnecting" => Some(StatusBannerSpec {
            label: "Reconnecting to phone...",
            show_takeover: false,
            tone: BannerTone::Neutral,
        }),
        "disconnected" => Some(StatusBannerSpec {
            label: "Offline — reconnecting to Google Messages...",
            show_takeover: false,
            tone: BannerTone::Neutral,
        }),
        "unpaired" => Some(StatusBannerSpec {
            label: "Not paired — run `efny-messages pair` first.",
            show_takeover: false,
            tone: BannerTone::Destructive,
        }),
        _ => None,
    }
}

/// Resolves the URL that needs OpenGraph `fetch_link_preview` (returns `None` when a cached
/// `/v1/media/...` thumbnail URL is already attached to `msg.link_preview`).
pub(crate) fn resolve_preview_fetch_url(msg: &Message) -> Option<String> {
    if let Some(lp) = msg.link_preview.as_ref() {
        if !lp.image_url.is_empty() {
            return None;
        }
        let trimmed = lp.url.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    links::first_url(&msg.text)
}

/// Decodes either a single JSON object (`Embedded` events) or a JSON array (`Remote` `messagesd` SSE).
pub(crate) fn decode_one_or_many<T: DeserializeOwned>(payload: Value) -> Vec<T> {
    if payload.is_array() {
        serde_json::from_value::<Vec<T>>(payload).unwrap_or_default()
    } else {
        serde_json::from_value::<T>(payload).into_iter().collect()
    }
}

pub(crate) fn extract_deleted_message_id(payload: &Value) -> Option<&str> {
    payload
        .get("message_id")
        .or_else(|| payload.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

pub(crate) fn apply_status_payload(health: &mut Health, payload: &Value) {
    if let Some(st) = payload.get("state").and_then(Value::as_str) {
        health.state = st.to_owned();
    }
    if let Some(d) = payload.get("detail").and_then(Value::as_str) {
        health.detail = d.to_owned();
    }
    if health.state == "unpaired" {
        health.account.clear();
    } else if let Some(acc) = payload.get("account").and_then(Value::as_str)
        && !acc.is_empty()
    {
        health.account = acc.to_owned();
    }
}

#[cfg(test)]
mod tests {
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
}
