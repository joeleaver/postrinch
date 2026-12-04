//! Replying in a stream's own composer, in a stream that shows replies at
//! their own time (the reply-style mockup's "Replying"): ↩ on a message
//! makes what is being written answer it, "Replying to Ada …" over the
//! composer says so, and ✕ there stops it.

use postrinch_store::PlaceRef;

use crate::social_compose::{Composer, WriteTo};
use crate::social_stream::MessageAt;

impl Composer {
    /// ↩ on the message `at`: what is being written answers it, in its
    /// place, and the text box takes the keys. Not while editing.
    pub fn reply_to(self, at: &MessageAt) {
        if self.editing.with(Option::is_some) {
            return;
        }
        let to = WriteTo {
            place: PlaceRef {
                account: at.account.clone(),
                id: at.place.clone(),
            },
            reply_to: Some(at.id.clone()),
        };
        self.change(self.message.get(), |held| held.to = Some(to));
        self.focus.update(|n| *n += 1);
    }

    /// ✕ on "Replying to": what is being written answers nothing. It goes
    /// on to the same place; with nothing in it yet, nowhere yet.
    pub fn stop_replying(self) {
        self.change(self.message.get(), |held| {
            if held.is_empty() && held.draft.is_none() {
                held.to = None;
            } else if let Some(to) = &mut held.to {
                to.reply_to = None;
            }
        });
    }

    /// Whether `to` is a reply the person chose with ↩, which stays when
    /// the text is emptied: not where the composer posts anyway (a
    /// thread's, which answers what it begins with).
    pub(crate) fn chose_reply(self, to: &WriteTo) -> bool {
        to.reply_to.is_some() && self.to.with(|default| default.as_ref() != Some(to))
    }
}

#[cfg(test)]
#[path = "social_compose_reply_tests.rs"]
mod tests;
