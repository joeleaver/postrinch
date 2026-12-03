use super::*;
use crate::social::Attachment;

fn attachment<'a>(id: &'a str, mime: &'a str) -> Attachment<'a> {
    Attachment {
        id,
        mime,
        name: Some("file"),
        picture: None,
    }
}

const ATTACHMENTS: [Attachment<'static>; 3] = [
    Attachment {
        id: "pic",
        mime: "image/png",
        name: Some("stage.png"),
        picture: None,
    },
    Attachment {
        id: "vid",
        mime: "video/mp4",
        name: Some("sweep.mp4"),
        picture: None,
    },
    Attachment {
        id: "doc",
        mime: "application/pdf",
        name: Some("notes.pdf"),
        picture: None,
    },
];

fn post(mime: &str, text: &str, title_from_body: bool) -> Post {
    let body = Body {
        mime,
        text,
        attachments: &ATTACHMENTS,
        mentions: None,
        domain: "a.example",
    };
    render_post(&body, Options::default(), title_from_body)
}

fn cut(id: &str, caption: &str) -> Piece {
    Piece::Attachment {
        id: id.into(),
        caption: caption.into(),
    }
}

fn html(s: &str) -> Piece {
    Piece::Html(s.into())
}

#[test]
fn each_attachment_shown_is_cut_out_where_the_body_shows_it() {
    let markdown = "Before.\n\n![The stage](attachment:pic)\n\nAnd *the ![](attachment:vid) sweep*.\n\n\
        ![notes](attachment:doc)";
    let out = post("text/markdown", markdown, false);
    assert_eq!(
        out.pieces,
        [
            html("<p>Before.</p>"),
            cut("pic", "The stage"),
            html("<p>And <em>the </em></p>"),
            cut("vid", ""),
            html("<p><em> sweep</em>.</p>"),
            cut("doc", "notes"),
        ]
    );
    assert_eq!(out.placed, ["pic", "vid", "doc"]);
    let html_body =
        r#"<p>Look: <img data-attachment="pic" alt="here"></p><img data-attachment="vid">"#;
    let out = post("text/html", html_body, false);
    assert_eq!(
        out.pieces,
        [html("<p>Look: </p>"), cut("pic", "here"), cut("vid", "")]
    );
}

#[test]
fn an_unknown_id_is_its_caption_and_held_in_lists_and_links_it_is_a_link() {
    let out = post(
        "text/markdown",
        "![lost](attachment:nope) [also](attachment:nope)\n\n- ![in a list](attachment:pic)\n\n\
         [![linked](attachment:vid)](https://a.example/)",
        false,
    );
    let [Piece::Html(all)] = &out.pieces[..] else {
        panic!("{:?}", out.pieces);
    };
    assert!(all.starts_with("<p>lost also</p>"), "{all}");
    assert!(!all.contains("nope"), "{all}");
    assert!(
        all.contains(r#"<li><a class="ofscp-attachment" href="attachment:pic">in a list</a></li>"#),
        "{all}"
    );
    assert!(
        all.contains(r#"<a href="https://a.example/">linked</a>"#),
        "{all}"
    );
    // A link can't hold the video's: it shows after the body.
    assert_eq!(out.placed, ["pic"]);
}

#[test]
fn what_the_body_does_not_place_is_left_for_after_it() {
    let out = post("text/markdown", "Just [the notes](attachment:doc).", false);
    assert_eq!(out.placed, ["doc"]);
    assert_eq!(out.pieces.len(), 1);
    let plain = post("text/plain", "![x](attachment:pic)", false);
    assert!(plain.placed.is_empty(), "plain text places nothing");
}

#[test]
fn a_leading_level_one_heading_is_the_title_and_leaves_the_body() {
    let out = post("text/markdown", "# Ladder *filters*\n\nPart three.", true);
    assert_eq!(out.title.as_deref(), Some("Ladder filters"));
    assert_eq!(out.pieces, [html("<p>Part three.</p>")]);
    let html_out = post("text/html", "<h1>Title</h1><p>Body</p>", true);
    assert_eq!(html_out.title.as_deref(), Some("Title"));
    assert_eq!(html_out.pieces, [html("<p>Body</p>")]);
    // Not asked for (the article has a title), or not first: it stays.
    let kept = post("text/markdown", "# Heading\n\nBody", false);
    assert_eq!(kept.title, None);
    assert!(matches!(&kept.pieces[0], Piece::Html(h) if h.starts_with("<h1>")));
    let later = post("text/markdown", "Intro\n\n# Heading", true);
    assert_eq!(later.title, None);
    // A heading alone leaves nothing.
    assert!(post("text/markdown", "# Only", true).pieces.is_empty());
}

#[test]
fn words_are_counted_without_captions_and_read_at_230_a_minute() {
    let out = post(
        "text/markdown",
        "One two, three — four.\n\n![a long caption here](attachment:pic)\n\n`five`",
        false,
    );
    assert_eq!(out.words, 5);
    assert_eq!(post("text/plain", "a b c", false).words, 3);
    assert_eq!(minutes_to_read(0), 1);
    assert_eq!(minutes_to_read(230), 1);
    assert_eq!(minutes_to_read(231), 2);
    assert_eq!(minutes_to_read(1240), 6);
}

#[test]
fn a_cut_attachment_keeps_its_attachment_known() {
    // Shown in its box, it is never a picture held back as a link.
    let single = [attachment("only", "image/png")];
    let body = Body {
        mime: "text/markdown",
        text: "![](attachment:only)",
        attachments: &single,
        mentions: None,
        domain: "a.example",
    };
    let out = render_post(&body, Options::default(), false);
    assert_eq!(out.pieces, [cut("only", "")]);
}

#[test]
fn a_div_around_the_body_or_attributes_on_its_heading_change_nothing() {
    // §5.3 has no `div`: the cleaner unwraps it, so what it held is cut
    // out as from the body itself.
    let wrapped = r#"<div class="x"><p>Look: <img data-attachment="pic" alt="here"></p></div>"#;
    assert_eq!(
        post("text/html", wrapped, false).pieces,
        [html("<p>Look: </p>"), cut("pic", "here")]
    );
    let bare = r#"<div dir="rtl">Look: <img data-attachment="pic"> more</div>"#;
    assert_eq!(
        post("text/html", bare, false).pieces,
        [html("Look:"), cut("pic", ""), html("more")]
    );
    // Nor any attribute on `h1`: the leading heading is still left out.
    let out = post(
        "text/html",
        r#"<h1 id="t" class="big">Title</h1><p>Body</p>"#,
        true,
    );
    assert_eq!(out.title.as_deref(), Some("Title"));
    assert_eq!(out.pieces, [html("<p>Body</p>")]);
}
