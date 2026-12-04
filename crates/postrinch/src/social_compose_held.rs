//! What a composer keeps for elsewhere: each view's tab, and each thread,
//! has its own half-written message, so one never goes to another place
//! than it was written for, and what was being written comes back after
//! editing a sent message. Each message has a number of its own, so what
//! comes in late for one (a file read, a picture pasted) finds it wherever
//! it is now, or finds it gone.

use rinch::prelude::*;

use postrinch_store::{DraftMedia, PlaceRef};

use crate::social_compose::{Composer, Editing, TrayItem, WriteTo};
use crate::social_stream::MessageAt;

/// What a stream's composer writes for: the view's tab `tab`, or the view
/// alone with no tab chosen.
pub fn tab_key(view: &str, tab: Option<&PlaceRef>) -> String {
    match tab {
        Some(tab) => format!("{view}|{}|{}", tab.account, tab.id),
        None => view.to_owned(),
    }
}

/// What a thread's composer writes for: the message the thread answers,
/// whether the thread beside the stream or the reader shows it.
pub fn thread_key(at: &MessageAt) -> String {
    format!("{}|{}|{}", at.account, at.place, at.id)
}

/// A message being written: what the composer's signals hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Held {
    /// The message's number in its composer, no other message's.
    pub message: u64,
    pub text: String,
    pub tray: Vec<TrayItem>,
    /// Where it goes: set once there is something in it, so it is sent
    /// there whatever the composer would post to by then.
    pub to: Option<WriteTo>,
    /// The draft it is kept as.
    pub draft: Option<String>,
    pub editing: Option<Editing>,
    /// What was being written before ✎, to come back to.
    pub before: Option<Box<Held>>,
    /// How many files are being read or pasted for it.
    pub joining: usize,
    /// Send was pressed while some were: it goes once they are in.
    pub send: bool,
    pub error: Option<String>,
}

impl Held {
    /// Whether there is nothing in it worth keeping, nor on its way in.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tray.is_empty() && self.editing.is_none() && self.joining == 0
    }

    /// Whether `media` is in its tray.
    pub fn has(&self, media: &DraftMedia) -> bool {
        self.tray.iter().any(|i| i.media == *media)
    }

    /// The account it is written from, once known.
    pub fn account(&self) -> Option<&str> {
        match &self.editing {
            Some(editing) => Some(&editing.at.account),
            None => self.to.as_ref().map(|to| to.place.account.as_str()),
        }
    }

    /// Whether the draft `id` is being written in it.
    fn writes(&self, id: &str) -> bool {
        self.draft.as_deref() == Some(id) || self.before.as_ref().is_some_and(|b| b.writes(id))
    }

    /// The number of the message the draft `id` is written in: this one,
    /// or the one behind ✎.
    fn writing_message(&self, id: &str) -> Option<u64> {
        if self.draft.as_deref() == Some(id) {
            return Some(self.message);
        }
        self.before.as_ref().and_then(|b| b.writing_message(id))
    }

    /// The message numbered `message`: this one, or the one behind ✎.
    fn find(&self, message: u64) -> Option<&Held> {
        if self.message == message {
            return Some(self);
        }
        self.before.as_ref().and_then(|b| b.find(message))
    }

    fn find_mut(&mut self, message: u64) -> Option<&mut Held> {
        if self.message == message {
            return Some(self);
        }
        self.before.as_mut().and_then(|b| b.find_mut(message))
    }

    /// This without what is written as `actor`: a message of another
    /// account behind it comes back; `None` when that leaves nothing.
    fn without_account(mut self, actor: &str) -> Option<Held> {
        let before = self.before.take().and_then(|b| b.without_account(actor));
        if self
            .account()
            .is_some_and(|a| a.eq_ignore_ascii_case(actor))
        {
            return before;
        }
        self.before = before.map(Box::new);
        Some(self)
    }

    /// This without the message numbered `message`: what was behind it, or
    /// `None` when that leaves nothing.
    fn without(mut self, message: u64) -> Option<Held> {
        if self.message == message {
            return self.before.map(|b| *b);
        }
        self.before = self.before.and_then(|b| b.without(message)).map(Box::new);
        Some(self)
    }
}

