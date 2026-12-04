//! Reading a message again for what its provider gives anew each time: the
//! addresses of its attachments, which may be short-lived (§5.8
//! *Revocation*). Nothing is kept of it: the messages here come in by
//! their own ways.
//!
//! No endpoint gives one message, so it is found by walking back from the
//! newest page of the side holding it. A list of old pictures asks for many
//! messages of one place at once: asks for a place take turns, and one is
//! served by what a walk just before it passed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use postrinch_ofscp::http::{Direction, PageRequest};
use postrinch_ofscp::ofscp_core::wire::{Attachment, MessagesPage, TimelineItem};

use super::pages::Asking;
use super::sides::{At, Side};
use crate::live::held_at;
use crate::locks::PassingLocks;
use crate::paging::{PAGE_LIMIT, Walked};
use crate::sync::message::kept_id;
use crate::{Social, SocialResult, parse_actor};

/// How long what a walk passed serves the asks after it: less than any
/// address worth giving out is good for.
const FRESH: Duration = Duration::from_secs(30);

/// The most pages one walk reads: 2,000 messages back.
const MAX_WALK: usize = 20;

/// The messages walks passed lately, by place, and the asks' turns.
#[derive(Default)]
pub(crate) struct Reread {
    turns: PassingLocks,
    passed: Mutex<HashMap<String, Passed>>,
}

/// What a walk passed: each message's attachments, and how far back it
/// went.
#[derive(Clone)]
struct Passed {
    when: Instant,
    down_to: i64,
    /// When the newest it passed was made.
    up_to: i64,
    /// It ended before it got there.
    stopped: bool,
    messages: Arc<HashMap<String, Vec<Attachment>>>,
}

impl Passed {
    /// Whether it says what `id`, made at `created`, carries.
    fn answers(&self, id: &str, created: i64) -> bool {
        let covers = created <= self.up_to && (self.stopped || self.down_to < created);
        self.when.elapsed() < FRESH && (self.messages.contains_key(id) || covers)
    }
}

impl Social {
    /// The attachments of the message `id` of `place`, made at `created`,
    /// as its provider gives them now. `None` when it does not have the
    /// message any more, or too far back to look for.
    pub async fn attachments_again(
        &self,
        actor: &str,
        place: &str,
        id: &str,
        created: i64,
    ) -> SocialResult<Option<Vec<Attachment>>> {
        let actor = parse_actor(actor)?;
        let account = self.account(&actor).await?;
        let at = self.at(&actor, place).await?;
        let Some(side) = at.side_of(id) else {
            return Ok(None);
        };
        let key = format!("{}\u{1f}{place}\u{1f}{}", account.actor, side.holder);
        let _turn = self.history.reread.turns.hold(key.clone()).await;
        let known = self.history.reread.known(&key);
        if let Some(passed) = known.filter(|p| p.answers(id, created)) {
            return Ok(passed.messages.get(id).cloned());
        }
        let identity = self.identity(&account).await?;
        let asking = Asking::new(self, &identity, &at, &side);
        let passed = asking.walk_to(id, created).await?;
        let found = passed.messages.get(id).cloned();
        self.history.reread.keep(key, passed);
        Ok(found)
    }
}

impl Reread {
    fn known(&self, key: &str) -> Option<Passed> {
        let passed = self.passed.lock().unwrap_or_else(PoisonError::into_inner);
        passed.get(key).cloned()
    }

    fn keep(&self, key: String, walk: Passed) {
        let mut passed = self.passed.lock().unwrap_or_else(PoisonError::into_inner);
        passed.retain(|_, p| p.when.elapsed() < FRESH);
        passed.insert(key, walk);
    }
}

impl At {
    /// The side holding the message kept as `id`.
    fn side_of(&self, id: &str) -> Option<Side> {
        let holder = held_at(&self.host, id);
        self.sides().iter().find(|s| s.holder == holder).cloned()
    }
}

impl Asking<'_> {
    /// Walk back from the newest page to the message kept as `id`, or past
    /// when it was made.
    async fn walk_to(&self, id: &str, created: i64) -> SocialResult<Passed> {
        let when = Instant::now();
        let reader = self.at.reader(self.identity.actor());
        let mut messages = HashMap::new();
        let (mut down_to, mut up_to) = (i64::MAX, i64::MIN);
        let mut stopped = true;
        let holder = self.side.holder.to_string();
        // Its own limit stops it short of the most a walk may go.
        let mut walked = Walked::new(&holder, &self.at.place.id, MAX_WALK);
        let mut request = PageRequest::newest().limit(PAGE_LIMIT);
        for _ in 0..MAX_WALK {
            let MessagesPage { items, page } = self.fetch(&request).await?;
            for item in items {
                if let TimelineItem::Message(message) = item {
                    let made = message.created_at.as_millisecond();
                    (down_to, up_to) = (down_to.min(made), up_to.max(made));
                    let kept = kept_id(&reader, &self.side.holder, message.id.as_str());
                    messages.insert(kept, message.attachments);
                }
            }
            if messages.contains_key(id) || down_to < created {
                stopped = false;
                break;
            }
            match page.next_cursor {
                Some(next) => {
                    // One that goes round is no beginning.
                    walked.follow(&next)?;
                    request = PageRequest::after(next, Direction::Backward).limit(PAGE_LIMIT);
                }
                // Its beginning: nothing older is there.
                None => {
                    (down_to, stopped) = (i64::MIN, false);
                    break;
                }
            }
        }
        Ok(Passed {
            when,
            down_to,
            up_to,
            stopped,
            messages: Arc::new(messages),
        })
    }
}
