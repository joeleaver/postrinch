use serde_json::json;

use super::*;
use crate::social_test_world::{ADA, GENERAL, file, world};

fn picture(id: &str) -> TrayItem {
    TrayItem {
        media: DraftMedia::Uploaded {
            attachment: json!({ "id": id, "mime": "image/png" }),
        },
        kind: TrayKind::Picture,
        ..file(id)
    }
}

fn writing(w: &crate::social_test_world::World, kind: ContentKind) -> Writer {
    let writer = Writer::new(rinch::prelude::Signal::new(Vec::new()));
    let draft = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), None, kind)
        .unwrap();
    writer.open_draft(draft, false, "both");
    writer
}

/// A file asked for in the opening shown arrives, to go where `goes` says.
fn arrives(writer: Writer, goes: Goes, item: Result<TrayItem, String>) {
    writer.joining.update(|n| *n += 1);
    writer.arrived(writer.session.get(), goes, item);
}

#[test]
fn a_picture_for_the_caret_is_placed_and_kept_once_the_body_has_it() {
    let w = world();
    let writer = writing(&w, ContentKind::Article);
    arrives(writer, Goes::Caret(7), Ok(picture("p")));
    let pictures = writer.pictures.get();
    assert_eq!(pictures.len(), 1);
    assert_ne!(pictures[0].n, 0, "numbered as a tile");
    assert_eq!(writer.placing.get(), [(7, pictures[0].n, "p".to_owned())]);
    assert_eq!(writer.joining.get(), 0);
    // Not in the body yet, so not kept yet.
    assert!(w.drafts().iter().all(|d| d.attachments.is_empty()));
}

#[test]
fn a_file_for_the_caret_and_anything_in_a_memo_go_after_the_text() {
    let w = world();
    let writer = writing(&w, ContentKind::Article);
    arrives(writer, Goes::Caret(1), Ok(file("f")));
    assert!(writer.pictures.get().is_empty());
    assert_eq!(writer.files.get().len(), 1);
    assert_eq!(w.drafts()[0].attachments.len(), 1);

    let memo = writing(&w, ContentKind::Memo);
    arrives(memo, Goes::Caret(1), Ok(picture("p")));
    assert!(memo.pictures.get().is_empty());
    assert_eq!(memo.files.get().len(), 1);
}

#[test]
fn only_a_picture_is_a_cover_and_a_file_that_fails_says_why() {
    let w = world();
    let writer = writing(&w, ContentKind::Article);
    writer.typed_body("With a cover".into());
    arrives(writer, Goes::Cover, Ok(file("notes.txt")));
    assert_eq!(writer.cover.get(), None);
    assert_eq!(
        writer.error.get().as_deref(),
        Some("notes.txt is not a picture, so it can\u{2019}t be the cover.")
    );
    arrives(writer, Goes::Cover, Ok(picture("c")));
    assert!(writer.cover.get().is_some());
    assert!(w.drafts()[0].cover.is_some());
    writer.remove_cover();
    assert_eq!(w.drafts()[0].cover, None);

    writer.publish.set(true);
    arrives(
        writer,
        Goes::After,
        Err("big.mov could not be read.".into()),
    );
    assert_eq!(
        writer.error.get().as_deref(),
        Some("big.mov could not be read.")
    );
    assert!(!writer.publish.get(), "Publish doesn't go without it");
}

#[test]
fn a_file_for_an_opening_gone_is_dropped() {
    let w = world();
    let writer = writing(&w, ContentKind::Article);
    let session = writer.session.get();
    writer.close();
    writer.arrived(session, Goes::After, Ok(file("late")));
    assert!(writer.files.get().is_empty());
}

#[test]
fn a_picture_the_caret_could_not_take_goes_after_the_text_and_can_be_taken_out() {
    let w = world();
    let writer = writing(&w, ContentKind::Article);
    arrives(writer, Goes::Caret(1), Ok(picture("p")));
    let n = writer.pictures.get()[0].n;
    writer.not_placed(n);
    assert!(writer.pictures.get().is_empty());
    assert_eq!(writer.files.get().len(), 1);
    assert_eq!(w.drafts()[0].attachments.len(), 1);
    writer.remove_file(n);
    assert!(writer.files.get().is_empty());
}

#[test]
fn the_foot_says_what_is_being_read_or_going_up() {
    assert_eq!(files_status(0, false, None), "");
    assert_eq!(
        files_status(0, false, Some((1, 3))),
        "Uploading 1 of 3\u{2026}"
    );
    assert_eq!(files_status(2, false, None), "Attaching\u{2026}");
    assert_eq!(
        files_status(1, true, Some((1, 2))),
        "Attaching\u{2026} Publish waits for it"
    );
}
