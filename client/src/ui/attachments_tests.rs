use std::time::{Duration, Instant};

use gpui::{
    BorderStyle, Entity, ExternalPaths, FileDropEvent, Modifiers, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use tempfile::TempDir;

use super::*;
use crate::backend::BackendClient;
use crate::window_state::UiState;

fn picture(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut out, format)
        .expect("encode");
    out.into_inner()
}

fn write(dir: &TempDir, name: &str, data: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, data).expect("write");
    path
}

fn draft(name: &str) -> DraftAttachment {
    DraftAttachment {
        file_name: name.to_owned(),
        data: Arc::new(vec![1]),
        thumbnail: None,
        mime_type: "text/plain".to_owned(),
        dimensions: None,
    }
}

fn names(attachments: &[DraftAttachment]) -> Vec<&str> {
    attachments.iter().map(|a| a.file_name.as_str()).collect()
}

#[test]
fn a_picture_gets_its_size_and_a_thumbnail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write(&dir, "wide.PNG", &picture(800, 400, image::ImageFormat::Png));
    let read = DraftAttachment::read(&path).expect("read");
    assert_eq!(read.mime_type, "image/png");
    let thumbnail = read.thumbnail.as_ref().expect("thumbnail");
    let small = image::load_from_memory(thumbnail.bytes()).expect("decode");
    assert_eq!((small.width(), small.height()), (256, 128));
    let input = read.to_input();
    assert_eq!((input.width, input.height), (Some(800), Some(400)));
}

#[test]
fn a_photo_stored_sideways_is_measured_and_shown_upright() {
    let jpeg = picture(80, 40, image::ImageFormat::Jpeg);
    // An Exif segment whose only entry says "turn clockwise".
    let mut exif = b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    exif.extend_from_slice(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
    let turned = [&jpeg[..2], &exif, &jpeg[2..]].concat();
    let (size, thumbnail) = preview(&turned).expect("preview");
    assert_eq!(size, (40, 80));
    let small = image::load_from_memory(thumbnail.bytes()).expect("decode");
    assert!(small.height() > small.width());
}

#[test]
fn files_that_are_not_pictures_have_no_thumbnail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = DraftAttachment::read(&write(&dir, "a.pdf", b"%PDF-1.7")).expect("pdf");
    assert_eq!(pdf.mime_type, "application/pdf");
    assert!(pdf.thumbnail.is_none());
    let broken = DraftAttachment::read(&write(&dir, "a.jpg", b"nope")).expect("broken");
    assert!(broken.thumbnail.is_none());
    let unknown = DraftAttachment::read(&write(&dir, "a.xyz", b"??")).expect("unknown");
    assert_eq!(unknown.mime_type, "application/octet-stream");
}

#[test]
fn what_cannot_be_sent_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let error = |path: &Path| DraftAttachment::read(path).expect_err("refused").to_string();
    assert!(error(dir.path()).ends_with("is not a file"));
    assert_eq!(error(&write(&dir, "a.txt", b"")), "a.txt is empty");
    assert_eq!(error(&dir.path().join("gone.txt")), "can't read gone.txt");
    let huge = dir.path().join("huge.mp4");
    fs::File::create(&huge)
        .and_then(|file| file.set_len(MAX_BYTES + 1))
        .expect("sparse file");
    assert_eq!(error(&huge), "huge.mp4 is larger than 100 MB");
}

#[test]
fn the_reply_goes_with_the_first_and_the_text_with_the_last() {
    let mut sent = Vec::new();
    send_each(vec![draft("a"), draft("b")], "look", Some("m1"), |input| {
        sent.push((input.file_name, input.reply_to_message_id, input.caption));
        Ok(())
    })
    .expect("sent");
    let expected = [
        ("a".to_owned(), Some("m1".to_owned()), None),
        ("b".to_owned(), None, Some("look".to_owned())),
    ];
    assert_eq!(sent, expected);
}

