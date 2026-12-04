//! An OFSCP message's body, ready to show (docs/ofscp.md "Reading").
//!
//! A body is written by someone else, as mail is, and is cleaned as mail is.
//! Its format is OFSCP §5.3's "Content formats" (spec PR lost-conn/ofscp#24,
//! <https://github.com/lost-conn/ofscp/pull/24>, the baseline Joe chose on
//! 2026-11-26 for spec question 14):
//!
//! - `text/plain` is shown as it is, its bare `http`/`https` addresses made
//!   links.
//! - `text/markdown` is CommonMark ([`markdown`]), raw HTML in it shown as
//!   text.
//! - `text/html` goes through `rinch_html::clean` under §5.3's allow-list
//!   ([`html`]).
//! - Any other format is shown as `text/plain`.
//!
//! In every format a link is a link only for `http`, `https`, `mailto` and
//! the message's own attachments; nothing the body names by address is
//! loaded; the message's own attachments are placed where the body names
//! them (`attachment:<id>`) and shown when the picture rule lets them be
//! (as mail's pictures from the web are, [`crate::policy`]); and mentions
//! are marked ([`mentions`]).

mod finish;
mod html;
mod markdown;
mod mentions;
mod post;
mod refs;
mod snippet;
mod text;
mod title;

use std::collections::{HashMap, HashSet};

use finish::finish;
use text::Marker;

pub use post::{Post, minutes_to_read, render_post};
pub use refs::{ATTACHMENT, Ref, RefChange, change_attachment_refs, draft_index, draft_ref};
pub use snippet::markdown_snippet;
pub use title::article_title;

/// The class a marked mention carries: `<span class="ofscp-mention"
/// data-actor="bob@b.example">@bob@b.example</span>`.
pub const MENTION_CLASS: &str = "ofscp-mention";

/// The class of a link to one of the message's attachments placed in the
/// body but not shown there: `<a class="ofscp-attachment"
/// href="attachment:<id>">`.
pub const ATTACHMENT_CLASS: &str = "ofscp-attachment";

/// One of the message's attachments, as far as its body needs to know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attachment<'a> {
    /// Its `id`, which the body names it by.
    pub id: &'a str,
    /// Its `mime`: an `image/…` attachment can be shown in the body.
    pub mime: &'a str,
    /// Its file name, for a link to it with no text of its own.
    pub name: Option<&'a str>,
    /// Where its picture can be loaded from, once it can: a `data:` URL of
    /// the copy in the blob store, or its own address. `None` until then.
    pub picture: Option<&'a str>,
}

/// A message's body, and what it needs to be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Body<'a> {
    /// `content.mime`.
    pub mime: &'a str,
    /// `content.text`.
    pub text: &'a str,
    /// The message's `attachments`, in order.
    pub attachments: &'a [Attachment<'a>],
    /// The message's `mentions`, when it carries the list (§5.3): only
    /// references to those are marked.
    pub mentions: Option<&'a [String]>,
    /// The provider hosting the channel (its canonical authority): whom a
    /// bare `@handle` names.
    pub domain: &'a str,
}

/// How to show a body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Load attachments' pictures from their addresses (§5.3: a local
    /// author's attachments may be loaded, a remote author's only once the
    /// person asks, or a setting of theirs says so). A picture already in the
    /// blob store (a `data:` URL) is shown either way.
    pub pictures: bool,
    /// Show a Markdown body's line breaks as they were written (CommonMark
    /// leaves that to the renderer), as chat does; else a line that goes on
    /// is joined with a space, as an article's should be.
    pub line_breaks: bool,
}

/// A body, ready to show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rendered {
    /// HTML for the message's body, safe to hand to rinch.
    pub html: String,
    /// Everyone marked as mentioned (`handle@domain`, lowercased), in the
    /// order first marked.
    pub mentions: Vec<String>,
    /// The attachments the body places (shown in it, or linked from it), by
    /// id, in order. The rest are shown after the body (§5.3), the cover of
    /// an article apart.
    pub placed: Vec<String>,
    /// How many of the attachments the body places are pictures not shown:
    /// not loaded yet, or not to be loaded until the person asks
    /// ([`Options::pictures`]). Each counts once, however often placed.
    pub pictures_held: usize,
}

/// A body's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Plain,
    Markdown,
    Html,
}

impl Format {
    /// From a `mime`, its parameters aside; anything else is shown as
    /// `text/plain` (§5.3).
    fn of(mime: &str) -> Self {
        let essence = mime.split(';').next().unwrap_or_default().trim();
        if essence.eq_ignore_ascii_case("text/markdown") {
            Self::Markdown
        } else if essence.eq_ignore_ascii_case("text/html") {
            Self::Html
        } else {
            Self::Plain
        }
    }
}

/// What the finishing pass carries from one piece of a body to the next.
/// Lookups are by hash: a body names as many attachments, as often, as its
/// sender likes.
struct Finishing<'a> {
    marker: Marker<'a>,
    /// The message's attachments by id; the first of any that share one.
    attachments: HashMap<&'a str, Attachment<'a>>,
    options: Options,
    /// Cut the attachments the body shows in running text out of it, as
    /// pieces of their own ([`render_post`]).
    split: bool,
    placed: Vec<String>,
    placed_ids: HashSet<String>,
    held: HashSet<String>,
    /// How many words of text it has.
    words: usize,
}

