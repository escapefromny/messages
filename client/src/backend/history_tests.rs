use std::path::Path;

use prost::Message as _;
use rusqlite::{Connection, params};
use tempfile::TempDir;

use super::mock_relay_test::{MockRelay, TestCrypto, write_test_session_json};
use super::*;

/// Stores messages of thread `c1` directly, as if they had been pushed.
fn store_messages(dir: &Path, ids: std::ops::RangeInclusive<i64>) {
    let conn = Connection::open(dir.join("grcs.db")).unwrap();
    for n in ids {
        let message = grcs::Message {
            id: n.to_string(),
            tmp_id: None,
            thread_id: "c1".to_owned(),
            sender_id: "p1".to_owned(),
            sender_name: String::new(),
            from_me: false,
            is_system: false,
            text: format!("message {n}"),
            timestamp_ms: n,
            status: grcs::MessageStatus::Delivered,
            is_rcs: true,
            reply_to_id: None,
            reactions: Vec::new(),
            attachments: Vec::new(),
            link_preview: None,
        };
        conn.execute(
            "INSERT INTO messages (id, thread_id, sender_id, timestamp_ms, status, text, data_json, updated_at_ms)
             VALUES (?1, 'c1', 'p1', ?2, 'delivered', ?3, ?4, 0)",
            params![message.id, n, message.text, serde_json::to_string(&message).unwrap()],
        )
        .unwrap();
    }
}

#[derive(Clone, PartialEq, prost::Message)]
struct WireMessage {
    #[prost(string, tag = "1")]
    id: String,
    #[prost(int64, tag = "5")]
    timestamp_us: i64,
    #[prost(string, tag = "7")]
    thread_id: String,
}

#[derive(Clone, PartialEq, prost::Message)]
struct WirePage {
    #[prost(message, repeated, tag = "2")]
    messages: Vec<WireMessage>,
}

/// What the mock phone answers to a history request: messages 3, 2 and 1 of thread `c1`.
pub(crate) fn history_response() -> Vec<u8> {
    let message = |n: i64| WireMessage {
        id: n.to_string(),
        timestamp_us: n * 1000,
        thread_id: "c1".to_owned(),
    };
    WirePage {
        messages: vec![message(3), message(2), message(1)],
    }
    .encode_to_vec()
}

/// A client connected to a mock phone, with only message 3 of thread `c1` stored.
pub(crate) fn connected_client_with_live_message() -> (MockRelay, grcs::Client, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let crypto = TestCrypto::fixed();
    write_test_session_json(dir.path(), &crypto);
    let relay = MockRelay::start(crypto);
    let config = grcs::Config::new(dir.path()).with_relay_url(relay.base_url());
    let client = grcs::Client::open(config).unwrap();
    store_messages(dir.path(), 3..=3);
    client.connect().unwrap();
    (relay, client, dir)
}

#[test]
fn offline_history_pages_through_local_messages() {
    let dir = tempfile::tempdir().unwrap();
    let client = grcs::Client::open(grcs::Config::new(dir.path())).unwrap();
    store_messages(dir.path(), 1..=5);
    let backend = BackendClient::embedded(client);
    assert!(backend.sync_messages("c1", 50).unwrap().is_none());
    let newest = backend.fetch_messages("c1", 2).unwrap();
    let older = backend.fetch_older_messages(&newest[1], 2).unwrap();
    assert!(!older.from_phone);
    let older = older.messages;
    let ids: Vec<&str> = newest.iter().chain(&older).map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["5", "4", "3", "2"]);
    let last = backend.fetch_older_messages(&older[1], 2).unwrap();
    assert_eq!(last.messages.len(), 1);
    let beyond = backend.fetch_older_messages(&last.messages[0], 2);
    assert!(beyond.is_err(), "only the phone knows whether the thread starts here");
}

#[test]
fn remote_daemon_has_no_sync_or_older_pages() {
    let backend = BackendClient::Remote(HttpClient::new("http://127.0.0.1:1"));
    assert!(backend.sync_messages("c1", 50).unwrap().is_none());
    let message = serde_json::from_value(serde_json::json!({"id": "1", "conversation_id": "c1"}));
    let older = backend.fetch_older_messages(&message.unwrap(), 50).unwrap();
    assert!(older.messages.is_empty());
}