#[test]
fn a_failure_gives_back_what_was_not_sent() {
    let drafts = vec![draft("a"), draft("b"), draft("c")];
    let (unsent, _) = send_each(drafts, "", None, |input| {
        anyhow::ensure!(input.file_name != "b", "offline");
        Ok(())
    })
    .expect_err("b fails");
    assert_eq!(names(&unsent), ["b", "c"]);
}

fn store_thread(dir: &Path) {
    let thread = grcs::Thread {
        id: "c1".to_owned(),
        name: "Alex".to_owned(),
        is_group: false,
        is_rcs: true,
        last_message_preview: String::new(),
        last_message_at_ms: 1,
        last_message_from_me: false,
        last_message_status: grcs::MessageStatus::Read,
        unread: false,
        archived: false,
        pinned: false,
        avatar_hex: String::new(),
        group_avatar_url: None,
        participants: Vec::new(),
    };
    let conn = rusqlite::Connection::open(dir.join("grcs.db")).expect("open store");
    conn.execute(
        "INSERT INTO threads (id, recipient_key, last_message_at_ms, unread, archived, pinned, data_json, updated_at_ms)
         VALUES ('c1', 'k', 1, 0, 0, 0, ?1, 1)",
        [serde_json::to_string(&thread).expect("json")],
    )
    .expect("store thread");
}

/// An unpaired app showing thread `c1`.
fn open_app(cx: &mut TestAppContext) -> (Entity<MessagesApp>, &mut VisualTestContext, TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let client = grcs::Client::open(grcs::Config::new(dir.path())).expect("open grcs");
    store_thread(dir.path());
    cx.executor().allow_parking();
    cx.update(gpui_component::init);
    let (app, cx) = cx.add_window_view(|window, cx| {
        let backend = BackendClient::embedded(client);
        MessagesApp::new(backend, UiState::default(), window, cx)
    });
    wait_until(&app, cx, |app| app.active_conversation().is_some());
    (app, cx, dir)
}

fn wait_until(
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

fn drop_files(cx: &mut VisualTestContext, position: Point<Pixels>, paths: Vec<PathBuf>) {
    cx.run_until_parked();
    let paths = ExternalPaths(paths.into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Pending { position });
    cx.simulate_event(FileDropEvent::Submit { position });
}

fn bottom_right(cx: &mut VisualTestContext) -> Point<Pixels> {
    let size = cx.update(|window, _| window.viewport_size());
    point(size.width, size.height)
}

#[gpui::test]
fn dropped_files_land_in_the_composer_in_order(cx: &mut TestAppContext) {
    let (app, cx, dir) = open_app(cx);
    let photo = write(&dir, "a.png", &picture(8, 8, image::ImageFormat::Png));
    let notes = write(&dir, "b.txt", b"notes");
    let corner = bottom_right(cx);
    let over_messages = corner - point(px(200.0), px(300.0));
    drop_files(cx, over_messages, vec![photo.clone(), dir.path().to_owned(), notes]);
    wait_until(&app, cx, |app| app.attachments_loading == 0);
    let over_composer = corner - point(px(200.0), px(50.0));
    drop_files(cx, over_composer, vec![photo]);
    wait_until(&app, cx, |app| app.attachments.len() == 3);
    app.read_with(cx, |app, _| {
        assert_eq!(names(&app.attachments), ["a.png", "b.txt", "a.png"]);
        let error = app.error_banner.as_deref().expect("the folder is refused");
        assert!(error.starts_with("Can't attach:"), "{error}");
    });
}

#[gpui::test]
fn dragging_over_the_thread_shows_where_to_drop(cx: &mut TestAppContext) {
    let (_app, cx, dir) = open_app(cx);
    let hint_is_shown = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, _| {
            let quads = window.painted_quads();
            quads.iter().any(|q| q.border_style == BorderStyle::Dashed)
        })
    };
    assert!(!hint_is_shown(cx));
    let position = bottom_right(cx) - point(px(200.0), px(300.0));
    let paths = ExternalPaths([dir.path().join("a.txt")].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    assert!(hint_is_shown(cx));
    let over_sidebar = point(px(100.0), px(300.0));
    cx.simulate_event(FileDropEvent::Pending { position: over_sidebar });
    assert!(!hint_is_shown(cx));
    cx.simulate_event(FileDropEvent::Pending { position });
    assert!(hint_is_shown(cx));
    cx.simulate_event(FileDropEvent::Exited);
    assert!(!hint_is_shown(cx));
}

