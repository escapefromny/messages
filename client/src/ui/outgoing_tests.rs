use std::sync::Arc;

use gpui::{Image, ImageFormat, TestAppContext};

use super::*;
use crate::api::{Attachment, BackendEvent};
use crate::ui::test_app::{draft, names, open_app, picture};

/// Sends a draft and describes each message: its text or file, caption and reply.
fn sent(text: &str, files: &[&str], is_rcs: bool) -> Vec<String> {
    let mut sent = Vec::new();
    let attachments = files.iter().map(|name| draft(name)).collect();
    send_each(text, attachments, Some("m1"), is_rcs, |part| {
        sent.push(match part {
            Outgoing::Text { text, reply_to_id } => format!("{text} {reply_to_id:?}"),
            Outgoing::File(input) => {
                let (caption, reply) = (input.caption, input.reply_to_message_id);
                format!("{} {caption:?} {reply:?}", input.file_name)
            }
        });
        Ok(())
    })
    .expect("sent");
    sent
}

#[test]
fn in_rcs_the_text_goes_first_on_its_own() {
    let expected = [r#"look Some("m1")"#, "a None None", "b None None"];
    assert_eq!(sent("look", &["a", "b"], true), expected);
}

#[test]
fn in_mms_the_text_goes_with_the_last_attachment() {
    let expected = [r#"a None Some("m1")"#, r#"b Some("look") None"#];
    assert_eq!(sent("look", &["a", "b"], false), expected);
}

#[test]
fn text_or_files_alone_are_sent_the_same_way_in_both() {
    for is_rcs in [true, false] {
        assert_eq!(sent("look", &[], is_rcs), [r#"look Some("m1")"#]);
        assert_eq!(sent("", &["a"], is_rcs), [r#"a None Some("m1")"#]);
    }
}

/// Sends "look" with files a, b and c, where everything from `fails` on is refused.
fn left_after(fails: &str, is_rcs: bool) -> (String, Vec<String>) {
    let attachments = ["a", "b", "c"].map(draft).to_vec();
    let unsent = send_each("look", attachments, None, is_rcs, |part| {
        let name = match &part {
            Outgoing::Text { text, .. } => text,
            Outgoing::File(input) => input.file_name.as_str(),
        };
        anyhow::ensure!(name != fails, "offline");
        Ok(())
    })
    .expect_err("refused");
    let files = names(&unsent.attachments);
    (unsent.text, files.into_iter().map(str::to_owned).collect())
}

#[test]
fn a_failure_gives_back_only_what_was_not_sent() {
    let files = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(left_after("look", true), ("look".into(), files(&["a", "b", "c"])));
    assert_eq!(left_after("b", true), (String::new(), files(&["b", "c"])));
    assert_eq!(left_after("b", false), ("look".into(), files(&["b", "c"])));
}

fn sent_picture(id: &str, url: &str) -> Message {
    Message {
        id: id.to_owned(),
        tmp_id: "tmp".to_owned(),
        conversation_id: "c1".to_owned(),
        from_me: true,
        timestamp_ms: 1,
        attachments: vec![Attachment {
            id: url.to_owned(),
            mime_type: "image/png".to_owned(),
            url: url.to_owned(),
            ..Attachment::default()
        }],
        ..Message::default()
    }
}

#[gpui::test]
fn a_sent_picture_stays_up_while_the_phone_confirms_it(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    let png = picture(8, 8, image::ImageFormat::Png);
    let original = Arc::new(Image::from_bytes(ImageFormat::Png, png));
    app.update(cx, |app, cx| {
        let uploaded = MediaState::Ready(original.clone());
        app.media.insert("uploaded".to_owned(), uploaded);
        let is_shown = |app: &MessagesApp, id: &str| {
            let list = &app.messages["c1"];
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].id, id);
            let media = app.media.get(&list[0].attachments[0].url);
            assert!(
                matches!(media, Some(MediaState::Ready(shown)) if Arc::ptr_eq(shown, &original))
            );
        };
        // What the phone really reports: no address at first, and then a new one.
        for (id, url) in [("tmp", "uploaded"), ("209", ""), ("209", "final")] {
            let event = BackendEvent::Messages(vec![sent_picture(id, url)]);
            app.handle_backend_event(event, cx);
            is_shown(app, id);
        }
        // Polling reads the same messages from the store, and can come at any point.
        app.apply_newest_page("c1".to_owned(), vec![sent_picture("209", "")], true, cx);
        is_shown(app, "209");
        app.apply_newest_page("c1".to_owned(), vec![sent_picture("209", "other")], true, cx);
        is_shown(app, "209");
    });
}

#[gpui::test]
fn pictures_of_others_are_left_alone(cx: &mut TestAppContext) {
    let (app, cx, _dir) = open_app(cx);
    app.update(cx, |app, _| {
        let png = picture(8, 8, image::ImageFormat::Png);
        let shown = Arc::new(Image::from_bytes(ImageFormat::Png, png));
        app.media.insert("a".to_owned(), MediaState::Ready(shown));
        let received = |url| Message {
            from_me: false,
            ..sent_picture("1", url)
        };
        app.messages.insert("c1".to_owned(), vec![received("a")]);
        app.keep_pictures(&mut [received("b")]);
        assert!(!app.media.contains_key("b"));
    });
}
