//! End-to-end tests for `BackendClient` (`Embedded` vs `Remote`) using `tempfile::tempdir()`.

use std::time::{Duration, Instant};

use rusqlite::{Connection, params};

use crate::api::DaemonEvent;
use crate::backend::BackendClient;
use crate::backend::mock_relay_test::{
    MockRelay, TestCrypto, seed_sqlite_fixtures, write_test_session_json,
};
use crate::config::Config;

fn seed_domain_rows(dir: &std::path::Path) {
    let conn = Connection::open(dir.join("grcs.db")).expect("open sqlite");
    let thread = grcs::Thread {
        id: "conv-1".to_owned(),
        name: String::new(),
        is_group: false,
        is_rcs: true,
        last_message_preview: "Hello from phone".to_owned(),
        last_message_at_ms: 1_700_000_005_000,
        last_message_from_me: false,
        last_message_status: grcs::MessageStatus::Read,
        unread: true,
        archived: false,
        pinned: false,
        avatar_hex: "#1A73E8".to_owned(),
        group_avatar_url: None,
        participants: vec![
            grcs::Participant {
                id: "part-me".to_owned(),
                name: "Me".to_owned(),
                first_name: "Me".to_owned(),
                phone: "+15550199999".to_owned(),
                formatted_phone: "(555) 019-9999".to_owned(),
                avatar_hex: "#188038".to_owned(),
                contact_id: None,
                is_me: true,
            },
            grcs::Participant {
                id: "part-alex".to_owned(),
                name: "Alex Rivera".to_owned(),
                first_name: "Alex".to_owned(),
                phone: "+15550100777".to_owned(),
                formatted_phone: "(555) 010-0777".to_owned(),
                avatar_hex: "#1A73E8".to_owned(),
                contact_id: Some("contact-7".to_owned()),
                is_me: false,
            },
        ],
    };
    conn.execute(
        "INSERT INTO threads (id, recipient_key, last_message_at_ms, unread, archived, pinned, data_json, updated_at_ms)
         VALUES (?1, '+15550100777', ?2, 1, 0, 0, ?3, 1000)",
        params![
            thread.id,
            thread.last_message_at_ms,
            serde_json::to_string(&thread).unwrap()
        ],
    )
    .expect("seed thread");

    let message = grcs::Message {
        id: "msg-1".to_owned(),
        tmp_id: None,
        thread_id: "conv-1".to_owned(),
        sender_id: "part-alex".to_owned(),
        sender_name: "Alex Rivera".to_owned(),
        from_me: false,
        is_system: false,
        text: "Hello from phone".to_owned(),
        timestamp_ms: 1_700_000_005_000,
        status: grcs::MessageStatus::Delivered,
        is_rcs: true,
        reply_to_id: None,
        reactions: Vec::new(),
        attachments: vec![grcs::Attachment {
            id: "att-1".to_owned(),
            media_id: "att-media-1".to_owned(),
            mime_type: "image/png".to_owned(),
            file_name: Some("photo.png".to_owned()),
            size_bytes: 18,
            width: Some(64),
            height: Some(64),
        }],
        link_preview: Some(grcs::LinkPreview {
            url: "https://example.com".to_owned(),
            title: Some("Example".to_owned()),
            description: None,
            site_name: Some("example.com".to_owned()),
            image_url: Some("https://example.com/og.png".to_owned()),
            image_media_id: Some("att-media-1".to_owned()),
        }),
    };
    conn.execute(
        "INSERT INTO messages (id, tmp_id, thread_id, sender_id, timestamp_ms, status, text, data_json, updated_at_ms)
         VALUES (?1, NULL, ?2, ?3, ?4, 'delivered', ?5, ?6, 1000)",
        params![
            message.id,
            message.thread_id,
            message.sender_id,
            message.timestamp_ms,
            message.text,
            serde_json::to_string(&message).unwrap()
        ],
    )
    .expect("seed message");

    for contact in [
        grcs::Contact {
            id: "contact-7".to_owned(),
            participant_id: Some("part-alex".to_owned()),
            name: "Alex Rivera".to_owned(),
            phone: "+15550100777".to_owned(),
            formatted_phone: "(555) 010-0777".to_owned(),
            avatar_hex: "#1A73E8".to_owned(),
        },
        grcs::Contact {
            id: "contact-8".to_owned(),
            participant_id: Some("part-sam".to_owned()),
            name: "Sam Chen".to_owned(),
            phone: "+15550100888".to_owned(),
            formatted_phone: "(555) 010-0888".to_owned(),
            avatar_hex: "#D93025".to_owned(),
        },
    ] {
        conn.execute(
            "INSERT INTO contacts (id, participant_id, name, phone, data_json, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, 1000)",
            params![
                contact.id,
                contact.participant_id,
                contact.name,
                contact.phone,
                serde_json::to_string(&contact).unwrap()
            ],
        )
        .expect("seed contact");
    }
}