impl Composer {
    /// Write for `key` (a view's tab, or a thread) from now on: what was
    /// being written for the last one is kept, and what was being written
    /// for this one comes back.
    pub fn write_for(self, key: &str) {
        let last = self.key.get();
        if last == key {
            return;
        }
        // Its text too, typed since it was last saved.
        self.keep_draft(self.message.get());
        batch(|| {
            let now = self.held();
            let next = self
                .elsewhere
                .with(|e| e.get(key).cloned())
                .unwrap_or_else(|| self.fresh());
            self.elsewhere.update(|e| {
                e.remove(key);
                if !now.is_empty() {
                    e.insert(last, now);
                }
            });
            self.key.set(key.to_owned());
            self.put(next);
        });
    }

    /// Write for `key`, where the next message goes `to`; a draft kept for
    /// there comes back.
    pub fn writes(self, key: &str, to: Option<WriteTo>) {
        batch(|| {
            self.write_for(key);
            set(self.to, to.clone());
            if let Some(to) = &to {
                self.resume(to);
            }
        });
    }

    /// A message with nothing in it yet.
    pub(crate) fn fresh(self) -> Held {
        Held {
            message: self.number(),
            ..Held::default()
        }
    }

    /// What comes of work done elsewhere (a file read, a timer), for the
    /// window's thread: `done` with its answer while the composer is still
    /// there, nothing once it has gone or on a thread that isn't its own.
    pub(crate) fn when_here<T>(self, done: impl FnOnce(T)) -> impl FnOnce(T) {
        move |answer| {
            if self.message.is_alive() {
                done(answer);
            }
        }
    }

    /// What is being written.
    pub fn held(self) -> Held {
        Held {
            message: self.message.get(),
            text: self.text.get(),
            tray: self.tray.get(),
            to: self.place.get(),
            draft: self.draft.get(),
            editing: self.editing.get(),
            before: self.before.get(),
            joining: self.joining.get(),
            send: self.send.get(),
            error: self.error.get(),
        }
    }

    /// The message numbered `message`; `None` once it is sent or let go.
    pub fn held_of(self, message: u64) -> Option<Held> {
        self.held().find(message).cloned().or_else(|| {
            self.elsewhere
                .with(|e| e.values().find_map(|h| h.find(message)).cloned())
        })
    }

    /// What the message numbered `message` is written for: a view's tab or
    /// a thread.
    pub fn key_of(self, message: u64) -> Option<String> {
        if self.held().find(message).is_some() {
            return Some(self.key.get());
        }
        self.elsewhere.with(|e| {
            e.iter()
                .find(|(_, h)| h.find(message).is_some())
                .map(|(key, _)| key.clone())
        })
    }

    /// Change the message numbered `message`, wherever it is now. Returns
    /// whether there is one.
    pub(crate) fn change(self, message: u64, change: impl FnOnce(&mut Held)) -> bool {
        let mut now = self.held();
        if let Some(held) = now.find_mut(message) {
            change(held);
            self.put(now);
            return true;
        }
        let mut found = false;
        self.elsewhere.update(|e| {
            if let Some(held) = e.values_mut().find_map(|h| h.find_mut(message)) {
                change(held);
                found = true;
            }
        });
        found
    }

    /// Done with the message numbered `message`: what was being written
    /// before editing comes back, else it is empty for the next.
    pub fn done(self, message: u64) {
        let key = self.key_of(message);
        self.let_go(message);
        if let Some(key) = key {
            self.unpark(&key);
        }
    }

    /// [`Composer::done`]'s work, before what was parked comes back.
    fn let_go(self, message: u64) {
        let now = self.held();
        if now.find(message).is_some() {
            let next = now.without(message).unwrap_or_else(|| self.fresh());
            self.put(next);
            return;
        }
        self.elsewhere.update(|e| {
            let key = e
                .iter()
                .find(|(_, h)| h.find(message).is_some())
                .map(|(key, _)| key.clone());
            if let Some(key) = key
                && let Some(left) = e.remove(&key).and_then(|h| h.without(message))
                && !left.is_empty()
            {
                e.insert(key, left);
            }
        });
    }

