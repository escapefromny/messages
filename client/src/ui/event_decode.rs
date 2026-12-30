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

pub(crate) fn matches_incoming_message(existing: &Message, incoming: &Message) -> bool {
    existing.id == incoming.id
        || (!incoming.tmp_id.is_empty()
            && (existing.id == incoming.tmp_id || existing.tmp_id == incoming.tmp_id))
        || (!existing.tmp_id.is_empty() && existing.tmp_id == incoming.id)
}

fn sort_message_list(list: &mut [Message]) {
    list.sort_by(|a, b| {
        b.timestamp_ms
            .cmp(&a.timestamp_ms)
            .then_with(|| b.id.cmp(&a.id))
    });
}

/// Upserts `msg` into `list` (ordered newest-first by `(timestamp_ms DESC, id DESC)`),
/// atomically promoting any matching `tmp_id` optimistic bubble in-place and pruning residual
/// duplicates. Returns `true` when `msg` was inserted as a brand-new bubble.
pub(crate) fn upsert_message_in_list(list: &mut Vec<Message>, mut msg: Message) -> bool {
    if let Some(idx) = list.iter().position(|m| matches_incoming_message(m, &msg)) {
        let stale_optimistic = msg.status == "sending"
            && list[idx].id != msg.id
            && list[idx].tmp_id == msg.id;
        if !stale_optimistic {
            if msg.tmp_id.is_empty() && !list[idx].tmp_id.is_empty() {
                msg.tmp_id = list[idx].tmp_id.clone();
            }
            list[idx] = msg.clone();
        }
        let anchor_id = list[idx].id.clone();
        let anchor_tmp = list[idx].tmp_id.clone();
        let mut i = list.len();
        while i > 0 {
            i -= 1;
            if i != idx
                && (list[i].id == anchor_id
                    || (!anchor_tmp.is_empty()
                        && (list[i].id == anchor_tmp || list[i].tmp_id == anchor_tmp)))
            {
                list.remove(i);
            }
        }
        sort_message_list(list);
        false
    } else {
        list.insert(0, msg);
        sort_message_list(list);
        true
    }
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
#[path = "event_decode_tests.rs"]
mod tests;
