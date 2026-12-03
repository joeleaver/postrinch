use std::path::PathBuf;

use rinch_editor_core::Schema;
use rinch_editor_core::serialize::markdown::{doc_from_markdown, doc_to_markdown};

use super::*;

fn file(name: &str) -> DraftMedia {
    DraftMedia::File {
        path: PathBuf::from(format!("/tmp/{name}")),
        mime: Some(postrinch_model::mime_for(name).to_owned()),
    }
}

/// Numbers from `first` up.
fn from(first: u64) -> impl FnMut() -> u64 {
    let mut next = first;
    move || {
        next += 1;
        next - 1
    }
}

#[test]
fn a_tile_is_named_by_its_number_and_nothing_else_reads_as_one() {
    assert_eq!(tile_ref(7), "attachment:tile.7");
    assert_eq!(tile_index("tile.7"), Some(7));
    for not in ["tile.", "tile.x", "draft.7", "tile.7.1", "att_7"] {
        assert_eq!(tile_index(not), None, "{not}");
    }
}

#[test]
fn a_saved_body_places_its_pictures_by_where_they_are_kept() {
    let pictures = [(4, file("b.png")), (9, file("a.png"))];
    let files = [(2, file("take.mp4"))];
    let body = "One ![](attachment:tile.9)\n\nTwo ![b](attachment:tile.4) and ![again](attachment:tile.9)\n";
    let kept = stored(body, &pictures, &files);
    assert_eq!(
        kept.body,
        "One ![](attachment:draft.0)\n\nTwo ![b](attachment:draft.1) and ![again](attachment:draft.0)\n"
    );
    assert_eq!(
        kept.attachments,
        [file("a.png"), file("b.png"), file("take.mp4")]
    );
}

#[test]
fn a_link_to_a_picture_or_a_file_names_it_as_the_draft_keeps_it() {
    let pictures = [(4, file("shown.png")), (6, file("linked.png"))];
    let files = [(2, file("take.mp4"))];
    let body =
        "![](attachment:tile.4) [the picture](attachment:tile.6) [the take](attachment:tile.2)\n";
    let kept = stored(body, &pictures, &files);
    assert_eq!(
        kept.body,
        "![](attachment:draft.0) [the picture](attachment:draft.1) [the take](attachment:draft.2)\n"
    );
    assert_eq!(
        kept.attachments,
        [file("shown.png"), file("linked.png"), file("take.mp4")]
    );
    // Opened again, the picture only linked to is among the files, and the
    // link still names it.
    let open = editing(&kept.body, kept.attachments.clone(), true, from(20));
    assert_eq!(open.pictures, [(20, file("shown.png"))]);
    assert_eq!(
        open.files,
        [(21, file("linked.png")), (22, file("take.mp4"))]
    );
    assert!(open.body.contains("[the picture](attachment:tile.21)"));
}

#[test]
fn a_picture_taken_out_in_the_editor_is_not_kept() {
    let pictures = [(1, file("gone.png")), (2, file("kept.png"))];
    // The editor's own undo may bring tile 1 back; until then it is out.
    let kept = stored("![](attachment:tile.2)\n", &pictures, &[]);
    assert_eq!(kept.body, "![](attachment:draft.0)\n");
    assert_eq!(kept.attachments, [file("kept.png")]);
    // A reference to a tile that is no more goes with its picture.
    let kept = stored("a ![x](attachment:tile.5) b\n", &pictures, &[]);
    assert_eq!(kept.body, "a  b\n");
    assert!(kept.attachments.is_empty());
}

#[test]
fn a_draft_opens_with_its_placed_pictures_apart_from_its_files() {
    let attachments = vec![
        file("a.png"),
        file("b.png"),
        file("take.mp4"),
        file("c.png"),
    ];
    let body = "![](attachment:draft.1) [see](attachment:draft.2) ![](attachment:draft.0)\n";
    let open = editing(body, attachments, true, from(10));
    assert_eq!(
        open.body,
        "![](attachment:tile.11) [see](attachment:tile.12) ![](attachment:tile.10)\n"
    );
    assert_eq!(open.pictures, [(10, file("a.png")), (11, file("b.png"))]);
    // A picture the body does not place shows after the text.
    assert_eq!(open.files, [(12, file("take.mp4")), (13, file("c.png"))]);
}

#[test]
fn a_memo_places_no_pictures_and_keeps_its_references() {
    let open = editing(
        "![](attachment:draft.0)",
        vec![file("a.png")],
        false,
        from(1),
    );
    assert!(open.pictures.is_empty());
    assert_eq!(open.files, [(1, file("a.png"))]);
    assert_eq!(
        stored(&open.body, &[], &open.files).body,
        "![](attachment:draft.0)"
    );
}

#[test]
fn an_article_saved_and_opened_again_is_the_same() {
    let attachments = vec![file("a.png"), file("b.png"), file("take.mp4")];
    let body = "# Ladders\n\n![The rig](attachment:draft.1)\n\nText ![](attachment:draft.0)\n";
    let open = editing(body, attachments.clone(), true, from(1));
    let kept = stored(&open.body, &open.pictures, &open.files);
    // Pictures keep the order the body reads them in.
    assert_eq!(
        kept.attachments,
        [file("b.png"), file("a.png"), file("take.mp4")]
    );
    assert_eq!(
        kept.body,
        "# Ladders\n\n![The rig](attachment:draft.0)\n\nText ![](attachment:draft.1)\n"
    );
    let again = editing(&kept.body, kept.attachments.clone(), true, from(1));
    assert_eq!(stored(&again.body, &again.pictures, &again.files), kept);
}

#[test]
fn switching_to_a_memo_puts_the_placed_pictures_under_the_text() {
    let pictures = vec![(1, file("a.png")), (2, file("b.png")), (3, file("out.png"))];
    let files = vec![(4, file("take.mp4"))];
    let body = "Hi ![](attachment:tile.2) there ![](attachment:tile.1)\n";
    let (text, under, dropped) = as_memo(body, pictures, files);
    assert_eq!(text, "Hi  there \n");
    assert_eq!(
        under,
        [
            (2, file("b.png")),
            (1, file("a.png")),
            (4, file("take.mp4"))
        ]
    );
    assert_eq!(dropped, [(3, file("out.png"))]);
}

#[test]
fn the_editor_writes_a_tile_picture_back_as_it_read_it() {
    let schema = Schema::starter_kit();
    let md = "Before\n\n![The rig](attachment:tile.3)\n\n**After** a [link](https://e.example/)\n";
    let doc = doc_from_markdown(&schema, md).expect("reads");
    let written = doc_to_markdown(&doc);
    let mut seen = Vec::new();
    change_attachment_refs(&written, |r| {
        seen.push((r.id.to_owned(), r.picture));
        RefChange::Keep
    });
    assert_eq!(seen, [("tile.3".to_owned(), true)]);
    assert!(written.contains("**After**"), "{written}");
    assert!(written.contains("The rig"), "{written}");
}

#[test]
fn an_article_says_how_long_it_is_without_counting_its_pictures() {
    assert_eq!(reading(""), "0 words \u{b7} 1 min read");
    assert_eq!(
        reading("One ![a caption here](attachment:tile.1) two -- ##"),
        "2 words \u{b7} 1 min read"
    );
    let long = "word ".repeat(1240);
    assert_eq!(reading(&long), "1,240 words \u{b7} 6 min read");
}
