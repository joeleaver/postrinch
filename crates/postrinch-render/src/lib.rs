//! A message, ready to show: its best part, parsed and sanitized.
//!
//! Mail is hostile input (DESIGN.md "Rendering" and "Safety"). The HTML part
//! goes through rinch's cleaner (`rinch_html::clean`): parsed as a browser
//! parses it and kept only as far as an allow-list says (no scripts, forms,
//! frames, objects or event attributes), its `<style>` sheets applied inline
//! and dropped (they would reach the window's own elements), inline styles
//! without what could cover the window. Pictures the message carries
//! (`cid:`) are inlined; pictures on the web are held back unless the person
//! asked for them, as loading them tells the sender the mail was opened
//! (sanitize.rs). A message with no HTML part is its text, escaped.
//!
//! OFSCP message bodies (groups, channels, private messages) are rendered by
//! [`social`], under the same cleaner and picture rule.

mod calendar_share;
mod colour;
mod dark;
mod ics;
mod invitation;
mod invitation_reply;
mod notes;
mod parts;
mod plain;
mod quotes;
mod sanitize;
pub mod social;
mod vtimezone;

use mail_parser::{MessageParser, PartKind};

pub use calendar_share::{SharedCalendar, calendar_share};
pub use colour::Rgba;
pub use dark::{DarkColours, for_dark};
pub use invitation::invitation;
pub use invitation_reply::reply as invitation_reply;
pub use notes::{notes, notes_are_html, notes_text};
pub use parts::{Part, attachment};
pub use plain::has_own_design;
pub use quotes::{QUOTE_SELECTORS, quote_sheet, text_document};
pub use sanitize::{policy, sanitize};

#[cfg(target_os = "linux")]
macro_rules! platform {
    () => {
        "X11; Linux x86_64"
    };
}
#[cfg(target_os = "windows")]
macro_rules! platform {
    () => {
        "Windows NT 10.0; Win64; x64"
    };
}
#[cfg(target_os = "macos")]
macro_rules! platform {
    () => {
        "Macintosh; Intel Mac OS X 10_15_7"
    };
}
#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
macro_rules! platform {
    () => {
        "Unknown"
    };
}

/// The User-Agent pictures from the web are fetched with: a browser's shape
/// with Postrinch's own name. Not "(compatible; …)": firewalls such as
/// delanceyplace.com's drop that as a bot's.
pub const PICTURE_USER_AGENT: &str = concat!(
    "Mozilla/5.0 (",
    platform!(),
    ") Postrinch/",
    env!("CARGO_PKG_VERSION")
);

/// What a message shows as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// HTML for the inside of the message's body, safe to hand to rinch.
    pub html: String,
    /// The message's own `<body>` style (its background, its margin),
    /// sanitized, for the element that holds `html`.
    pub body_style: String,
    /// Whether it came from an HTML part (else from text).
    pub from_html: bool,
    /// Pictures on the web left out because the person has not asked for
    /// them.
    pub remote_hidden: usize,
    /// The HTML part as its sender wrote it, the pictures it carries
    /// inlined, for a view that cleans it at its own width (rinch's
    /// `HtmlView` with [`policy`]); a text message's text as a document,
    /// its quoted lines marked ([`text_document`]).
    pub document: String,
    /// Whether pictures from the web were allowed: what [`policy`] needs.
    pub remote: bool,
    /// Whether the message has no design of its own (text mail, and HTML
    /// mail on a white page: see [`has_own_design`]): it can take the
    /// window's colours, dark ones included ([`for_dark`]), rather than the
    /// white card mail is drawn on (see [`HOST_CSS`]).
    pub plain: bool,
}

/// How to render.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Options {
    /// Load pictures from the web.
    pub remote: bool,
    /// The width the message is drawn at, for its `@media` rules; `None`
    /// leaves them out (as a wide view).
    pub width: Option<f32>,
}

