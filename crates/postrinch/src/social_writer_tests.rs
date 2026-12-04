use serde_json::json;

use super::*;
use crate::social_compose::TrayKind;
use crate::social_test_world::{ADA, GENERAL, World, file, world};
use crate::social_writer_body::tile_ref;

/// A picture as the editor has it: one already up, which needs no reading.
fn picture(id: &str) -> TrayItem {
    TrayItem {
        n: tile_number(),
        media: DraftMedia::Uploaded {
            attachment: json!({ "id": id, "mime": "image/png" }),
        },
        name: format!("{id}.png"),
        size: None,
        kind: TrayKind::Picture,
        thumb: None,
        hold: None,
    }
}

/// A file after the text, numbered as the editor numbers its files.
fn after(id: &str) -> TrayItem {
    TrayItem {
        n: tile_number(),
        ..file(id)
    }
}

/// A writer with a new article for #general open.
fn writing(w: &World) -> Writer {
    let writer = Writer::new(Signal::new(Vec::new()), NoticeBoard::new());
    writer.places.set(w.commands.social_places().unwrap());
    let draft = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), None, ContentKind::Article)
        .unwrap();
    writer.open_draft(draft, false, "both");
    writer
}

/// An article with all it can have: a title, tags, a cover, a picture in
/// its text and a file after it.
fn filled(writer: Writer) -> (TrayItem, TrayItem) {
    let (placed, other) = (picture("p"), after("f"));
    writer.typed_title("On gardens".into());
    writer.add_tag("#plants");
    writer.add_tag("Plants");
    writer.add_tag("soil");
    writer.cover.set(Some(picture("c")));
    writer.pictures.set(vec![placed.clone()]);
    writer.files.set(vec![other.clone()]);
    writer.typed_body(format!("Look:\n\n![]({})\n", tile_ref(placed.n)));
    (placed, other)
}

#[test]
fn an_article_is_kept_with_all_it_has_and_opens_again_as_it_was() {
    let w = world();
    let writer = writing(&w);
    filled(writer);
    writer.save();
    let kept = &w.drafts()[0];
    assert_eq!(kept.title.as_deref(), Some("On gardens"));
    assert_eq!(kept.tags, ["plants", "soil"]);
    assert_eq!(kept.body, "Look:\n\n![](attachment:draft.0)\n");
    let id = |m: &DraftMedia| match m {
        DraftMedia::Uploaded { attachment } => attachment["id"].as_str().unwrap().to_owned(),
        _ => panic!("a file up already"),
    };
    assert_eq!(
        kept.attachments.iter().map(id).collect::<Vec<_>>(),
        ["p", "f"]
    );
    assert_eq!(kept.cover.as_ref().map(id).as_deref(), Some("c"));
    assert_eq!(writer.saved.get(), Some(kept.updated));
    assert!(!writer.dirty.get());

    // Opened again, as after a restart.
    let again = Writer::new(Signal::new(Vec::new()), NoticeBoard::new());
    again.open_draft(kept.clone(), true, "both");
    assert!(again.open.get());
    assert_eq!(again.kind.get(), ContentKind::Article);
    assert_eq!(again.title.get(), "On gardens");
    assert_eq!(again.tags.get(), ["plants", "soil"]);
    assert_eq!(
        again.cover.get().map(|c| id(&c.media)).as_deref(),
        Some("c")
    );
    let pictures = again.pictures.get();
    assert_eq!(pictures.len(), 1);
    assert_eq!(
        again.body.get(),
        format!("Look:\n\n![]({})\n", tile_ref(pictures[0].n))
    );
    assert_eq!(
        again
            .files
            .get()
            .iter()
            .map(|f| id(&f.media))
            .collect::<Vec<_>>(),
        ["f"]
    );
    assert_eq!(again.saved.get(), Some(kept.updated));
    assert_eq!(again.kept.get(), media_of(kept));
    // Saved as it is, it is the same draft.
    again.save();
    let resaved = &w.drafts()[0];
    assert_eq!(
        (&resaved.body, &resaved.attachments),
        (&kept.body, &kept.attachments)
    );
}

