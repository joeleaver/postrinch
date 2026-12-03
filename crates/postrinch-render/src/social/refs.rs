//! The `attachment:` references a Markdown body places its message's own
//! files with (§5.3 *Inline attachments*: `![caption](attachment:<id>)`
//! shows one, `[text](attachment:<id>)` links to it), and the form a draft
//! keeps them in while its files have no ids yet.
//!
//! A file gets its `id` from its provider when it is uploaded (§5.8), and a
//! draft's files go up while it is written, or only once it is sent. So a
//! draft's body names its n-th attachment `attachment:draft.<n>`, and the
//! outbox names each by its id once all of them are up. A `.` is never in
//! an id (§2.4, `[A-Za-z0-9_-]`), so no reference a provider could have
//! made reads as a draft's.
//!
//! References are found by parsing the Markdown, so the same words in a code
//! span or block, or escaped in the text, are left as they are.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

/// The scheme of a reference to one of the message's attachments.
pub const ATTACHMENT: &str = "attachment:";

/// What a draft's reference names after [`ATTACHMENT`], before the index.
const DRAFT: &str = "draft.";

/// The reference a draft's body places its attachment `n` (counted from 0,
/// in the draft's `attachments`, its cover apart) with.
pub fn draft_ref(n: usize) -> String {
    format!("{ATTACHMENT}{DRAFT}{n}")
}

/// The attachment a draft's reference names, from what follows
/// [`ATTACHMENT`]: `draft.2` is 2. `None` for anything else.
pub fn draft_index(id: &str) -> Option<usize> {
    let n = id.strip_prefix(DRAFT)?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

/// What becomes of one reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefChange {
    /// It stays as it is.
    Keep,
    /// It names this instead of what it named (what follows
    /// [`ATTACHMENT`]).
    Name(String),
    /// A picture placed by it goes, caption and all. A link stays.
    Drop,
}

/// A reference in a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ref<'a> {
    /// What follows [`ATTACHMENT`].
    pub id: &'a str,
    /// Whether it places a picture (`![…](…)`), not a link.
    pub picture: bool,
}

/// `markdown` with each inline `attachment:` reference changed as `change`
/// says, given it in the order they are written. A reference by label
/// (`![caption][label]`, defined elsewhere) is not given: the editor that
/// writes drafts never writes one.
pub fn change_attachment_refs(
    markdown: &str,
    mut change: impl FnMut(Ref<'_>) -> RefChange,
) -> String {
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    // What is open: where it starts and ends, and where the text inside it
    // ends, after which comes its destination.
    let mut open: Vec<Open> = Vec::new();
    for (event, range) in Parser::new_ext(markdown, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                ..
            })
            | Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                let picture = markdown[range.clone()].starts_with('!');
                inside(&mut open, &range);
                open.push(Open {
                    dest: dest_url.into_string(),
                    inline: link_type == LinkType::Inline,
                    picture,
                    text_end: range.start,
                    range,
                });
            }
            Event::End(TagEnd::Image | TagEnd::Link) => {
                let Some(o) = open.pop() else { continue };
                if let Some(edit) = edit_of(markdown, &o, &mut change) {
                    edits.push(edit);
                }
            }
            _ => inside(&mut open, &range),
        }
    }
    apply(markdown, edits)
}

/// A link or picture being read.
struct Open {
    dest: String,
    inline: bool,
    picture: bool,
    range: Range<usize>,
    text_end: usize,
}

/// The Markdown the editor reads and writes, as far as references go.
fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// Something at `range` is inside what is open last.
fn inside(open: &mut [Open], range: &Range<usize>) {
    if let Some(o) = open.last_mut() {
        o.text_end = o.text_end.max(range.end);
    }
}

/// What to write in place of `o`, if anything.
fn edit_of(
    markdown: &str,
    o: &Open,
    change: &mut impl FnMut(Ref<'_>) -> RefChange,
) -> Option<(Range<usize>, String)> {
    let id = o.dest.strip_prefix(ATTACHMENT)?;
    if !o.inline {
        return None;
    }
    match change(Ref {
        id,
        picture: o.picture,
    }) {
        RefChange::Keep => None,
        RefChange::Drop if o.picture => Some((o.range.clone(), String::new())),
        RefChange::Drop => None,
        RefChange::Name(new) => {
            // `](`, then the destination as written: ours are written plain.
            let tail = &markdown[o.text_end..o.range.end];
            let opens = tail.find("](")? + 2;
            let at = opens + tail[opens..].find(o.dest.as_str())?;
            let start = o.text_end + at + ATTACHMENT.len();
            Some((start..start + id.len(), new))
        }
    }
}

/// `markdown` with `edits` made, in order; one inside another made already
/// (a picture placed inside a link that went) is not.
fn apply(markdown: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    let mut out = String::with_capacity(markdown.len());
    let mut at = 0;
    for (range, with) in edits {
        if range.start < at {
            continue;
        }
        out.push_str(&markdown[at..range.start]);
        out.push_str(&with);
        at = range.end;
    }
    out.push_str(&markdown[at..]);
    out
}

#[cfg(test)]
#[path = "refs_tests.rs"]
mod tests;
