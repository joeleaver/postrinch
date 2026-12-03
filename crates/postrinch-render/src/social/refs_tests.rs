use super::*;

/// Every reference named `n` → `with`.
fn rename(markdown: &str, from: &str, to: &str) -> String {
    change_attachment_refs(markdown, |r| {
        if r.id == from {
            RefChange::Name(to.into())
        } else {
            RefChange::Keep
        }
    })
}

#[test]
fn a_draft_names_its_attachments_by_place_and_no_id_reads_as_one() {
    assert_eq!(draft_ref(2), "attachment:draft.2");
    assert_eq!(draft_index("draft.2"), Some(2));
    assert_eq!(draft_index("draft.12"), Some(12));
    for not in [
        "att_2",
        "draft.",
        "draft.x",
        "draft.-1",
        "draft.1.2",
        "draft_2",
    ] {
        assert_eq!(draft_index(not), None, "{not}");
    }
}

#[test]
fn a_picture_and_a_link_are_renamed_where_they_name_the_file() {
    let md = "Before ![The *rig*](attachment:draft.0) and [the file](attachment:draft.1 \"x\").\n";
    let out = change_attachment_refs(md, |r| {
        RefChange::Name(match draft_index(r.id) {
            Some(0) => "att_a".into(),
            Some(1) => "att_b".into(),
            _ => panic!("{r:?}"),
        })
    });
    assert_eq!(
        out,
        "Before ![The *rig*](attachment:att_a) and [the file](attachment:att_b \"x\").\n"
    );
}

#[test]
fn each_reference_is_told_whether_it_places_a_picture() {
    let md = "![a](attachment:p) [b](attachment:l) ![](attachment:q)";
    let mut seen = Vec::new();
    change_attachment_refs(md, |r| {
        seen.push((r.id.to_owned(), r.picture));
        RefChange::Keep
    });
    assert_eq!(
        seen,
        [
            ("p".to_owned(), true),
            ("l".to_owned(), false),
            ("q".to_owned(), true)
        ]
    );
}

#[test]
fn a_caption_that_looks_like_a_reference_is_left_alone() {
    let md = "![see \\](attachment:x)](attachment:x)";
    assert_eq!(
        rename(md, "x", "y"),
        "![see \\](attachment:x)](attachment:y)"
    );
}

#[test]
fn words_in_code_are_not_references() {
    let md = "`![a](attachment:draft.0)`\n\n```\n![a](attachment:draft.0)\n```\n\n![a](attachment:draft.0)\n";
    assert_eq!(
        rename(md, "draft.0", "att_1"),
        "`![a](attachment:draft.0)`\n\n```\n![a](attachment:draft.0)\n```\n\n![a](attachment:att_1)\n"
    );
}

#[test]
fn a_dropped_picture_goes_caption_and_all_and_a_link_stays() {
    let md = "One ![gone](attachment:p) two [kept](attachment:p) three\n";
    let out = change_attachment_refs(md, |_| RefChange::Drop);
    assert_eq!(out, "One  two [kept](attachment:p) three\n");
}

#[test]
fn other_links_and_pictures_are_not_given() {
    let md = "[w](https://e.example/) ![p](https://e.example/p.png) [r][x]\n\n[x]: attachment:a\n";
    let mut asked = 0;
    let out = change_attachment_refs(md, |_| {
        asked += 1;
        RefChange::Drop
    });
    assert_eq!(asked, 0);
    assert_eq!(out, md);
}

#[test]
fn a_picture_inside_a_link_is_renamed_inside_it() {
    let md = "[![a](attachment:p)](attachment:l)";
    let out = change_attachment_refs(md, |r| RefChange::Name(format!("{}2", r.id)));
    assert_eq!(out, "[![a](attachment:p2)](attachment:l2)");
}
