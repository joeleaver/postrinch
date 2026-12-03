//! Drafts, after the authoring mockup's "Drafts": the articles and memos
//! being written, newest first, in a list beside the editor
//! (ui/social_drafts.rs). Choosing one opens it in the editor; one emptied
//! there is deleted as it is saved (social_writer_draft.rs), and goes from
//! the list. The list loads with Social while Drafts is open
//! (social_load.rs), and again whenever the open draft is saved.

use jiff::Zoned;
use postrinch_commands::{DRAFTS, SocialPlaceInfo};
use postrinch_model::Timestamp;
use postrinch_render::social::{article_title, markdown_snippet};
use postrinch_store::{ContentKind, PlaceRef, SocialDraft};

use crate::notice_object::Object;
use crate::social_stream_load::place_label;
use crate::social_writer_places::{POST_KINDS, info_of};
use crate::state::State;

/// How long a row's snippet is, at most, in characters.
const SNIPPET: usize = 110;

/// A draft as its row in Drafts shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftRow {
    pub id: String,
    /// "Article", "Memo".
    pub kind: &'static str,
    /// Where it goes: "Synth Makers › ▤ blog", or "no place yet".
    pub place: String,
    /// When it was last saved, as a list's dates are.
    pub when: String,
    /// An article's title, "Untitled" while it has none; a memo's first
    /// line.
    pub title: String,
    /// The first words after that.
    pub snippet: String,
}

/// The rows of Drafts: the articles and memos among `drafts`, newest
/// first, their places named as `places` name them. A reply or message
/// left in a composer comes back in its composer instead.
pub fn draft_rows(
    drafts: &[SocialDraft],
    places: &[SocialPlaceInfo],
    now: &Zoned,
) -> Vec<DraftRow> {
    let mut posts: Vec<&SocialDraft> = drafts
        .iter()
        .filter(|d| POST_KINDS.contains(&d.kind) && d.reply_to.is_none())
        .collect();
    posts.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
    posts.into_iter().map(|d| row_of(d, places, now)).collect()
}

fn row_of(d: &SocialDraft, places: &[SocialPlaceInfo], now: &Zoned) -> DraftRow {
    let (kind, (title, snippet)) = match d.kind {
        ContentKind::Article => ("Article", article_lines(d)),
        _ => ("Memo", memo_lines(&d.body)),
    };
    DraftRow {
        id: d.id.clone(),
        kind,
        place: place_named(d, places),
        when: crate::dates::short(Timestamp::from_millis(d.updated), now),
        title,
        snippet,
    }
}

/// Where `d` goes, as its row says.
fn place_named(d: &SocialDraft, places: &[SocialPlaceInfo]) -> String {
    let Some(id) = &d.place else {
        return "no place yet".into();
    };
    let to = PlaceRef {
        account: d.account.clone(),
        id: id.clone(),
    };
    match info_of(places, &to) {
        Some(info) => place_label(info),
        // Until the places load, nothing; a place left since says so.
        None if places.is_empty() => String::new(),
        None => "a place no longer yours".into(),
    }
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

impl State {
    /// Whether Drafts is the open view.
    pub fn in_drafts(self) -> bool {
        self.social.open.with(|open| open == DRAFTS)
    }

    /// A row of Drafts chosen: its draft opens in the editor beside the
    /// list, as it is kept now.
    pub fn open_listed_draft(self, id: &str) {
        let writer = self.social.writer;
        if writer.draft.with(|d| d.as_deref() == Some(id)) {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let attempt = self.error.start("open a draft", Object::new(""));
        let Some(drafts) = attempt.ended(commands.social_drafts()) else {
            return;
        };
        match drafts.into_iter().find(|d| d.id == id) {
            Some(draft) => writer.open_draft(draft, true, DRAFTS),
            // Gone since the list was loaded: the list loads again.
            None => self.social.changed.update(|n| *n += 1),
        }
    }

    /// ✎ New post in Drafts, which has no places of its own: a new
    /// article, or a memo from an account that may post only those, with
    /// where it goes still to be chosen.
    pub(crate) fn new_draft_post(self) {
        let places = self.social.writer.places.get();
        let Some(place) = places
            .iter()
            .find(|p| POST_KINDS.iter().any(|k| p.may_post.contains(k)))
        else {
            return;
        };
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let kind = POST_KINDS
            .into_iter()
            .find(|k| place.may_post.contains(k))
            .unwrap_or(ContentKind::Article);
        let account = place.place.account.clone();
        let attempt = self.error.start("start a post", Object::new(""));
        let started = commands.start_social_draft(&account, None, None, kind);
        if let Some(draft) = attempt.ended(started) {
            self.social.writer.open_draft(draft, false, DRAFTS);
        }
    }
}

#[cfg(test)]
#[path = "social_drafts_tests.rs"]
mod tests;
