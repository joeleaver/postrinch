//! Drafts, after the authoring mockup's "Drafts": what is being written,
//! newest first, in a list beside the editor (ui/social_drafts.rs):
//! articles and memos, and replies and messages left unsent in a
//! composer. Choosing an article or memo opens it in the editor; one
//! emptied there is deleted as it is saved (social_writer_draft.rs), and
//! goes from the list. Choosing a reply or message opens its place with
//! the composer holding it (social_drafts_open.rs). Changes kept for a
//! post published already are the post's, brought back by ✎ on it
//! (social_writer_edit.rs), and are not listed. The list loads with Social
//! while Drafts is open (social_load.rs), and again whenever the open
//! draft is saved.

use jiff::Zoned;
use postrinch_commands::{Commands, SocialPlaceInfo};
use postrinch_model::Timestamp;
use postrinch_render::social::{article_title, markdown_snippet};
use postrinch_store::{ContentKind, DraftMedia, PlaceKind, PlaceRef, SocialDraft};

use crate::social_stream_load::place_label;
use crate::social_writer_places::{POST_KINDS, info_of};

/// How long a row's snippet is, at most, in characters.
const SNIPPET: usize = 110;

/// A draft as Drafts lists it: with a reply, who wrote what it answers.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub draft: SocialDraft,
    /// The author of the message a reply answers; `None` for what is no
    /// reply, and for a message no longer here.
    pub answers: Option<String>,
}

/// `drafts` as Drafts lists them, each reply with who wrote what it
/// answers, as the store has it now.
pub fn listed(commands: &Commands, drafts: Vec<SocialDraft>) -> Vec<Listed> {
    drafts
        .into_iter()
        .map(|draft| {
            let answers = match (&draft.place, &draft.reply_to) {
                (Some(place), Some(id)) => commands
                    .social_message(&draft.account, place, id)
                    .ok()
                    .flatten()
                    .map(|item| item.message.author),
                _ => None,
            };
            Listed { draft, answers }
        })
        .collect()
}

/// A draft as its row in Drafts shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftRow {
    pub id: String,
    /// "Article", "Memo", "Reply", "Message".
    pub kind: &'static str,
    /// Where it goes: "Synth Makers › ▤ blog", or "no place yet".
    pub place: String,
    /// When it was last saved, as a list's dates are.
    pub when: String,
    /// An article's title, "Untitled" while it has none; a memo's or a
    /// message's first line; whom a reply answers, "to Mira".
    pub title: String,
    /// The first words after that.
    pub snippet: String,
    /// An article's cover, drawn small beside its words.
    pub cover: Option<DraftMedia>,
}

/// The rows of Drafts: what is being written among `drafts`, newest
/// first, their places named as `places` name them, and people as `name`
/// does (`account`, `user`). Changes kept for a post published already
/// are not listed.
pub fn draft_rows(
    drafts: &[Listed],
    places: &[SocialPlaceInfo],
    name: &dyn Fn(&str, &str) -> String,
    now: &Zoned,
) -> Vec<DraftRow> {
    let mut shown: Vec<&Listed> = drafts.iter().filter(|l| is_listed(&l.draft)).collect();
    shown.sort_by(|a, b| {
        let (a, b) = (&a.draft, &b.draft);
        b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id))
    });
    shown
        .into_iter()
        .map(|l| row_of(l, places, name, now))
        .collect()
}

/// Whether Drafts lists `d`: an article or memo being written, or a
/// message or reply left in a composer.
pub fn is_listed(d: &SocialDraft) -> bool {
    let post = POST_KINDS.contains(&d.kind) && d.reply_to.is_none();
    d.edits.is_none() && (post || d.kind == ContentKind::Chat)
}

fn row_of(
    l: &Listed,
    places: &[SocialPlaceInfo],
    name: &dyn Fn(&str, &str) -> String,
    now: &Zoned,
) -> DraftRow {
    let d = &l.draft;
    let (kind, (title, snippet)) = match (d.kind, &d.reply_to) {
        (ContentKind::Article, _) => ("Article", article_lines(d)),
        (ContentKind::Chat, Some(_)) => ("Reply", reply_lines(l, name)),
        (ContentKind::Chat, None) => ("Message", memo_lines(&d.body)),
        _ => ("Memo", memo_lines(&d.body)),
    };
    DraftRow {
        id: d.id.clone(),
        kind,
        place: place_named(d, places, name),
        when: crate::dates::short(Timestamp::from_millis(d.updated), now),
        title,
        snippet,
        cover: d.cover.clone().filter(|_| d.kind == ContentKind::Article),
    }
}

/// Where `d` goes, as its row says: a channel with its group, a private
/// conversation by the person's name.
fn place_named(
    d: &SocialDraft,
    places: &[SocialPlaceInfo],
    name: &dyn Fn(&str, &str) -> String,
) -> String {
    let Some(id) = &d.place else {
        return "no place yet".into();
    };
    let to = PlaceRef {
        account: d.account.clone(),
        id: id.clone(),
    };
    match info_of(places, &to) {
        Some(info) if info.place.kind == PlaceKind::Conversation => {
            name(&info.place.account, &info.name)
        }
        Some(info) => place_label(info),
        // Until the places load, nothing; a place left since says so.
        None if places.is_empty() => String::new(),
        None => "a place no longer yours".into(),
    }
}

/// Whom a reply answers, "to Mira", and its words.
fn reply_lines(l: &Listed, name: &dyn Fn(&str, &str) -> String) -> (String, String) {
    let to = match &l.answers {
        Some(author) => format!("to {}", name(&l.draft.account, author)),
        None => "to a message no longer here".into(),
    };
    let words = l.draft.body.split_whitespace().collect();
    (to, cut(words))
}

/// An article's title, as its own or as its body gives it, and its first
/// words.
fn article_lines(d: &SocialDraft) -> (String, String) {
    let own = d.title.clone().filter(|t| !t.trim().is_empty());
    let from_body = own
        .is_none()
        .then(|| article_title("text/markdown", &d.body));
    let title = own.clone().or(from_body.flatten());
    let snippet = markdown_snippet(&d.body, own.is_none() && title.is_some(), SNIPPET);
    (title.unwrap_or_else(|| "Untitled".into()), snippet)
}

/// A memo's first line, and the words after it. A memo is plain text.
fn memo_lines(body: &str) -> (String, String) {
    let mut lines = body.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or_default();
    let rest: Vec<&str> = lines.flat_map(str::split_whitespace).collect();
    (cut(first.split_whitespace().collect()), cut(rest))
}

/// `words` on one line, cut at a word to at most [`SNIPPET`] characters,
/// with "…" where there were more.
fn cut(words: Vec<&str>) -> String {
    let mut out = String::new();
    for (n, w) in words.iter().enumerate() {
        let sep = usize::from(n > 0);
        if out.chars().count() + sep + w.chars().count() > SNIPPET {
            out.push('\u{2026}');
            break;
        }
        if sep == 1 {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

#[cfg(test)]
#[path = "social_drafts_tests.rs"]
mod tests;
