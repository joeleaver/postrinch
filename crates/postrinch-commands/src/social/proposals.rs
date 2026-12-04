//! Drafts agents propose to the person (docs/ofscp.md, "Agents (MCP)"):
//! a post, reply or message an agent wrote, kept as a draft that goes only
//! when the person publishes or sends it. An agent writes and discards
//! only its own proposals, and only until the person saves one: from then
//! what it says is theirs. Each is judged in one step with the write, so
//! the person taking a proposal over is never lost to an agent's write.

use postrinch_store::{SocialDraft, SocialProposal};

use super::new_id;
use crate::{CommandError, CommandResult, Commands};

/// Why an agent may not change a draft.
enum Refusal {
    /// There is no draft by that id this caller sees.
    Missing,
    /// The person wrote it, or has saved it since an agent did.
    Persons,
    /// Another agent proposed it.
    Others(String),
}

impl Refusal {
    fn error(self, id: &str) -> CommandError {
        CommandError::Invalid(match self {
            Refusal::Missing => format!("There is no draft {id}."),
            Refusal::Persons => "That draft is the person's own: an agent reads it, \
                                 and writes a new draft to propose something else."
                .into(),
            Refusal::Others(agent) => format!(
                "That draft is {agent}'s proposal: write a new draft to propose \
                 something else."
            ),
        })
    }
}

impl Commands {
    /// Keep `draft` as `proposal`'s agent's proposal: a new one (no id), or
    /// one the same agent proposed that the person has not saved since.
    /// Returns it as kept.
    pub fn propose_social_draft(
        &self,
        draft: &SocialDraft,
        proposal: SocialProposal,
    ) -> CommandResult<SocialDraft> {
        let mut draft = self.checked_draft(draft)?;
        if draft.edits.is_some() {
            return Err(CommandError::Invalid(
                "An agent proposes something new: changes to a published post are the \
                 person's."
                    .into(),
            ));
        }
        let new = draft.id.is_empty();
        if new {
            draft.id = new_id();
        }
        let agent = proposal.agent.clone();
        draft.proposal = Some(SocialProposal {
            taken_over: false,
            ..proposal
        });
        draft.updated = super::now();
        let put = self.store.put_social_draft_if(&draft, |kept| match kept {
            None if new => Ok(()),
            None => Err(Refusal::Missing),
            Some(kept) => self.may_change(kept, &agent),
        })?;
        match put {
            Ok(_) => Ok(draft),
            Err(refusal) => Err(refusal.error(&draft.id)),
        }
    }

    /// Delete a draft `agent` proposed that the person has not saved since,
    /// with what came of uploading its files.
    pub fn discard_social_proposal(&self, id: &str, agent: &str) -> CommandResult<()> {
        let removed = self
            .store
            .remove_social_draft_if(id, |kept| self.may_change(kept, agent))?;
        match removed {
            Some(Ok(())) => Ok(()),
            Some(Err(refusal)) => Err(refusal.error(id)),
            None => Err(Refusal::Missing.error(id)),
        }
    }

    /// Whether `agent` may change `kept`: its own proposal, not taken over,
    /// of an account this caller sees.
    fn may_change(&self, kept: &SocialDraft, agent: &str) -> Result<(), Refusal> {
        if !self.sees_social(&kept.account) {
            return Err(Refusal::Missing);
        }
        match &kept.proposal {
            Some(p) if p.taken_over => Err(Refusal::Persons),
            Some(p) if p.agent != agent => Err(Refusal::Others(p.agent.clone())),
            Some(_) => Ok(()),
            None => Err(Refusal::Persons),
        }
    }
}
