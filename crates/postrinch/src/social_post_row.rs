//! A post as a row shows it, in a stream or a list: its kind, its title,
//! a line of what it says, and its cover (the Social mockup's
//! "Articles, list and reader" rows). Pure (social_post_row_tests.rs).
//!
//! The title is an article's own, or its body's leading heading (§5.3
//! *Article fields*); the line is its `summary`, or else its first
//! paragraph (§5.3: a client MAY derive one), from the body as the stream
//! shows it. Both are the sender's text, so both are made safe to show as
//! a name is (`name_for_window`): no control character, and isolated for
//! bidirectional text, so neither turns the row's text around.

use postrinch_model::name_for_window;
use postrinch_render::social::article_title;
use serde_json::Value;

use crate::social_media::Media;
use crate::social_post::PostKind;
use crate::social_stream_shown::Shown;

/// The longest the line under a title runs, in characters.
const LINE: usize = 160;

/// What a post's row shows.
#[derive(Debug, Clone, PartialEq)]
pub struct PostRow {
    pub kind: PostKind,
    pub title: Option<String>,
    /// A line of what it says.
    pub line: Option<String>,
    /// An article's cover, among the files the row's message has.
    pub cover: Option<Media>,
}

impl PostRow {
    /// `shown`'s row, when it is an article or memo not deleted.
    pub fn of(shown: &Shown) -> Option<Self> {
        let m = shown.message();
        let kind = PostKind::of(&m.kind).filter(|_| !m.deleted)?;
        if kind == PostKind::Memo {
            return Some(Self {
                kind,
                title: None,
                line: first_paragraph(&shown.html).map(|l| name_for_window(&l)),
                cover: None,
            });
        }
        let object = &m.message;
        let text = |name: &str| {
            let said = object.get(name).and_then(Value::as_str)?.trim();
            (!said.is_empty()).then(|| said.to_owned())
        };
        let content = object.get("content");
        let field = |name: &str| content.and_then(|c| c.get(name)).and_then(Value::as_str);
        let title = text("title")
            .or_else(|| article_title(field("mime").unwrap_or("text/plain"), field("text")?));
        let line = text("summary")
            .map(|s| shortened(&s))
            .or_else(|| first_paragraph(&shown.html));
        let cover = text("cover").and_then(|id| {
            let posted = |m: &&Media| m.posted().is_some_and(|p| p.media.id == id);
            shown.media.iter().find(posted).cloned()
        });
        Some(Self {
            kind,
            title: title.map(|t| name_for_window(&t)),
            line: line.map(|l| name_for_window(&l)),
            cover,
        })
    }
}

/// The text of the first paragraph of `html` (as the social renderer
/// writes it), shortened; `None` without one.
pub fn first_paragraph(html: &str) -> Option<String> {
    let start = html.find("<p>")? + "<p>".len();
    let end = html[start..].find("</p>").map_or(html.len(), |e| start + e);
    let text = plain(&html[start..end]);
    (!text.is_empty()).then(|| shortened(&text))
}

/// `html`'s text: its tags gone, its escapes read, its spaces one.
pub(crate) fn plain(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, tag)) = rest.split_once('<') {
        text.push_str(before);
        rest = tag.split_once('>').map_or("", |(_, after)| after);
    }
    text.push_str(rest);
    let text = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text`, cut at a word to at most [`LINE`] characters, with "…".
fn shortened(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= LINE {
        return text;
    }
    let cut: String = text.chars().take(LINE).collect();
    let cut = cut
        .rsplit_once(' ')
        .map_or(cut.as_str(), |(words, _)| words);
    format!("{}\u{2026}", cut.trim_end_matches([',', '.', ';', ':']))
}

#[cfg(test)]
#[path = "social_post_row_tests.rs"]
mod tests;