fn recv_until<F>(rx: &async_channel::Receiver<DaemonEvent>, mut pred: F) -> Vec<DaemonEvent>
where
    F: FnMut(&[DaemonEvent]) -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut collected = Vec::new();
    while Instant::now() < deadline {
        while let Ok(evt) = rx.try_recv() {
            collected.push(evt);
            if pred(&collected) {
                return collected;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    collected
}

#[test]
fn backend_from_config_defaults_to_embedded_and_switches_on_daemon_url() {
    let dir = tempfile::tempdir().unwrap();
    let embedded_cfg = Config {
        daemon_url: None,
        data_dir: Some(dir.path().to_path_buf()),
    };
    let embedded = BackendClient::from_config(&embedded_cfg).unwrap();
    assert!(embedded.is_embedded());
    assert_eq!(embedded.health().unwrap().state, "unpaired");

    let remote_cfg = Config {
        daemon_url: Some("http://127.0.0.1:8742".to_owned()),
        data_dir: Some(dir.path().to_path_buf()),
    };
    let remote = BackendClient::from_config(&remote_cfg).unwrap();
    assert!(!remote.is_embedded());
}

#[test]
fn embedded_backend_e2e_threads_messages_media_avatars_events_reactions_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let crypto = TestCrypto::fixed();
    write_test_session_json(dir.path(), &crypto);

    // First open imports session.json and initializes SQLite schema cleanly:
    {
        let init = grcs::Client::open(grcs::Config::new(dir.path())).unwrap();
        assert!(init.is_paired());
    }
    seed_sqlite_fixtures(dir.path());
    seed_domain_rows(dir.path());

    let relay = MockRelay::start(crypto);
    let client = grcs::Client::open(
        grcs::Config::new(dir.path())
            .with_relay_url(relay.base_url())
            .with_fast_timeouts(),
    )
    .unwrap();
    let backend = BackendClient::embedded(client.clone());

    // Start background event stream (triggers connect() when paired + replays events_since(0)):
    let rx = backend.spawn_event_stream(0);
    let startup_events = recv_until(&rx, |evts| {
        evts.iter().any(|e| {
            e.kind == "status"
                && e.payload.get("state").and_then(|v| v.as_str()) == Some("connected")
        })
    });
    assert!(startup_events.iter().any(|e| e.kind == "status"));
    assert_eq!(backend.health().unwrap().state, "connected");
    assert_eq!(
        backend.health().unwrap().account,
        "test-account@example.com"
    );

    // Threads + participant avatar URL mapping:
    let convs = backend.list_conversations(50).unwrap();
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].display_name(), "Alex Rivera");
    assert_eq!(convs[0].resolved_avatar_url(), "/v1/contacts/contact-7/avatar");

    // Messages + attachment URL + cached link-preview image media route:
    let msgs = backend.fetch_messages("conv-1", 50).unwrap();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].attachments[0].url, "/v1/media/att-media-1");
    assert_eq!(
        msgs[0].link_preview.as_ref().unwrap().image_url,
        "/v1/media/att-media-1"
    );

    // Media & contact avatar routing:
    let (media_ct, media_bytes) = backend.fetch_media("/v1/media/att-media-1").unwrap();
    assert_eq!(media_ct, "image/png");
    assert!(media_bytes.ends_with(b"test-image"));

    let (av_ct, av_bytes) = backend.fetch_media("/v1/contacts/contact-7/avatar").unwrap();
    assert_eq!(av_ct, "image/png");
    assert!(av_bytes.ends_with(b"avatar-bytes"));
    assert!(backend.fetch_media("/v1/unknown/path").is_err());

    // Contacts + case-insensitive & digits filtering:
    let all_contacts = backend.list_contacts("", false).unwrap();
    assert_eq!(all_contacts.len(), 2);
    assert_eq!(all_contacts[0].avatar_url, "/v1/contacts/contact-7/avatar");
    let filtered_name = backend.list_contacts("RIVERA", false).unwrap();
    assert_eq!(filtered_name.len(), 1);
    assert_eq!(filtered_name[0].id, "contact-7");
    let filtered_digits = backend.list_contacts("010-0888", false).unwrap();
    assert_eq!(filtered_digits.len(), 1);
    assert_eq!(filtered_digits[0].id, "contact-8");

    // Send message, mark read, react, takeover, and delete — verifying live DaemonEvent bridge:
    let sent = backend
        .send_message("conv-1", "Reply from desktop", Some("msg-1"))
        .unwrap();
    assert!(!sent.tmp_id.is_empty());

    backend.mark_read("conv-1", "msg-1").unwrap();
    backend.send_reaction("msg-1", "👍", false).unwrap();
    assert_eq!(
        backend.fetch_messages("conv-1", 50).unwrap()[1].reactions[0].emoji,
        "👍"
    );
    assert_eq!(backend.takeover_session().unwrap().state, "connected");
    backend.delete_message("msg-1").unwrap();

    let live_events = recv_until(&rx, |evts| evts.iter().any(|e| e.kind == "message_deleted"));
    assert!(live_events.iter().any(|e| e.kind == "message"));
    assert!(live_events.iter().any(|e| e.kind == "message_deleted"));

    let remaining = backend.fetch_messages("conv-1", 50).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, sent.tmp_id);

    let actions = relay.actions_seen();
    assert!(actions.contains(&3));  // SendMessage
    assert!(actions.contains(&10)); // MessageRead
    assert!(actions.contains(&38)); // SendReaction
    assert!(actions.contains(&23)); // DeleteMessage

    drop(rx);
    let _ = client.disconnect();
    relay.close_stream();

    let resolved = backend
        .create_conversation(&["+15550100777".to_owned()], None)
        .unwrap();
    assert_eq!(resolved.id, "conv-1");
    assert!(backend.fetch_link_preview("http://127.0.0.1/private").is_err());
}
