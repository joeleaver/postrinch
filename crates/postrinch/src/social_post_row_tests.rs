use postrinch_commands::SocialItem;
use serde_json::json;

use super::*;
use crate::social_test_world::{GENERAL, message};

fn shown(kind: &str, fields: serde_json::Value, html: &str) -> Shown {
    let mut m = message(GENERAL, "a1", "bob@a.example", 1_700_000_000_000);
    m.kind = kind.into();
    for (name, value) in fields.as_object().unwrap() {
        m.message[name] = value.clone();
    }
    let item = SocialItem {
        message: m,
        posted: true,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    };
    let media = crate::social_media::media_of(&item);
    Shown {
        item,
        html: html.into(),
        place: None,
        media,
        answering: None,
    }
}

#[test]
fn an_articles_row_has_its_title_its_summary_or_first_paragraph_and_its_cover() {
    let cover = json!({ "id": "cov", "mime": "image/jpeg", "url": "https://cdn.example/cov",
                        "size": 1024, "filename": "cover.jpg" });
    let row = PostRow::of(&shown(
        "article",
        json!({ "title": " Ladder filters ", "summary": "Part three.", "cover": "cov",
                "attachments": [cover] }),
        "<p>The body.</p>",
    ))
    .unwrap();
    assert_eq!(row.kind, PostKind::Article);
    assert_eq!(row.title, Some(name_for_window("Ladder filters")));
    assert_eq!(row.line, Some(name_for_window("Part three.")));
    assert_eq!(row.cover.map(|c| c.name), Some("cover.jpg".into()));

    // Untitled, its leading heading; no summary, its first paragraph.
    let content = json!({ "mime": "text/markdown", "text": "# From the body\n\nThe body." });
    let row = PostRow::of(&shown(
        "article",
        json!({ "content": content }),
        "<p>The body.</p>",
    ));
    let row = row.unwrap();
    assert_eq!(row.title, Some(name_for_window("From the body")));
    assert_eq!(row.line, Some(name_for_window("The body.")));
    assert_eq!(row.cover, None);
}

#[test]
fn a_memos_row_is_its_first_paragraph_and_a_message_has_none() {
    let row = PostRow::of(&shown(
        "memo",
        json!({ "title": "Ignored" }),
        "<p>Short.</p>",
    ))
    .unwrap();
    assert_eq!(
        (row.kind, row.title, row.line),
        (PostKind::Memo, None, Some(name_for_window("Short.")))
    );
    assert!(PostRow::of(&shown("message", json!({}), "<p>hi</p>")).is_none());
    let mut deleted = shown("memo", json!({}), "");
    deleted.item.message.deleted = true;
    assert!(PostRow::of(&deleted).is_none());
}

#[test]
fn the_line_is_made_safe_to_show_as_the_title_is() {
    // A right-to-left override and a control character, in a summary and
    // in a first paragraph, an article's and a memo's.
    let said = "evil \u{202e}txt.exe\u{7} end";
    let safe = Some(name_for_window(said));
    assert!(!safe.as_ref().unwrap().contains('\u{7}'));
    let summary = shown("article", json!({ "title": "T", "summary": said }), "");
    assert_eq!(PostRow::of(&summary).unwrap().line, safe);
    let html = format!("<p>{said}</p>");
    assert_eq!(
        PostRow::of(&shown("article", json!({}), &html))
            .unwrap()
            .line,
        safe
    );
    assert_eq!(
        PostRow::of(&shown("memo", json!({}), &html)).unwrap().line,
        safe
    );
}

#[test]
fn the_first_paragraph_is_its_text_plainly() {
    let html = "<h2>Head</h2><p>One <em>two</em> &amp;\n  three &lt;b&gt;</p><p>Next</p>";
    assert_eq!(
        first_paragraph(html).as_deref(),
        Some("One two & three <b>")
    );
    assert_eq!(first_paragraph("<h1>Only</h1>"), None);
    assert_eq!(first_paragraph("<p> <img alt=\"x\"> </p>"), None);
    // Cut short, it still says what it has.
    assert_eq!(
        first_paragraph("<p>Unclosed text").as_deref(),
        Some("Unclosed text")
    );
}

#[test]
fn a_long_line_is_cut_at_a_word() {
    let words = "word ".repeat(60);
    let line = shortened(&words);
    assert!(line.chars().count() <= LINE + 1, "{line}");
    assert!(line.ends_with("word\u{2026}"), "{line}");
    let stops = format!("{}end, more", "a ".repeat(77));
    assert!(shortened(&stops).ends_with("end\u{2026}"));
    assert_eq!(shortened("  short   enough "), "short enough");
}
