//! Following a quote, in a stream that shows replies at their own time
//! (docs/ofscp.md "Reading", the reply-style mockup's "Quote clicked"):
//! the stream goes to the message a reply quotes and marks it, loading
//! back to it when it is older than what shows, and "↓ Back" returns to the
//! reply. A quoted message the stream doesn't list (its view's filters
//! leave it out) opens in its thread beside the stream instead.

use postrinch_commands::SocialItem;

use crate::social_stream::{Keep, Loaded, MessageAt, StreamUi};
use crate::social_stream_shown::{lasting, time_of};
use crate::state::State;

/// A quote followed: where to, and where Back returns.
#[derive(Debug, Clone, PartialEq)]
pub struct Jump {
    /// The message quoted, and when it was made: the stream loads back to
    /// it.
    pub to: Keep,
    /// The reply whose quote was followed, as its row knows it, and its
    /// time, as Back names it.
    pub from: MessageAt,
    pub from_time: String,
    /// The quoted message's row, once the stream shows it and has gone
    /// there; `None` on the way. Marked while the jump lasts.
    pub at: Option<MessageAt>,
    /// The stream got as far back as it was, and it wasn't there (deleted
    /// and dropped meanwhile): the jump ends.
    pub missed: bool,
}

impl Jump {
    /// The message to load back to, while the stream is on its way to it.
    pub fn on_the_way(&self) -> Option<Keep> {
        (self.at.is_none() && !self.missed).then(|| self.to.clone())
    }

    /// Where the stream is in getting to the message: its row once it is
    /// loaded, or [`Jump::missed`] once `loaded` goes back past it without
    /// it. `None` while it is still on the way. That nothing older waits
    /// says it is gone only of a load asked to go back to it: one from
    /// before may have stopped short, at a view's floor.
    pub fn arrives(&self, loaded: &Loaded) -> Option<Jump> {
        self.on_the_way()?;
        if let Some(shown) = loaded
            .messages
            .iter()
            .find(|s| MessageAt::of(&s.item) == self.to.at || lasting(&s.item) == self.to.at)
        {
            return Some(Jump {
                at: Some(lasting(&shown.item)),
                ..self.clone()
            });
        }
        let past = loaded
            .messages
            .first()
            .is_some_and(|oldest| oldest.message().created < self.to.created)
            || (!loaded.older && self.asked_by(loaded));
        past.then(|| Jump {
            missed: true,
            ..self.clone()
        })
    }

    /// Whether `loaded` was asked to go back as far as the message.
    fn asked_by(&self, loaded: &Loaded) -> bool {
        loaded
            .kept
            .as_ref()
            .is_some_and(|k| k.created <= self.to.created)
    }
}

impl StreamUi {
    /// The message a load keeps shown, with every newer one: the oldest
    /// shown while the person reads back, or a followed quote's on the way
    /// to it, whichever is older.
    pub(crate) fn keep(self) -> Option<Keep> {
        let oldest = if self.reading_back.get() {
            self.loaded.with(|l| {
                let oldest = l.as_ref()?.messages.first()?;
                Some(Keep {
                    at: MessageAt::of(&oldest.item),
                    created: oldest.message().created,
                })
            })
        } else {
            None
        };
        let quoted = self.jump.with(|j| j.as_ref().and_then(Jump::on_the_way));
        match (oldest, quoted) {
            (Some(a), Some(b)) => Some(if b.created < a.created { b } else { a }),
            (a, b) => a.or(b),
        }
    }
}

impl State {
    /// A reply's quote clicked: the stream goes to what it answers when it
    /// lists that, else that opens in its thread beside the stream.
    pub fn follow_quote(self, reply: &SocialItem) {
        let Some(quote) = &reply.quote else { return };
        let m = &reply.message;
        let to = MessageAt {
            account: m.account.clone(),
            place: m.place.clone(),
            id: quote.id.clone(),
        };
        if !quote.listed {
            self.open_social_thread_at(to);
            return;
        }
        let stream = self.social.stream;
        stream.menu.set(None);
        stream.jump.set(Some(Jump {
            to: Keep {
                at: to,
                created: quote.created,
            },
            from: lasting(reply),
            from_time: time_of(m.created, crate::dates::now().time_zone()),
            at: None,
            missed: false,
        }));
        // What shows may not go back as far: the next load does.
        stream.again.update(|n| *n += 1);
    }

    /// The stream loaded with a quote followed: note whether it got there.
    /// Returns the row to go to, when it just did.
    pub fn quote_arrives(self, loaded: &Loaded) -> Option<MessageAt> {
        let jump = self.social.stream.jump;
        let arrived = jump.with(|j| j.as_ref().and_then(|j| j.arrives(loaded)))?;
        // Gone: there is nothing to go to, nor back from.
        if arrived.missed {
            jump.set(None);
            return None;
        }
        let at = arrived.at.clone();
        jump.set(Some(arrived));
        at
    }

    /// "↓ Back": the jump is over. Returns the reply to go back to.
    pub fn back_from_quote(self) -> Option<MessageAt> {
        let jump = self.social.stream.jump;
        let from = jump.with(|j| j.as_ref().map(|j| j.from.clone()));
        jump.set(None);
        from
    }
}

#[cfg(test)]
#[path = "social_stream_jump_tests.rs"]
mod tests;
