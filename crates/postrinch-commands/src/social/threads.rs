//! A thread: the message that begins what is kept of it, and every message
//! under that one, as "N replies" opens it beside a stream. A reply may
//! answer a reply (§7.2 allows any parent), so a thread is a tree, shown
//! flat in the order its messages were made; and what begins it may itself
//! answer a message older than what is kept.

use std::collections::HashSet;

use postrinch_store::{SocialPlace, social_account_key};
use serde::{Deserialize, Serialize};

use super::overlay::{PlaceOutbox, SocialItem, SocialReplyAt, client_ids};
use super::pages::order;
use super::places::SocialPlaceInfo;
use crate::{CommandResult, Commands};

/// What begins a thread here, and the messages under it oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SocialThread {
    pub place: SocialPlaceInfo,
    /// The message that answers none, or, when the thread begins further
    /// back than what is kept, the oldest held ([`SocialItem::apart`]).
    pub root: SocialItem,
    /// Its replies and theirs, oldest first.
    pub replies: Vec<SocialItem>,
}

impl Commands {
    /// The thread `message` is in. A post still being sent is found by its
    /// client id. `None` for a message the place does not have.
    pub fn social_thread(
        &self,
        account: &str,
        place: &str,
        message: &str,
    ) -> CommandResult<Option<SocialThread>> {
        let place = self.check_place(account, place)?;
        let account = social_account_key(&place.account);
        let outbox = self.place_outbox(&account, &place.id)?;
        let Some(mut root) = self.thread_root(&place, &outbox, message)? else {
            return Ok(None);
        };
        let mut replies = Vec::new();
        if root.posted {
            let mut parents = vec![root.message.id.clone()];
            let mut seen: HashSet<String> = parents.iter().cloned().collect();
            while let Some(parent) = parents.pop() {
                let kept = self.store.social_replies(&account, &place.id, &parent)?;
                let sent = client_ids(&kept);
                for message in kept {
                    if seen.insert(message.id.clone()) {
                        parents.push(message.id.clone());
                        replies.push(outbox.lay_over(message));
                    }
                }
                replies.extend(outbox.queued(&account, &place.id, Some(&parent), &sent));
            }
        }
        replies.sort_by(|a, b| order(&a.message).cmp(&order(&b.message)));
        root.replies = replies.len();
        Ok(Some(SocialThread {
            place: self.place_info(place)?,
            root,
            replies,
        }))
    }

    /// The message `id` of a place, as shown; `None` for one the place does
    /// not have.
    pub fn social_message(
        &self,
        account: &str,
        place: &str,
        id: &str,
    ) -> CommandResult<Option<SocialItem>> {
        let place = self.check_place(account, place)?;
        let account = social_account_key(&place.account);
        if self
            .store
            .social_message(&account, &place.id, id)?
            .is_none()
        {
            return Ok(None);
        }
        self.message_item(&place, id).map(Some)
    }

    /// The message that begins what is kept of the thread `id` is in, as
    /// the place lists it ([`postrinch_store::Store::social_thread_root`]):
    /// up from it, the first that answers none or answers one not here, or
    /// the oldest of a circle of answers.
    fn thread_root(
        &self,
        place: &SocialPlace,
        outbox: &PlaceOutbox,
        id: &str,
    ) -> CommandResult<Option<SocialItem>> {
        let account = social_account_key(&place.account);
        let message = match self.store.social_message(&account, &place.id, id)? {
            Some(message) => message,
            None => match outbox.queued_post(id) {
                // A reply being sent is in the thread of what it answers.
                Some((_, post)) => match &post.reply_to {
                    Some(parent) => match self.store.social_message(&account, &place.id, parent)? {
                        Some(parent) => parent,
                        None => return Ok(None),
                    },
                    None => {
                        let kept = HashSet::new();
                        return Ok(outbox
                            .queued(&account, &place.id, None, &kept)
                            .into_iter()
                            .find(|item| item.message.id == id));
                    }
                },
                None => return Ok(None),
            },
        };
        // Up the thread. One on the way whose content is not here yet (an
        // interrupted put, finished by its repeat) leaves `message` shown.
        let message = self
            .store
            .social_thread_root(&account, &place.id, &message.id)?
            .unwrap_or(message);
        let apart = match &message.parent {
            Some(parent) => self
                .store
                .social_message(&account, &place.id, parent)?
                .is_none(),
            None => false,
        };
        let mut root = outbox.lay_over(message);
        root.apart = apart;
        Ok(Some(root))
    }

    /// Fill in what `item` shows of its thread: how many messages are
    /// under it, those being sent among them, the newest of them unread,
    /// and whether it answers a message not kept here.
    pub(crate) fn fill_thread(
        &self,
        outbox: &PlaceOutbox,
        item: &mut SocialItem,
    ) -> CommandResult<()> {
        let m = &item.message;
        item.apart = match &m.parent {
            Some(parent) => self
                .store
                .social_message(&m.account, &m.place, parent)?
                .is_none(),
            None => false,
        };
        item.replies = 0;
        item.newest_unread_reply = None;
        if !item.posted {
            return Ok(());
        }
        let (account, place) = (m.account.clone(), m.place.clone());
        let mut parents = vec![m.id.clone()];
        let mut seen: HashSet<String> = parents.iter().cloned().collect();
        while let Some(parent) = parents.pop() {
            let stamps = self.store.social_reply_stamps(&account, &place, &parent)?;
            for stamp in &stamps {
                if !seen.insert(stamp.id.clone()) {
                    continue;
                }
                item.replies += 1;
                let newer = item
                    .newest_unread_reply
                    .as_ref()
                    .is_none_or(|n| (stamp.created, stamp.seq) > (n.created, n.seq));
                if stamp.unread && newer {
                    item.newest_unread_reply = Some(SocialReplyAt {
                        id: stamp.id.clone(),
                        created: stamp.created,
                        seq: stamp.seq,
                    });
                }
                parents.push(stamp.id.clone());
            }
            let queued = outbox.queued_replies(&parent);
            if queued.is_empty() {
                continue;
            }
            // A post sync has kept, its change not yet taken off the
            // outbox, is counted once.
            let sent = client_ids(&self.store.social_replies(&account, &place, &parent)?);
            item.replies += queued.into_iter().filter(|id| !sent.contains(*id)).count();
        }
        Ok(())
    }
}
