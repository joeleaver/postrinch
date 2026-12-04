//! What a stream that shows replies at their own time quotes over each
//! reply: the message it answers ([`SocialQuote`]), and whether that one
//! is listed in the stream too or is read in its thread.

use postrinch_store::SocialMessage;

use super::overlay::{PlaceOutbox, SocialItem, SocialQuote};
use crate::{CommandResult, Commands};

impl Commands {
    /// Fill in what `item` quotes: the message it answers, kept or being
    /// sent, and whether the stream lists that one too, as `lists` says.
    /// One whose parent isn't here is [`SocialItem::apart`] and quotes
    /// nothing.
    pub(crate) fn fill_quote(
        &self,
        outbox: &PlaceOutbox,
        item: &mut SocialItem,
        lists: impl Fn(&SocialMessage) -> bool,
    ) -> CommandResult<()> {
        item.apart = false;
        item.quote = None;
        item.replies = 0;
        item.newest_unread_reply = None;
        let m = &item.message;
        let Some(parent) = &m.parent else {
            return Ok(());
        };
        let found = match self.store.social_message(&m.account, &m.place, parent)? {
            Some(kept) => Some(outbox.lay_over(kept)),
            None => outbox.queued_one(&m.account, &m.place, parent),
        };
        let Some(parent) = found else {
            item.apart = true;
            return Ok(());
        };
        let p = &parent.message;
        let text = if p.deleted {
            String::new()
        } else {
            self.snippet(p)?
        };
        item.quote = Some(SocialQuote {
            id: p.id.clone(),
            author: p.author.clone(),
            text,
            deleted: p.deleted,
            created: p.created,
            seq: p.seq,
            listed: lists(p),
        });
        Ok(())
    }
}
