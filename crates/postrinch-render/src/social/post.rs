//! An article's or memo's body as its reader shows it (OFSCP §5.3, spec PR
//! lost-conn/ofscp#24, <https://github.com/lost-conn/ofscp/pull/24>):
//! cleaned as every body is ([`render`](super::render)), but cut into
//! [`Piece`]s where it shows one of its attachments, for the window to show
//! each in a box of its own by its `mime` (§5.3 *Inline attachments*: a
//! picture inline, a video as a player, anything else as a file).
//!
//! An attachment shown inside a list, a quote, a table or a link can't be
//! cut out without breaking what holds it: it stays a link to the
//! attachment there, with its caption. A reference to an id the message
//! has not is its caption only, and nothing is fetched. What the body does
//! not place is the caller's to show after it ([`Post::placed`]).

use super::{Body, Options, Piece, article_title, pieces};

/// How many words a minute a reader reads, for "N min read".
const WORDS_A_MINUTE: usize = 230;

/// A post's body, ready for its reader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Post {
    /// The body, in order: HTML and the attachments cut out of it.
    pub pieces: Vec<Piece>,
    /// Everyone marked as mentioned, as
    /// [`Rendered::mentions`](super::Rendered::mentions).
    pub mentions: Vec<String>,
    /// The attachments the body places (cut out, or linked), by id, in
    /// order. The rest are shown after the body (§5.3), an article's cover
    /// apart.
    pub placed: Vec<String>,
    /// The title the body gives itself (§5.3 *Article fields*), when one
    /// was asked for and its first block is a level-1 heading; the heading
    /// is then left out of [`Post::pieces`], as the reader shows the title
    /// above the body.
    pub title: Option<String>,
    /// How many words of text it has, its captions aside.
    pub words: usize,
}

/// Render a post's body for its reader. With `title_from_body` (an article
/// with no `title` of its own), a leading level-1 heading is its title.
pub fn render_post(body: &Body, options: Options, title_from_body: bool) -> Post {
    let (mut pieces, finishing) = pieces(body, options, true);
    let title = title_from_body
        .then(|| article_title(body.mime, body.text))
        .flatten();
    if title.is_some() {
        drop_leading_heading(&mut pieces);
    }
    Post {
        pieces,
        mentions: finishing.marker.marked,
        placed: finishing.placed,
        title,
        words: finishing.words,
    }
}

/// How long `words` take to read, in whole minutes: at least one.
pub fn minutes_to_read(words: usize) -> usize {
    words.div_ceil(WORDS_A_MINUTE).max(1)
}

/// Leave out the `<h1>` the body begins with. What [`finish`](super::finish)
/// writes is its own serialization, so the heading is written `<h1>`, and
/// cannot hold another: §5.3 allows `h1` no attribute, so the cleaner has
/// dropped any it had.
fn drop_leading_heading(pieces: &mut Vec<Piece>) {
    let Some(Piece::Html(first)) = pieces.first_mut() else {
        return;
    };
    let Some(rest) = first.trim_start().strip_prefix("<h1>") else {
        return;
    };
    let Some((_, after)) = rest.split_once("</h1>") else {
        return;
    };
    let after = after.trim_start().to_owned();
    if super::shows_nothing(&after) {
        pieces.remove(0);
    } else {
        *first = after;
    }
}

#[cfg(test)]
#[path = "post_tests.rs"]
mod tests;
