//! Editing a message of the account's own (§7.1 *Editing*): at once, as a
//! composer edits a chat message, or kept as a draft while an article or
//! memo is changed in the editor, its files uploading as they are added,
//! and saved as the edit when the person presses Save (docs/ofscp.md
//! "Writing").
//!
//! These speak for the person to others: the window calls them on the
//! person's say. An agent proposes instead (docs/ofscp.md "Agents").

use postrinch_store::{
    ContentKind, SocialChange, SocialContent, SocialDraft, SocialMessage, SocialPlace,
    social_account_key,
};

use super::overlay::SocialItem;
use super::{actor_domain, kind_of, new_id, now, same_actor, uri_domain};
use crate::{CommandError, CommandResult, Commands};

impl Commands {
    /// How far the clock of the provider holding `place` (for a
    /// conversation, `account`'s home provider) is ahead of this
    /// computer's, in milliseconds, as its `Date` header said when it was
    /// last synced; 0 when that is not known. A message's `editUntil` is
    /// the provider's time (§7.1), so it is judged by this.
    pub fn social_clock_offset_ms(&self, account: &str, place: &str) -> i64 {
        let domain = uri_domain(place).unwrap_or_else(|| actor_domain(account));
        match self.store.social_provider(&domain) {
            Ok(provider) => provider.map_or(0, |p| p.clock_offset_ms),
            Err(error) => {
                tracing::warn!(%error, domain, "a provider's clock could not be read");
                0
            }
        }
    }

    /// Give a message of the account's own new content (§7.1 *Editing*:
    /// until its `editUntil`, or always when it has none).
    pub fn edit_social_message(
        &self,
        account: &str,
        place: &str,
        message: &str,
        content: &SocialContent,
    ) -> CommandResult<SocialItem> {
        let place = self.check_place(account, place)?;
        self.check_speaks("edit a message")?;
        let (kept, kind) = self.editable(&place, message)?;
        let content = self.checked_content(&place.account, kind, content.clone())?;
        let change = SocialChange::Edit {
            message: kept.id.clone(),
            content,
        };
        self.queue_change(&place.account, Some(&place.id), &change)?;
        self.message_item(&place, &kept.id)
    }

    /// The changes kept for the account's own post `message` in `place`
    /// ([`SocialDraft::edits`]); `None` when there are none.
    pub fn social_edit_draft(
        &self,
        account: &str,
        place: &str,
        message: &str,
    ) -> CommandResult<Option<SocialDraft>> {
        let place = self.check_place(account, place)?;
        let account = social_account_key(&place.account);
        Ok(self.store.social_edit_draft(&account, &place.id, message)?)
    }

    /// A new draft of changes to the account's own article or memo
    /// `message` in `place`, holding `content`, what it says now. It is
    /// not kept until saved, and readers see it only once it is sent as
    /// the post's edit ([`Commands::send_social_edit`]).
    pub fn start_social_edit(
        &self,
        account: &str,
        place: &str,
        message: &str,
        content: SocialContent,
    ) -> CommandResult<SocialDraft> {
        let place = self.check_place(account, place)?;
        let (kept, kind) = self.editable(&place, message)?;
        if !matches!(kind, ContentKind::Article | ContentKind::Memo) {
            return Err(CommandError::Invalid(
                "Only an article or a memo is changed in the editor.".into(),
            ));
        }
        let draft = SocialDraft {
            id: new_id(),
            account: social_account_key(&place.account),
            place: Some(place.id),
            reply_to: None,
            updated: now(),
            kind,
            title: content.title,
            body: content.body,
            tags: content.tags,
            cover: content.cover,
            attachments: content.attachments,
            edits: Some(kept.id),
            proposal: None,
        };
        self.checked_draft(&draft)
    }

    /// Save: the changes `draft` holds are queued as the edit of the post
    /// it changes, and the draft is gone. Its files uploaded already go
    /// with the edit, and one still going up lands on it when it is, as a
    /// post's do ([`Commands::send_social`]). Sending it twice queues it
    /// once: the draft's id is the edit's client id. Once the post's time
    /// for edits is over, [`CommandError::EditsOver`], and the draft goes.
    pub fn send_social_edit(&self, draft: &SocialDraft) -> CommandResult<SocialItem> {
        if let Some(kept) = self.store.social_draft(&draft.id)? {
            self.check_social(&kept.account)?;
        }
        let draft = self.checked_draft(draft)?;
        self.check_speaks("edit a message")?;
        let (Some(message), Some(place)) = (&draft.edits, &draft.place) else {
            return Err(CommandError::Invalid(
                "That is no change to a post published already.".into(),
            ));
        };
        let place = self.check_place(&draft.account, place)?;
        let (kept, kind) = match self.editable(&place, message) {
            Ok(editable) => editable,
            // Nothing can come of the changes kept for it now.
            Err(error @ CommandError::EditsOver(_)) => {
                self.store.remove_social_draft(&draft.id)?;
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        let content = SocialContent {
            body: draft.body.clone(),
            title: draft.title.clone(),
            tags: draft.tags.clone(),
            cover: draft.cover.clone(),
            attachments: draft.attachments.clone(),
        };
        let change = SocialChange::Edit {
            message: kept.id.clone(),
            content: self.checked_content(&place.account, kind, content)?,
        };
        self.store.queue_social_draft(
            &draft.account,
            &draft.id,
            Some(&place.id),
            &change,
            now(),
        )?;
        self.message_item(&place, &kept.id)
    }

    /// Whether `draft`, as [`Commands::checked_draft`] gives it, may be
    /// kept: anything but changes to a post is; those are while the post
    /// may still be edited, and are otherwise [`CommandError::EditsOver`]
    /// when its time for edits is over, [`CommandError::NotEditable`] for
    /// any other reason. Whether the post is still here and not deleted is
    /// judged again by the store as it keeps them
    /// ([`postrinch_store::Store::put_social_draft`]): sync may delete it
    /// in between.
    pub(super) fn still_editable(&self, draft: &SocialDraft) -> CommandResult<()> {
        let (Some(message), Some(place)) = (&draft.edits, &draft.place) else {
            return Ok(());
        };
        let place = self.check_place(&draft.account, place)?;
        match self.editable(&place, message) {
            Ok(_) => Ok(()),
            Err(CommandError::Invalid(why)) => Err(CommandError::NotEditable(why)),
            Err(other) => Err(other),
        }
    }

    /// The account's own message `message` in `place`, which may still be
    /// edited, and the kind of content it is; [`CommandError::EditsOver`]
    /// once its time for edits is over.
    fn editable(
        &self,
        place: &SocialPlace,
        message: &str,
    ) -> CommandResult<(SocialMessage, ContentKind)> {
        let kept = self.posted(place, message)?;
        if !same_actor(&kept.author, &place.account) {
            return Err(CommandError::Invalid(
                "You can edit only what you wrote.".into(),
            ));
        }
        if let Some(until) = kept
            .message
            .pointer("/permissions/editUntil")
            .and_then(serde_json::Value::as_str)
            && until.parse::<jiff::Timestamp>().is_ok_and(|until| {
                // The provider's time, judged by its clock.
                let offset = self.social_clock_offset_ms(&place.account, &place.id);
                until.as_millisecond() <= now().saturating_add(offset)
            })
        {
            return Err(CommandError::EditsOver(
                "It can't be edited any more: its time for edits is over.".into(),
            ));
        }
        let Some(kind) = kind_of(&kept.kind) else {
            return Err(CommandError::Invalid(format!(
                "Postrinch can't edit a {:?} message.",
                kept.kind
            )));
        };
        Ok((kept, kind))
    }
}
