//! What the person does to messages in a stream or thread (docs/ofscp.md
//! "Reading", "Writing"), through the `social/` commands: open a thread or
//! close it, scroll back for older messages, react, delete, and send or
//! edit from a composer. Each is queued in the outbox and shows at once;
//! the engine sends it.

use postrinch_commands::SocialItem;
use postrinch_store::PlaceRef;
use rinch::batch;

use crate::notice_object::Object;
use crate::social_accounts::on_engine;
use crate::social_compose::Composer;
use crate::social_engine;
use crate::social_send::{self, Sent};
use crate::social_stream::MessageAt;
use crate::social_stream_older::{Answer, Asked, Older, Step, with_page};
use crate::social_stream_shown::refused_change;
use crate::state::State;

impl State {
    /// "N replies" or ↩: open the thread `item` is in beside the stream,
    /// where an open panel stands, which closes, its changes kept.
    pub fn open_social_thread(self, item: &SocialItem) {
        self.open_social_thread_at(MessageAt::of(item));
    }

    /// Open the thread the message `at` is in beside the stream, as
    /// [`State::open_social_thread`] does.
    pub fn open_social_thread_at(self, at: MessageAt) {
        self.close_social_panel();
        batch(|| {
            self.social.stream.menu.set(None);
            self.social.reader.open.set(None);
            self.social.stream.thread.set(Some(at));
        });
    }

    /// ✕ on the thread.
    pub fn close_social_thread(self) {
        self.social.stream.thread.set(None);
    }

    /// The stream was loaded, laid out or scrolled, and is near its top or
    /// not: show more of what the store holds, or ask the provider for
    /// older messages once that runs out, when it is time to.
    ///
    /// What shows may be of what was open before, as what is open now
    /// failed to load: that is loaded again instead, once for each failure.
    pub fn go_back_social(self, near_top: bool) {
        let stream = self.social.stream;
        let limit = stream.limit.get();
        let step = stream.loaded.with(|l| {
            l.as_ref()
                .filter(|l| self.is_open_social(l))
                .map(|l| stream.older.with(|o| o.step(l, limit, near_top)))
        });
        if step.is_none() && stream.failed.get() {
            batch(|| {
                stream.failed.set(false);
                stream.again.update(|n| *n += 1);
            });
            return;
        }
        match step {
            Some(Step::ShowMore(limit)) => stream.limit.set(limit),
            Some(Step::Ask(place)) => self.ask_older_social(place),
            Some(Step::Nothing) | None => {}
        }
    }

    /// "Try again" at the stream's top.
    pub fn retry_older_social(self) {
        if let Some(place) = self.social.stream.older.with(Older::retry) {
            self.ask_older_social(place);
        }
    }

    /// "Look further back" at the top of a filtered view: one page more
    /// from the place that goes back the least far.
    pub fn look_further_social(self) {
        let stream = self.social.stream;
        let place = stream.loaded.with(|l| {
            l.as_ref()
                .filter(|l| self.is_open_social(l))
                .and_then(|l| stream.older.with(|o| o.further(l)))
        });
        if let Some(place) = place {
            self.ask_older_social(place);
        }
    }

    /// Ask `place`'s provider for the page older than what is kept.
    fn ask_older_social(self, place: PlaceRef) {
        let mut asked = None;
        self.social.stream.older.update(|o| asked = o.ask(place));
        let Some(asked) = asked else {
            return;
        };
        let PlaceRef { account, id } = asked.place.clone();
        let unasked = asked.clone();
        let started = on_engine(
            move |social| async move { social.fetch_older(&account, &id).await },
            move |answer| self.older_social_came(&asked, older_answer(answer)),
        );
        if !started {
            self.older_social_came(&unasked, Answer::Failed { retry: false });
        }
    }

    /// An ask was answered: what it brought shows, if its view still does.
    fn older_social_came(self, asked: &Asked, answer: Answer) {
        let stream = self.social.stream;
        batch(|| {
            let mut shown = false;
            stream.older.update(|o| shown = o.answered(asked, answer));
            if !shown {
                return;
            }
            if let Answer::Page { shown: new, .. } = answer {
                let shown = stream
                    .loaded
                    .with(|l| l.as_ref().map_or(0, |l| l.messages.len()));
                stream
                    .limit
                    .update(|limit| *limit = with_page(*limit, shown, new));
            }
        });
    }

    /// A reaction chip, or one chosen from ☺: add it, or take it back when
    /// it is the person's already.
    pub fn react_social(self, item: &SocialItem, key: &str) {
        self.social.stream.menu.set(None);
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let m = &item.message;
        let mine = m.reactions.iter().any(|r| r.key == key && r.mine);
        let attempt = self
            .error
            .start("react to a message", Object::social_message(m).part(key));
        match commands.react_social(&m.account, &m.place, &m.id, key, !mine) {
            Ok(_) => {
                attempt.done();
                self.queued_social(&m.account);
            }
            Err(e) => attempt.failed(e),
        }
    }