#[test]
fn a_memo_has_the_pictures_under_its_text_and_an_article_gets_them_back_after_it() {
    let w = world();
    let writer = writing(&w);
    let (placed, other) = filled(writer);
    writer.set_kind(ContentKind::Memo);
    assert_eq!(writer.kind.get(), ContentKind::Memo);
    assert_eq!(writer.body.get().trim(), "Look:");
    assert!(writer.pictures.get().is_empty());
    let under: Vec<u64> = writer.files.get().iter().map(|f| f.n).collect();
    assert_eq!(under, [placed.n, other.n]);
    // Both channels take memos, so it still goes to #general.
    assert_eq!(writer.to.get().map(|p| p.id).as_deref(), Some(GENERAL));
    assert!(!writer.picking.get());
    let memo = writer.draft_now().unwrap();
    assert_eq!((memo.title, memo.cover), (None, None));
    assert!(memo.tags.is_empty());
    assert_eq!(memo.attachments.len(), 2);
    writer.save();
    assert_eq!(w.drafts()[0].kind, ContentKind::Memo);

    // Back to an article: its title, tags and cover were kept, and the
    // files are after the text.
    writer.set_kind(ContentKind::Article);
    let article = writer.draft_now().unwrap();
    assert_eq!(article.title.as_deref(), Some("On gardens"));
    assert_eq!(article.tags, ["plants", "soil"]);
    assert!(article.cover.is_some());
    assert!(writer.pictures.get().is_empty());
    assert_eq!(writer.files.get().len(), 2);
    assert!(!article.body.contains("attachment:"));
}

#[test]
fn a_draft_emptied_goes_and_closing_keeps_what_was_typed() {
    let w = world();
    let writer = writing(&w);
    writer.typed_body("draft".into());
    writer.save();
    assert_eq!(w.drafts().len(), 1);
    writer.typed_body("  ".into());
    writer.save();
    assert!(w.drafts().is_empty());
    assert_eq!(writer.saved.get(), None);
    // Typed and not yet saved: closing keeps it.
    writer.typed_body("kept on closing".into());
    writer.close();
    assert!(!writer.open.get());
    assert_eq!(w.drafts()[0].body, "kept on closing");
}

#[test]
fn discard_deletes_the_draft_and_closes() {
    let w = world();
    let writer = writing(&w);
    writer.typed_body("gone soon".into());
    writer.save();
    writer.discarding.set(true);
    writer.discard();
    assert!(w.drafts().is_empty());
    assert!(!writer.open.get());
    assert!(!writer.discarding.get());
}

#[test]
fn a_tag_is_added_once_and_taken_out() {
    let w = world();
    let writer = writing(&w);
    writer.add_tag(" # ");
    writer.add_tag("Rust");
    writer.add_tag("rust");
    assert_eq!(writer.tags.get(), ["Rust"]);
    writer.remove_tag("Rust");
    assert!(writer.tags.get().is_empty());
}

#[test]
fn a_pasted_picture_taken_out_of_a_reopened_article_stays_to_be_put_back() {
    let w = world();
    let kept = w
        .commands
        .keep_social_bytes("p.png", Some("image/png"), b"pasted pixels")
        .unwrap();
    let media = kept.media.clone();
    let mut draft = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), None, ContentKind::Article)
        .unwrap();
    draft.body = "Look:\n\n![](attachment:draft.0)\n".into();
    draft.attachments = vec![media.clone()];
    let draft = w.commands.save_social_draft(&draft).unwrap();
    // As after a restart: only the draft refers to the bytes.
    drop(kept);

    let writer = Writer::new(Signal::new(Vec::new()), NoticeBoard::new());
    writer.open_draft(draft, true, "both");
    assert!(writer.pictures.get()[0].hold.is_some());
    // Taken out in the editor: the draft no longer has it.
    writer.typed_body("Look:\n".into());
    writer.save();
    assert!(w.drafts()[0].attachments.is_empty());
    let collect = || w.store.collect_garbage(std::time::Duration::ZERO).unwrap();
    collect();
    assert!(
        w.commands.social_kept_bytes(&media).unwrap().is_some(),
        "undo can put it back"
    );
    // Closed, nothing has it.
    writer.close();
    collect();
    assert!(w.commands.social_kept_bytes(&media).unwrap().is_none());
}