impl<'a> Finishing<'a> {
    fn new(body: &Body<'a>, options: Options, split: bool) -> Self {
        let mut attachments = HashMap::new();
        for attachment in body.attachments {
            attachments.entry(attachment.id).or_insert(*attachment);
        }
        Self {
            marker: Marker::new(body.mentions, body.domain),
            attachments,
            options,
            split,
            placed: Vec::new(),
            placed_ids: HashSet::new(),
            held: HashSet::new(),
            words: 0,
        }
    }

    fn attachment(&self, id: &str) -> Option<Attachment<'a>> {
        self.attachments.get(id).copied()
    }

    fn place(&mut self, id: &str) {
        if self.placed_ids.insert(id.to_owned()) {
            self.placed.push(id.to_owned());
        }
    }

    /// The source to show an attachment's picture from, under mail's
    /// picture rule; `None` for one that is not a picture, and for a
    /// picture held back (counted once).
    fn picture(&mut self, attachment: &Attachment) -> Option<String> {
        if !attachment
            .mime
            .get(..6)
            .is_some_and(|m| m.eq_ignore_ascii_case("image/"))
        {
            return None;
        }
        let rule = crate::policy(self.options.pictures).picture;
        let shown = attachment.picture.and_then(|source| rule(source));
        if shown.is_none() {
            self.held.insert(attachment.id.to_owned());
        }
        shown
    }
}

/// A piece of a body as rendered for a post's reader ([`render_post`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// HTML, safe to hand to rinch, as [`Rendered::html`] is.
    Html(String),
    /// One of the message's attachments, shown here in a box of its own,
    /// by its `id`, with the caption the body gave it.
    Attachment { id: String, caption: String },
}

/// Render a message's body.
pub fn render(body: &Body, options: Options) -> Rendered {
    let (pieces, finishing) = pieces(body, options, false);
    // Not split, so all of it is one piece.
    let html = pieces
        .into_iter()
        .map(|piece| match piece {
            Piece::Html(html) => html,
            Piece::Attachment { .. } => String::new(),
        })
        .collect();
    Rendered {
        html,
        mentions: finishing.marker.marked,
        placed: finishing.placed,
        pictures_held: finishing.held.len(),
    }
}

/// `body` rendered as pieces, cut where it shows its attachments when
/// `split`, and what the finishing pass found on the way.
fn pieces<'a>(body: &Body<'a>, options: Options, split: bool) -> (Vec<Piece>, Finishing<'a>) {
    let mut finishing = Finishing::new(body, options, split);
    let pieces = match Format::of(body.mime) {
        Format::Plain => {
            let html = plain(body.text, &mut finishing);
            if shows_nothing(&html) {
                Vec::new()
            } else {
                vec![Piece::Html(html)]
            }
        }
        Format::Markdown => html::render(
            &markdown::to_html(body.text, options.line_breaks),
            html::Source::Markdown,
            &mut finishing,
        ),
        Format::Html => html::render(body.text, html::Source::Html, &mut finishing),
    };
    (pieces, finishing)
}

/// Whether nothing of `html`, as rendered here, is to be seen: no text, and
/// nothing that shows without any.
fn shows_nothing(html: &str) -> bool {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, tag)) = rest.split_once('<') {
        text.push_str(before);
        let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next();
        if matches!(name, Some("img" | "hr")) {
            return false;
        }
        rest = tag.split_once('>').map_or("", |(_, after)| after);
    }
    text.push_str(rest);
    text.replace("&nbsp;", "")
        .chars()
        .all(|c| c.is_whitespace() || invisible(c))
}

/// Whether `c` takes no room and draws nothing of itself: the joiners,
/// marks of direction, and fillers that are not counted as space.
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{034f}'
            | '\u{061c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
    )
}

/// How many words `text` has: runs between spaces with a letter or digit
/// in them.
fn count_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count()
}

/// A `text/plain` body: as it is (its line breaks and runs of spaces kept,
/// as rinch shows text mail), linked and marked. It places no attachments
/// (§5.3: plain text has no inline references).
fn plain(text: &str, finishing: &mut Finishing) -> String {
    let text = text.replace("\r\n", "\n");
    let mut out = String::with_capacity(text.len() + 80);
    out.push_str("<div style=\"white-space: pre-wrap; overflow-wrap: anywhere\">");
    finishing.words += count_words(&text);
    finishing.marker.write(&mut out, &text, true);
    out.push_str("</div>");
    out
}

#[cfg(test)]
mod tests {
    use super::{Format, shows_nothing};

    #[test]
    fn what_shows_nothing() {
        let blank = [
            "",
            "<div style=\"a: b\"></div>",
            "<p>&nbsp;\u{a0}\n</p>",
            "<p>\u{200b}\u{200d}\u{feff}</p>",
            "\u{2060}\u{200e} \u{3164}",
        ];
        for html in blank {
            assert!(shows_nothing(html), "{html:?}");
        }
        for html in ["<p>a</p>", "a", "<p><img src=\"a\"></p>", "<hr>"] {
            assert!(!shows_nothing(html), "{html:?}");
        }
    }

    #[test]
    fn formats_by_mime() {
        assert_eq!(
            Format::of("text/markdown; variant=CommonMark"),
            Format::Markdown
        );
        assert_eq!(Format::of(" TEXT/HTML "), Format::Html);
        assert_eq!(Format::of("text/plain"), Format::Plain);
        assert_eq!(Format::of("application/x-unknown"), Format::Plain);
        assert_eq!(Format::of(""), Format::Plain);
    }
}