    /// ⋯ › Mark unread.
    pub fn mark_social_unread(self, item: &SocialItem) {
        self.social.stream.menu.set(None);
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let m = &item.message;
        let attempt = self
            .error
            .start("mark a message unread", Object::social_message(m));
        match commands.mark_social_unread(&m.account, &m.place, &m.id) {
            Ok(()) => {
                attempt.done();
                let at = MessageAt::of(item);
                self.social.stream.kept_unread.update(|kept| kept.push(at));
                self.queued_social(&m.account);
            }
            Err(e) => attempt.failed(e),
        }
    }

    /// ⋯ › Give up, on what its provider refused: a post goes, and an edit
    /// or a deletion leaves the message as it was.
    pub fn give_up_social(self, item: &SocialItem) {
        self.social.stream.menu.set(None);
        let (Some(id), Some(commands)) = (refused_change(item), crate::actions::commands()) else {
            return;
        };
        let m = &item.message;
        let attempt = self
            .error
            .start("give up a change", Object::social_message(m));
        match commands.give_up_social_change(&m.account, id) {
            Ok(_) => {
                attempt.done();
                self.bump_social_stream();
            }
            Err(e) => attempt.failed(e),
        }
    }

    /// ⋯ › Delete…: ask first, as a deletion can't be taken back once its
    /// provider has it.
    pub fn ask_delete_social(self, item: &SocialItem) {
        batch(|| {
            self.social.stream.menu.set(None);
            self.social.stream.deleting.set(Some(item.clone()));
        });
    }

    /// Delete, confirmed: the message, or a post not yet sent taken back.
    pub fn delete_social(self) {
        let Some(item) = self.social.stream.deleting.get() else {
            return;
        };
        self.social.stream.deleting.set(None);
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let m = &item.message;
        let attempt = self
            .error
            .start("delete a message", Object::social_message(m));
        match commands.delete_social_message(&m.account, &m.place, &m.id) {
            Ok(_) => {
                attempt.done();
                // The thread of a message taken back is gone with it.
                let open = self.social.stream.thread.get();
                if open.is_some_and(|t| t.id == m.id) {
                    self.social.stream.thread.set(None);
                }
                self.queued_social(&m.account);
            }
            Err(e) => attempt.failed(e),
        }
    }

    /// Send what is being written in a composer: it shows at once, faded
    /// until its provider has it, and the composer empties for the next.
    /// Its files upload first (Engine IV).
    pub fn send_social(self, composer: Composer) {
        self.send_social_message(composer, composer.message.get());
    }

    /// Send the message numbered `message` in `composer`, being written
    /// there or put aside.
    pub(crate) fn send_social_message(self, composer: Composer, message: u64) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        match batch(|| social_send::send(&commands, composer, message)) {
            Sent::Not | Sent::Waits => {}
            Sent::Posted { account, stream } => {
                if let Some((key, place)) = stream {
                    self.post_social_to(key, place);
                }
                self.queued_social(&account);
            }
            Sent::Edited { account } => self.queued_social(&account),
        }
    }

    /// What is written for `key` posts to `place` from now on, where the
    /// tab leaves a choice.
    pub fn post_social_to(self, key: String, place: PlaceRef) {
        self.social.stream.posting_to.update(|to| {
            to.insert(key, place);
        });
    }

    /// ✎ on the person's own message: write it again in the composer of
    /// the pane it is in; an article or memo opens in the editor.
    pub fn edit_social(self, composer: Composer, item: &SocialItem) {
        if crate::social_writer_edit::post_kind(&item.message.kind).is_some() {
            return self.edit_social_post(item);
        }
        self.social.stream.menu.set(None);
        composer.edit(item);
    }

    /// A change of `actor`'s was queued: the engine sends it now, and the
    /// window shows it.
    pub(crate) fn queued_social(self, actor: &str) {
        social_engine::nudge_outbox(actor);
        self.bump_social_stream();
    }

    /// What the stream and the counts show changed here: load them again.
    fn bump_social_stream(self) {
        self.social.changed.update(|n| *n += 1);
    }
}

/// What an ask for an older page came to, as the stream takes it.
pub(crate) fn older_answer(
    answer: Result<postrinch_social::SocialResult<postrinch_social::OlderPage>, String>,
) -> Answer {
    match answer {
        Ok(Ok(page)) => Answer::Page {
            shown: page.shown,
            more: page.more,
        },
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "older messages were not fetched");
            Answer::Failed {
                retry: e.worth_retrying(),
            }
        }
        Err(e) => {
            tracing::warn!(error = e, "older messages were not fetched");
            Answer::Failed { retry: true }
        }
    }
}

#[cfg(test)]
#[path = "social_write_tests.rs"]
mod tests;
