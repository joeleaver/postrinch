//! Drafts: posts, replies and messages being written, saved as the person
//! types and listed in Drafts (docs/ofscp.md "Writing"). Sending one is
//! [`super::posting`]'s.

use postrinch_store::{
    ContentKind, DraftPut, SocialDraft, SocialMessage, SocialPlace, SocialProposal,
    social_account_key,
};

use super::{new_id, now};
use crate::{CommandError, CommandResult, Commands};

impl Commands {
    /// A new draft from `account`, for `place` when chosen, answering
    /// `reply_to` there when given. It is not kept until saved.
    pub fn start_social_draft(
        &self,
        account: &str,
        place: Option<&str>,
        reply_to: Option<&str>,
        kind: ContentKind,
    ) -> CommandResult<SocialDraft> {
        let account = self.check_social(account)?;
        let draft = SocialDraft {
            id: new_id(),
            account: social_account_key(&account.actor),
            place: place.map(str::to_owned),
            reply_to: reply_to.map(str::to_owned),
            updated: now(),
            kind,
            title: None,
            body: String::new(),
            tags: Vec::new(),
            cover: None,
            attachments: Vec::new(),
            edits: None,
            proposal: None,
        };
        self.checked_draft(&draft)
    }

    /// Keep a draft as it is now, replacing the one with its id (a new id
    /// when it has none). Returns it as kept. Changes to a post that can no
    /// longer be edited are refused, and those kept for it go: nothing can
    /// come of them. They are refused with [`CommandError::EditsOver`] when
    /// its time for edits is over, and with [`CommandError::NotEditable`]
    /// when it is deleted or gone, also when that happens while this runs
    /// (the store judges it in one step with the write).
    ///
    /// This is the person's save. An agent's proposal stays with the
    /// draft until it is published, sent or discarded, still naming the
    /// agent, but taken over: what it says is the person's from then, and
    /// no agent changes it. A caller limited to some accounts, an agent,
    /// proposes instead ([`Commands::propose_social_draft`]).
    pub fn save_social_draft(&self, draft: &SocialDraft) -> CommandResult<SocialDraft> {
        if !self.sees_all() {
            return Err(CommandError::Invalid(
                "An agent proposes drafts: they are the person's to save.".into(),
            ));
        }
        let mut draft = self.checked_draft(draft)?;
        // Only an agent's proposal names one; the person's save never does.
        draft.proposal = None;
        if draft.id.is_empty() {
            draft.id = new_id();
        } else if let Some(kept) = self.store.social_draft(&draft.id)? {
            self.check_social(&kept.account)?;
            draft.proposal = kept.proposal.map(|p| SocialProposal {
                taken_over: true,
                ..p
            });
        }
        if let Err(error) = self.still_editable(&draft) {
            if matches!(
                error,
                CommandError::NotEditable(_) | CommandError::EditsOver(_)
            ) {
                self.store.remove_social_draft(&draft.id)?;
            }
            return Err(error);
        }
        draft.updated = now();
        match self.store.put_social_draft(&draft)? {
            DraftPut::Kept => Ok(draft),
            DraftPut::NothingToEdit => Err(CommandError::NotEditable(
                "It has been deleted, or is no longer on this computer.".into(),
            )),
        }
    }

    /// The drafts of every account this caller sees, the most recently
    /// changed first.
    pub fn social_drafts(&self) -> CommandResult<Vec<SocialDraft>> {
        let mut drafts = self.store.social_drafts()?;
        drafts.retain(|d| self.sees_social(&d.account));
        Ok(drafts)
    }

    /// The draft `id`; `None` when there is none this caller sees.
    pub fn social_draft(&self, id: &str) -> CommandResult<Option<SocialDraft>> {
        Ok(self
            .store
            .social_draft(id)?
            .filter(|d| self.sees_social(&d.account)))
    }

    /// Delete a draft, and what came of uploading its files (the engine's
    /// `cancel_draft_uploads` stops any still going up). Returns whether
    /// there was one this caller sees.
    pub fn remove_social_draft(&self, id: &str) -> CommandResult<bool> {
        if self.social_draft(id)?.is_none() {
            return Ok(false);
        }
        Ok(self.store.remove_social_draft(id)?)
    }

    /// `draft` as it is kept: its account by key, its place one the account
    /// knows, and the message it answers one that answers none. Changes to
    /// a post published already are an article's or a memo's, kept for its
    /// place, answering nothing.
    pub(crate) fn checked_draft(&self, draft: &SocialDraft) -> CommandResult<SocialDraft> {
        let account = self.check_social(&draft.account)?;
        let mut draft = draft.clone();
        draft.account = social_account_key(&account.actor);
        if draft.edits.is_some()
            && (draft.place.is_none()
                || draft.reply_to.is_some()
                || !matches!(draft.kind, ContentKind::Article | ContentKind::Memo))
        {
            return Err(CommandError::Invalid(
                "Changes to a post are an article's or a memo's, kept where it is.".into(),
            ));
        }
        match (&draft.place, &draft.reply_to) {
            (Some(place), reply_to) => {
                let place = self.check_place(&draft.account, place)?;
                if let Some(id) = reply_to {
                    draft.reply_to = Some(self.answered(&place, id)?.id);
                }
            }
            (None, Some(_)) => {
                return Err(CommandError::Invalid(
                    "A reply needs the place of the message it answers.".into(),
                ));
            }
            (None, None) => {}
        }
        Ok(draft)
    }

    /// The message a reply to `id` in `place` answers: `id` itself, or the
    /// message `id` answers, as replies go one level deep (§7.2).
    pub(crate) fn answered(&self, place: &SocialPlace, id: &str) -> CommandResult<SocialMessage> {
        let account = social_account_key(&place.account);
        let find = |id: &str| self.store.social_message(&account, &place.id, id);
        let Some(message) = find(id)? else {
            let outbox = self.place_outbox(&account, &place.id)?;
            return Err(CommandError::Invalid(if outbox.queued_post(id).is_some() {
                "That message is still being sent: answer it once it is.".into()
            } else {
                format!("There is no message {id} here to answer.")
            }));
        };
        match &message.parent {
            Some(parent) => find(parent)?.ok_or_else(|| {
                CommandError::Invalid(format!("The message {id} answers is not here."))
            }),
            None => Ok(message),
        }
    }
}