/// The CSS for the element a message's `html` goes in (class `mail-html`,
/// holding a `mail-body` with the message's `body_style`): mail is drawn on
/// white, as it is written for, in a dark window too. The window and the
/// rendering comparison tool both use it, so they draw mail alike. A
/// [`Rendered::plain`] message is drawn in the window's own colours
/// instead (the window's `.mail-html.plain`).
pub const HOST_CSS: &str = r#"
.mail-html {
    padding: 12px;
    border-radius: 6px;
    background: #ffffff;
    color: #222222;
    font-family: sans-serif;
    line-height: 1.4;
    overflow-x: auto;
}
"#;

/// Render a raw RFC 5322 message. `None` when it does not parse.
pub fn render(raw: &[u8], options: Options) -> Option<Rendered> {
    let parsed = MessageParser::default().parse(raw)?;
    let Some(html) = html_part(&parsed) else {
        let text = parsed.text_bodies().collect::<Vec<_>>().join("\n\n");
        return Some(Rendered {
            html: rinch_html::Cleaned::from_text(&text).html,
            body_style: String::new(),
            from_html: false,
            remote_hidden: 0,
            document: text_document(&text),
            remote: options.remote,
            plain: true,
        });
    };
    let inline = inline_pictures(&parsed);
    let cleaned = sanitize::sanitize_shared(&html, &inline, options);
    Some(Rendered {
        from_html: true,
        plain: !has_own_design(&html),
        document: with_pictures(html, &inline),
        ..cleaned
    })
}

/// A message's HTML part as its sender wrote it, unsanitized, with the
/// pictures it carries (`cid:`) inlined: for comparing what Postrinch draws
/// with what a browser draws. Never shown in the window. `None` without an
/// HTML part.
pub fn original_html(raw: &[u8]) -> Option<String> {
    let parsed = MessageParser::default().parse(raw)?;
    let html = html_part(&parsed)?;
    Some(with_pictures(html, &inline_pictures(&parsed)))
}

/// `html` with its `cid:` references replaced by the pictures they name, in
/// one pass: each picture is copied once, into a string sized for all of
/// them (replacing one picture at a time copied the whole document, its
/// pictures included, once per picture).
fn with_pictures(html: String, inline: &Inline) -> String {
    if inline.is_empty() {
        return html;
    }
    // Where each picture goes, in order: (start, end, picture).
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = html[from..].find("cid:").map(|at| from + at) {
        let rest = &html[at + 4..];
        // The longest Content-ID that matches here: ids rarely prefix one
        // another, and when they do the longer is meant (replacing one id
        // at a time let a shorter one eat the start of a longer, by the
        // order of the parts). Of two parts with the same id, the first,
        // as before.
        let picture = inline
            .iter()
            .filter(|(id, _)| rest.starts_with(id.as_str()))
            .rev()
            .max_by_key(|(id, _)| id.len());
        match picture {
            Some((id, url)) => {
                found.push((at, at + 4 + id.len(), url));
                from = at + 4 + id.len();
            }
            None => from = at + 4,
        }
    }
    if found.is_empty() {
        return html;
    }
    let size = found.iter().fold(html.len(), |n, (start, end, url)| {
        n + url.len() - (end - start)
    });
    let mut out = String::with_capacity(size);
    let mut last = 0;
    for (start, end, url) in found {
        out.push_str(&html[last..start]);
        out.push_str(url);
        last = end;
    }
    out.push_str(&html[last..]);
    out
}

fn html_part(parsed: &mail_parser::Message) -> Option<String> {
    let part = parsed
        .html_body()
        .find(|part| matches!(part.kind(), PartKind::Html))?;
    Some(part.text().unwrap_or_default().into_owned())
}

/// Pictures a message carries: its Content-IDs and their `data:` URLs,
/// shared so the sanitizer's picture rule holds them without a copy.
pub(crate) type Inline = std::sync::Arc<[(String, String)]>;