    /// `actor` was removed from this computer: what was being written as
    /// it goes, wherever it was kept, with its files' uploads and the drafts
    /// looked for; nothing more is posted as it. Its drafts went with it.
    pub fn forget_account(self, actor: &str) {
        let gone = |account: &str| account.eq_ignore_ascii_case(actor);
        batch(|| {
            let now = self.held();
            let kept = now.clone().without_account(actor);
            if kept.as_ref() != Some(&now) {
                self.put(kept.unwrap_or_else(|| self.fresh()));
            }
            if self.elsewhere.with(|e| {
                e.values()
                    .any(|h| h.clone().without_account(actor).as_ref() != Some(h))
            }) {
                self.elsewhere.update(|e| {
                    *e = std::mem::take(e)
                        .into_iter()
                        .filter_map(|(key, h)| Some((key, h.without_account(actor)?)))
                        .filter(|(_, h)| !h.is_empty())
                        .collect();
                });
            }
            if self
                .to
                .with(|to| to.as_ref().is_some_and(|t| gone(&t.place.account)))
            {
                // The view loads again once the account is gone, and its
                // load chooses where to post next.
                self.to.set(None);
            }
            if self
                .resumed
                .with(|r| r.iter().any(|(_, to)| gone(&to.place.account)))
            {
                self.resumed
                    .update(|r| r.retain(|(_, to)| !gone(&to.place.account)));
            }
            let due = self.due.get();
            let left: Vec<u64> = due
                .iter()
                .copied()
                .filter(|m| self.held_of(*m).is_some())
                .collect();
            if left != due {
                self.due.set(left);
            }
        });
        self.forget(|u| gone(&u.account));
    }

    /// Say `error` with the message numbered `message`, if it is still
    /// being written.
    pub(crate) fn say(self, message: u64, error: String) {
        self.change(message, |h| h.error = Some(error));
    }

    /// Whether the draft `id` is being written here, for any place.
    pub(crate) fn writing(self, id: &str) -> bool {
        self.held().writes(id) || self.elsewhere.with(|e| e.values().any(|h| h.writes(id)))
    }

    /// The number of the message the draft `id` is being written in here,
    /// for any place.
    pub(crate) fn message_writing(self, id: &str) -> Option<u64> {
        self.held().writing_message(id).or_else(|| {
            self.elsewhere
                .with(|e| e.values().find_map(|h| h.writing_message(id)))
        })
    }

    /// What is being written for `key`, here or kept for it.
    pub(crate) fn held_for(self, key: &str) -> Option<Held> {
        if self.key.with(|k| k == key) {
            return Some(self.held());
        }
        self.elsewhere.with(|e| e.get(key).cloned())
    }

    /// Write `held`.
    pub fn put(self, held: Held) {
        batch(|| {
            // The question asked on Cancel is the edit's: another message,
            // or none being edited, ends it.
            if held.message != self.message.get() || held.editing.is_none() {
                set(self.stopping, false);
            }
            set(self.message, held.message);
            set(self.text, held.text);
            set(self.tray, held.tray);
            set(self.place, held.to);
            set(self.draft, held.draft);
            set(self.editing, held.editing);
            set(self.before, held.before);
            set(self.joining, held.joining);
            set(self.send, held.send);
            set(self.error, held.error);
        });
    }

    /// Something is being put in the message numbered `message`: it goes
    /// where the composer posts now, unless it goes somewhere already or
    /// something else is being written by now.
    pub(crate) fn pin(self, message: u64) {
        if self.message.get() != message {
            return;
        }
        let to = self.to.get();
        self.change(message, |h| {
            if h.to.is_none() && h.editing.is_none() {
                h.to = to;
            }
        });
    }

    /// With nothing left in the message numbered `message`, nor a draft of
    /// it, it goes nowhere yet.
    pub(crate) fn unpin(self, message: u64) {
        self.change(message, |h| {
            // A reply chosen with ↩ stays until ✕ (social_compose_reply.rs).
            let chosen = h.to.as_ref().is_some_and(|to| self.chose_reply(to));
            if h.is_empty() && h.draft.is_none() && !chosen {
                h.to = None;
            }
        });
    }
}

/// Set `signal`, unless it is `value` already.
fn set<T: PartialEq + 'static>(signal: Signal<T>, value: T) {
    if signal.with(|now| *now != value) {
        signal.set(value);
    }
}

#[cfg(test)]
#[path = "social_compose_held_tests.rs"]
mod tests;
