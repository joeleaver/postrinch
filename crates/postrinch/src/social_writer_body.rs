//! The editor's body and files, and the form a draft keeps them in
//! (docs/ofscp.md "Writing", OFSCP §5.3 *Inline attachments*).
//!
//! A draft's body places its n-th attachment as `attachment:draft.<n>`
//! (postrinch-render's refs.rs), which the outbox names by its id once it
//! is up. While it is written, each file has a number of its own instead,
//! its tile's, and the body places it as `attachment:tile.<number>`: a
//! picture keeps its reference while others are added or taken out before
//! it, and the editor can be told how to draw it (ui/social_writer_article.rs).
//! The two are turned into each other when a draft is opened and saved.

use std::collections::HashMap;

use postrinch_render::social::{
    ATTACHMENT, Ref, RefChange, change_attachment_refs, draft_index, draft_ref,
};
use postrinch_store::DraftMedia;

use crate::social_compose::TrayKind;

/// What a tile's reference names after [`ATTACHMENT`], before its number.
const TILE: &str = "tile.";

/// A file being written with, by its tile's number.
pub type Numbered = (u64, DraftMedia);

/// The reference the editor's body places tile `n`'s file with.
pub fn tile_ref(n: u64) -> String {
    format!("{ATTACHMENT}{TILE}{n}")
}

/// The tile a reference in the editor names, from what follows
/// [`ATTACHMENT`]: `tile.4` is 4. `None` for anything else.
pub fn tile_index(id: &str) -> Option<u64> {
    let n = id.strip_prefix(TILE)?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// What a draft keeps of the body and its files.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    /// The body, its files placed by where they are in `attachments`.
    pub body: String,
    /// The pictures the body places, in the order it first places them,
    /// then the files after the text. The cover is apart.
    pub attachments: Vec<DraftMedia>,
}

/// The editor's `body`, placing some of `pictures`, and the `files` after
/// it, as a draft keeps them. A picture the body no longer places (taken
/// out in the editor) is not kept; a reference to it in the body goes.
pub fn stored(body: &str, pictures: &[Numbered], files: &[Numbered]) -> Stored {
    let mut attachments = Vec::new();
    let mut index: HashMap<u64, usize> = HashMap::new();
    let mut place = |n: u64, media: &DraftMedia| {
        *index.entry(n).or_insert_with(|| {
            attachments.push(media.clone());
            attachments.len() - 1
        })
    };
    // The pictures first, in the order they are read.
    change_attachment_refs(body, |r: Ref<'_>| {
        if let Some(n) = tile_index(r.id).filter(|_| r.picture)
            && let Some((_, media)) = pictures.iter().find(|(p, _)| *p == n)
        {
            place(n, media);
        }
        RefChange::Keep
    });
    for (n, media) in files {
        place(*n, media);
    }
    let body = change_attachment_refs(body, |r| match tile_index(r.id) {
        Some(n) => match index.get(&n) {
            Some(&at) => RefChange::Name(draft_id(at)),
            None if r.picture => RefChange::Drop,
            // A link to a file taken out names nothing now; it stays as
            // it was written, as the person's own text.
            None => RefChange::Keep,
        },
        None => RefChange::Keep,
    });
    Stored { body, attachments }
}

/// The body and files of an opened draft, as the editor holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct Editing {
    /// The body, its files placed by their tiles' numbers.
    pub body: String,
    /// The pictures the body places (an article's).
    pub pictures: Vec<Numbered>,
    /// The files after the text, or a memo's under it.
    pub files: Vec<Numbered>,
}

/// A draft's `body` and `attachments` as the editor holds them, each file
/// given a number by `number`. With `placing`, an article's, a picture the
/// body places is among the pictures; the rest are the files.
pub fn editing(
    body: &str,
    attachments: Vec<DraftMedia>,
    placing: bool,
    mut number: impl FnMut() -> u64,
) -> Editing {
    let numbers: Vec<u64> = attachments.iter().map(|_| number()).collect();
    let mut placed = vec![false; attachments.len()];
    let body = change_attachment_refs(body, |r| match draft_index(r.id) {
        Some(at) if at < numbers.len() => {
            if r.picture && placing && is_picture(&attachments[at]) {
                placed[at] = true;
            }
            RefChange::Name(tile_id(numbers[at]))
        }
        _ => RefChange::Keep,
    });
    let mut pictures = Vec::new();
    let mut files = Vec::new();
    for ((media, n), placed) in attachments.into_iter().zip(numbers).zip(placed) {
        if placed {
            pictures.push((n, media));
        } else {
            files.push((n, media));
        }
    }
    Editing {
        body,
        pictures,
        files,
    }
}

/// An article's body and files as a memo takes them: the pictures the body
/// placed go under the text, before the other files, in the order it
/// placed them, and their references go. Returns the memo's text and
/// files, and the pictures no longer placed anywhere, which are not kept.
pub fn as_memo(
    body: &str,
    pictures: Vec<Numbered>,
    files: Vec<Numbered>,
) -> (String, Vec<Numbered>, Vec<Numbered>) {
    let mut order: Vec<u64> = Vec::new();
    let text = change_attachment_refs(body, |r| match tile_index(r.id) {
        Some(n) if r.picture && pictures.iter().any(|(p, _)| *p == n) => {
            if !order.contains(&n) {
                order.push(n);
            }
            RefChange::Drop
        }
        _ => RefChange::Keep,
    });
    let (mut moved, dropped): (Vec<_>, Vec<_>) =
        pictures.into_iter().partition(|(n, _)| order.contains(n));
    moved.sort_by_key(|(n, _)| order.iter().position(|o| o == n));
    moved.extend(files);
    (text, moved, dropped)
}

/// How long an article's `body` is, for the editor's foot: "1,240 words ·
/// 6 min read", reading 230 words a minute. Its pictures are not words.
pub fn reading(body: &str) -> String {
    let text = change_attachment_refs(body, |_| RefChange::Drop);
    let words = text
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count();
    let minutes = words.div_ceil(230).max(1);
    let words = match words {
        1 => "1 word".to_owned(),
        n => format!("{} words", crate::sync::thousands(n)),
    };
    format!("{words} \u{b7} {minutes} min read")
}

/// Whether `media` is a picture, which a body can place.
pub fn is_picture(media: &DraftMedia) -> bool {
    TrayKind::of_mime(&media.mime()) == TrayKind::Picture
}

/// What follows [`ATTACHMENT`] in a draft's reference to attachment `at`.
fn draft_id(at: usize) -> String {
    draft_ref(at)[ATTACHMENT.len()..].to_owned()
}

/// What follows [`ATTACHMENT`] in the editor's reference to tile `n`.
fn tile_id(n: u64) -> String {
    format!("{TILE}{n}")
}

#[cfg(test)]
#[path = "social_writer_body_tests.rs"]
mod tests;
