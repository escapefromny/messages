use gpui::{
    BorderStyle, Entity, ExternalPaths, FileDropEvent, Image, ImageFormat, Modifiers, Pixels, Point,
    TestAppContext, VisualTestContext, point, px,
};

use super::*;
use crate::ui::test_app::{draft, names, open_app, picture, wait_until, write};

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
    wait_until(&app, cx, |app| app.draft().loading == 0);
    let over_composer = corner - point(px(200.0), px(50.0));
    drop_files(cx, over_composer, vec![photo]);
    wait_until(&app, cx, |app| app.draft().attachments.len() == 3);
    app.read_with(cx, |app, _| {
        assert_eq!(names(&app.draft().attachments), ["a.png", "b.txt", "a.png"]);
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
    app.read_with(cx, |app, _| assert_eq!(app.draft().loading, 0));
}

#[gpui::test]
fn backspace_deletes_text_first_and_then_attachments(cx: &mut TestAppContext) {
    let (app, cx, dir) = open_app(cx);
    let paths = vec![write(&dir, "a.txt", b"a"), write(&dir, "b.txt", b"b")];
    app.update_in(cx, |app, window, cx| app.attach_files(paths, window, cx));
    wait_until(&app, cx, |app| app.draft().loading == 0);
    // Attaching put the cursor in the text.
    cx.simulate_input("x");
    let left = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("backspace");
        app.read_with(cx, |app, cx| {
            let text = app.composer.read(cx).value().to_string();
            (text, app.draft().attachments.len())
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
        app.draft_mut("c1").attachments = vec![draft("a"), draft("b")];
        cx.notify();
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("remove-attachment-0").expect("drawn");
    cx.simulate_click(button.center(), Modifiers::default());
    app.read_with(cx, |app, _| assert_eq!(names(&app.draft().attachments), ["b"]));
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
    wait_until(&app, cx, |app| names(&app.draft().attachments) == ["a.txt"]);
}

#[gpui::test]
fn a_failed_send_puts_the_draft_back(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update_in(cx, |app, window, cx| {
        app.draft_mut("c1").attachments = vec![draft("a")];
        app.composer
            .update(cx, |input, cx| input.set_value("look", window, cx));
        app.send_draft(window, cx);
        assert!(app.draft().attachments.is_empty());
        assert_eq!(app.draft().sending, 1);
    });
    wait_until(&app, cx, |app| app.draft().sending == 0);
    app.read_with(cx, |app, cx| {
        assert_eq!(names(&app.draft().attachments), ["a"]);
        assert_eq!(app.composer.read(cx).value().as_ref(), "look");
        assert!(app.error_banner.as_deref().is_some_and(|e| e.starts_with("Send failed")));
    });
}

#[gpui::test]
fn a_send_waits_for_files_that_are_still_being_read(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update_in(cx, |app, window, cx| {
        app.draft_mut("c1").attachments = vec![draft("a")];
        app.draft_mut("c1").loading = 1;
        app.send_draft(window, cx);
        assert_eq!(names(&app.draft().attachments), ["a"]);
        assert_eq!(app.draft().sending, 0);
    });
}

/// Pastes with the keyboard, with the cursor in the composer.
fn paste(app: &Entity<MessagesApp>, cx: &mut VisualTestContext, item: ClipboardItem) {
    app.update_in(cx, |app, window, cx| {
        app.composer.update(cx, |input, cx| input.focus(window, cx));
    });
    cx.write_to_clipboard(item);
    cx.run_until_parked();
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
}

#[gpui::test]
fn a_pasted_picture_is_attached(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    let png = picture(8, 4, image::ImageFormat::Png);
    let screenshot = Image::from_bytes(ImageFormat::Png, png);
    paste(&app, cx, ClipboardItem::new_image(&screenshot));
    wait_until(&app, cx, |app| names(&app.draft().attachments) == ["image.png"]);
    app.read_with(cx, |app, cx| {
        assert!(app.draft().attachments[0].thumbnail.is_some());
        assert!(app.composer.read(cx).value().is_empty());
    });
}

#[gpui::test]
fn pasted_text_is_still_text(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    let png = picture(8, 4, image::ImageFormat::Png);
    // A spreadsheet offers copied cells as both.
    let mut entries = ClipboardItem::new_string("1\t2".to_owned());
    entries.entries.push(Image::from_bytes(ImageFormat::Png, png).into());
    paste(&app, cx, entries);
    app.read_with(cx, |app, cx| {
        assert_eq!(app.composer.read(cx).value().as_ref(), "1\t2");
        assert_eq!(app.draft().loading + app.draft().attachments.len(), 0);
    });
}