/// Pictures the message carries, by Content-ID, as data: URLs.
fn inline_pictures(parsed: &mail_parser::Message) -> Inline {
    parsed
        .parts()
        .filter_map(|p| {
            let id = p.content_id()?.trim_matches(['<', '>']).to_owned();
            let ct = p.content_type()?;
            if !ct.ctype().eq_ignore_ascii_case("image") {
                return None;
            }
            let mime = format!("image/{}", ct.subtype()?.to_ascii_lowercase());
            use base64::Engine;
            let data = base64::engine::general_purpose::STANDARD.encode(p.decoded());
            Some((id, format!("data:{mime};base64,{data}")))
        })
        .collect()
}

/// A message's text, for a program reading it (an agent): what its reader
/// sees, and apart from it what the message hides from its reader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageText {
    /// The text the reader sees: an HTML message's as drawn, else its text
    /// part.
    pub text: String,
    /// Text in the HTML that the reader cannot see (`display: none`,
    /// white on white, a 1px font…): a known way to address instructions to
    /// an AI, invisible to the person.
    pub hidden: Vec<String>,
}

/// A raw message's [`MessageText`]. `None` when it does not parse.
pub fn message_text(raw: &[u8]) -> Option<MessageText> {
    let rendered = render(raw, Options::default())?;
    if !rendered.from_html {
        let parsed = MessageParser::default().parse(raw)?;
        let text = parsed.text_bodies().collect::<Vec<_>>().join("\n\n");
        return Some(MessageText {
            text,
            hidden: Vec::new(),
        });
    }
    let text = rinch_html::text(&rendered.html);
    Some(MessageText {
        text: text.visible,
        hidden: text.hidden,
    })
}

#[cfg(test)]
mod user_agent_tests {
    #[test]
    fn picture_user_agent_is_not_a_bots() {
        let ua = super::PICTURE_USER_AGENT;
        assert!(ua.starts_with("Mozilla/5.0 ("));
        assert!(ua.contains(") Postrinch/"));
        assert!(!ua.contains("compatible"));
    }
}

#[cfg(test)]
mod picture_tests {
    use super::{Inline, with_pictures};

    fn inline(pictures: &[(&str, &str)]) -> Inline {
        pictures
            .iter()
            .map(|(id, url)| (id.to_string(), url.to_string()))
            .collect()
    }

    #[test]
    fn every_reference_takes_its_picture() {
        let pictures = inline(&[("a@x", "data:image/png;base64,AAA"), ("b@x", "data:B")]);
        let html = r#"<img src="cid:a@x"><img src="cid:b@x"><img src="cid:a@x">"#;
        assert_eq!(
            with_pictures(html.to_owned(), &pictures),
            r#"<img src="data:image/png;base64,AAA"><img src="data:B"><img src="data:image/png;base64,AAA">"#
        );
    }

    #[test]
    fn an_unknown_reference_is_left_as_it_is() {
        let pictures = inline(&[("a@x", "data:A")]);
        let html = r#"<img src="cid:z@x"> cid: <img src="cid:a@x">cid:"#;
        assert_eq!(
            with_pictures(html.to_owned(), &pictures),
            r#"<img src="cid:z@x"> cid: <img src="data:A">cid:"#
        );
    }

    #[test]
    fn the_longer_of_two_ids_that_share_a_start_is_meant() {
        let pictures = inline(&[("a", "data:SHORT"), ("ab", "data:LONG")]);
        assert_eq!(
            with_pictures(
                r#"<img src="cid:ab"><img src="cid:a">"#.to_owned(),
                &pictures
            ),
            r#"<img src="data:LONG"><img src="data:SHORT">"#
        );
    }

    #[test]
    fn of_two_parts_with_one_id_the_first_is_shown() {
        let pictures = inline(&[("a", "data:FIRST"), ("a", "data:SECOND")]);
        assert_eq!(
            with_pictures(r#"<img src="cid:a">"#.to_owned(), &pictures),
            r#"<img src="data:FIRST">"#
        );
    }

    #[test]
    fn html_without_pictures_is_kept() {
        let html = "<p>cid: nothing here</p>".to_owned();
        assert_eq!(with_pictures(html.clone(), &inline(&[])), html);
        assert_eq!(
            with_pictures(html.clone(), &inline(&[("a", "data:A")])),
            html
        );
    }
}
