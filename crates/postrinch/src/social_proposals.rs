//! Posts and messages agents proposed (docs/ofscp.md, "Agents (MCP)"):
//! social drafts that carry an agent's name and reason. They are loaded
//! with the lists, Social shown or not, so a notice tells of each new one
//! (notify.rs) as of a message an agent wrote; a click opens it where the
//! person publishes or sends it, under a banner naming the agent
//! (ui/social_proposal_banner.rs).

use postrinch_commands::{Commands, DRAFTS};
use postrinch_store::{ContentKind, SocialDraft};
use rinch::batch;

use crate::notify::Waiting;
use crate::state::{State, View};

/// The most of a proposal's words its notice shows, in chars.
const SHOWN_CHARS: usize = 60;

/// Load the drafts agents proposed into `state.social.proposals`.
pub fn load(commands: &Commands, state: State) {
    let loading = state.error.start_unasked("load proposed posts", "");
    if let Some(drafts) = loading.ended(commands.social_drafts()) {
        state.social.proposals.send(proposed(drafts));
    }
}

/// Those of `drafts` an agent proposed.
fn proposed(drafts: Vec<SocialDraft>) -> Vec<SocialDraft> {
    drafts
        .into_iter()
        .filter(|d| d.proposal.is_some())
        .collect()
}

impl State {
    /// A notice for each proposal waiting: its key, title, and the click
    /// that opens it.
    pub(crate) fn waiting_social_proposals(self) -> Vec<Waiting> {
        self.social
            .proposals
            .get()
            .into_iter()
            .map(|draft| {
                let id = draft.id.clone();
                let open: Box<dyn Fn()> = Box::new(move || self.open_social_proposal(&id));
                (format!("social|{}", draft.id), notice_title(&draft), open)
            })
            .collect()
    }

    /// Open a proposal: an article or memo in the editor beside Drafts, a
    /// message or reply in its place's composer.
    pub(crate) fn open_social_proposal(self, id: &str) {
        batch(|| {
            self.view.set(View::Social);
            self.open_social_view(DRAFTS);
        });
        self.open_listed_draft(id);
    }
}

/// What a proposal's notice says: who proposed what.
pub(crate) fn notice_title(draft: &SocialDraft) -> String {
    let agent = draft
        .proposal
        .as_ref()
        .map_or("An agent", |p| p.agent.as_str());
    let what = if draft.kind == ContentKind::Chat {
        "a message"
    } else {
        "a post"
    };
    format!("{agent} proposed {what}: {}", shown_words(draft))
}

/// A proposal's title, or how its body starts.
fn shown_words(draft: &SocialDraft) -> String {
    let words = draft
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or(draft.body.as_str());
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        return "(nothing written yet)".into();
    }
    let mut shown: String = words.chars().take(SHOWN_CHARS).collect();
    if shown.len() < words.len() {
        shown.push('\u{2026}');
    }
    shown
}

#[cfg(test)]
#[path = "social_proposals_tests.rs"]
mod tests;
