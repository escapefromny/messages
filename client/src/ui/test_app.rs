//! An app to click and type in, for tests.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use image::DynamicImage;
use tempfile::TempDir;

use crate::backend::BackendClient;
use crate::ui::MessagesApp;
use crate::ui::attachment_file::DraftAttachment;
use crate::window_state::UiState;

fn store_thread(dir: &Path, id: &str, name: &str, last_message_at_ms: i64) {
    let thread = grcs::Thread {
        id: id.to_owned(),
        name: name.to_owned(),
        is_group: false,
        is_rcs: true,
        last_message_preview: String::new(),
        last_message_at_ms,
        last_message_from_me: false,
        last_message_status: grcs::MessageStatus::Read,
        unread: false,
        archived: false,
        pinned: false,
        avatar_hex: String::new(),
        group_avatar_url: None,
        participants: Vec::new(),
    };
    let json = serde_json::to_string(&thread).expect("json");
    let conn = rusqlite::Connection::open(dir.join("grcs.db")).expect("open store");
    conn.execute(
        "INSERT INTO threads (id, recipient_key, last_message_at_ms, unread, archived, pinned, data_json, updated_at_ms)
         VALUES (?1, ?1, ?2, 0, 0, 0, ?3, 1)",
        rusqlite::params![id, last_message_at_ms, json],
    )
    .expect("store thread");
}

/// An unpaired app showing thread `c1`, with Alex. There is also `c2`, with Sam.
pub(super) fn open_app(
    cx: &mut TestAppContext,
) -> (Entity<MessagesApp>, &mut VisualTestContext, TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let client = grcs::Client::open(grcs::Config::new(dir.path())).expect("open grcs");
    store_thread(dir.path(), "c1", "Alex", 2);
    store_thread(dir.path(), "c2", "Sam", 1);
    cx.executor().allow_parking();
    cx.update(gpui_component::init);
    let (app, cx) = cx.add_window_view(|window, cx| {
        let backend = BackendClient::embedded(client);
        MessagesApp::new(backend, UiState::default(), window, cx)
    });
    wait_until(&app, cx, |app| app.active_conversation().is_some());
    cx.run_until_parked();
    (app, cx, dir)
}

pub(super) fn wait_until(
    app: &Entity<MessagesApp>,
    cx: &mut VisualTestContext,
    done: impl Fn(&MessagesApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        cx.run_until_parked();
        if app.read_with(cx, |app, _| done(app)) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn picture(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut out, format)
        .expect("encode");
    out.into_inner()
}

pub(super) fn write(dir: &TempDir, name: &str, data: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, data).expect("write");
    path
}

pub(super) fn draft(name: &str) -> DraftAttachment {
    DraftAttachment::new(name.to_owned(), "text/plain".to_owned(), vec![1])
}

pub(super) fn names(attachments: &[DraftAttachment]) -> Vec<&str> {
    attachments.iter().map(|a| a.file_name.as_str()).collect()
}
