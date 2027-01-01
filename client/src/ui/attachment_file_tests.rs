use super::*;
use crate::ui::test_app::{picture, write};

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