#[gpui::test]
fn files_dropped_on_the_sidebar_are_ignored(cx: &mut TestAppContext) {
    let (app, cx, dir) = open_app(cx);
    let notes = write(&dir, "b.txt", b"notes");
    drop_files(cx, point(px(100.0), px(300.0)), vec![notes]);
    cx.run_until_parked();
    app.read_with(cx, |app, _| assert_eq!(app.attachments_loading, 0));
}

#[gpui::test]
fn backspace_deletes_text_first_and_then_attachments(cx: &mut TestAppContext) {
    let (app, cx, dir) = open_app(cx);
    let paths = vec![write(&dir, "a.txt", b"a"), write(&dir, "b.txt", b"b")];
    app.update_in(cx, |app, window, cx| app.attach_files(paths, window, cx));
    wait_until(&app, cx, |app| app.attachments_loading == 0);
    // Attaching put the cursor in the text.
    cx.simulate_input("x");
    let left = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("backspace");
        app.read_with(cx, |app, cx| {
            let text = app.composer.read(cx).value().to_string();
            (text, app.attachments.len())
        })
    };
    assert_eq!(left(cx), (String::new(), 2));
    assert_eq!(left(cx), (String::new(), 1));
    assert_eq!(left(cx), (String::new(), 0));
    assert_eq!(left(cx), (String::new(), 0));
}

#[gpui::test]
fn the_corner_button_removes_its_own_attachment(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update(cx, |app, cx| {
        app.attachments = vec![draft("a"), draft("b")];
        cx.notify();
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("remove-attachment-0").expect("drawn");
    cx.simulate_click(button.center(), Modifiers::default());
    app.read_with(cx, |app, _| assert_eq!(names(&app.attachments), ["b"]));
}

#[gpui::test]
fn the_picker_attaches_what_was_chosen(cx: &mut TestAppContext) {
    let (app, cx, dir) = open_app(cx);
    let chosen = write(&dir, "a.txt", b"a");
    app.update_in(cx, |app, window, cx| app.pick_attachments(window, cx));
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple && !options.directories);
        Some(vec![chosen])
    });
    wait_until(&app, cx, |app| names(&app.attachments) == ["a.txt"]);
}

#[gpui::test]
fn a_failed_send_puts_the_draft_back(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update_in(cx, |app, window, cx| {
        app.attachments = vec![draft("a")];
        app.composer
            .update(cx, |input, cx| input.set_value("look", window, cx));
        app.send_draft(window, cx);
        assert!(app.attachments.is_empty());
        assert_eq!(app.attachments_sending, 1);
    });
    wait_until(&app, cx, |app| app.attachments_sending == 0);
    app.read_with(cx, |app, cx| {
        assert_eq!(names(&app.attachments), ["a"]);
        assert_eq!(app.composer.read(cx).value().as_ref(), "look");
        assert!(app.error_banner.as_deref().is_some_and(|e| e.starts_with("Send failed")));
    });
}

#[gpui::test]
fn a_send_waits_for_files_that_are_still_being_read(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update_in(cx, |app, window, cx| {
        app.attachments = vec![draft("a")];
        app.attachments_loading = 1;
        app.send_draft(window, cx);
        assert_eq!(names(&app.attachments), ["a"]);
        assert_eq!(app.attachments_sending, 0);
    });
}
