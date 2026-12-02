//! Writing mail from the window: what the Write button, Reply, Reply all,
//! Forward and Edit draft open, and what Send, Keep as draft and Discard
//! do. The command layer builds and queues drafts; sync's sender delivers
//! them (see `postrinch-commands`' writing.rs).

use postrinch_commands::{Commands, Queued, Start, Thread};
use postrinch_model::{Draft, EmailAddress, Message, ProviderMessageId, ProviderThreadId};

use rinch::prelude::*;
use rinch::untracked;

use crate::actions::{commands, sync};
use crate::notice_object::{Object, Thing};
use crate::state::State;
use crate::ui::compose::Form;

/// The draft the compose dialog has open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compose {
    pub draft: Draft,
    /// The agent's proposal it came from, settled when the person acts.
    pub proposal: Option<u64>,
    pub title: String,
    /// Counts openings, so each starts the dialog fresh.
    pub opening: u64,
}

/// What the compose dialog holds beyond the draft it opened on.
#[derive(Clone, Copy)]
pub struct Composer {
    /// The open form's fields, as the person has them; `None` once the
    /// form is gone. It names its opening, as the form of the message
    /// opened next can mount before this one's leaves.
    pub form: Signal<Option<Form>>,
    /// A message asked to open while the one open has changes. The close
    /// question opens it once that one is discarded or kept; Keep writing,
    /// or the open message closing any other way, drops it.
    pub waiting: Signal<Option<Compose>>,
    /// Openings so far, so that each opening has a number of its own.
    openings: Signal<u64>,
}

impl Default for Composer {
    fn default() -> Self {
        Self {
            form: Signal::new(None),
            waiting: Signal::new(None),
            openings: Signal::new(0),
        }
    }
}

/// Starting to write: what its notices are about, with [`object_of`].
const WRITE: &str = "write a message";

/// What `start` writes: new mail, or an answer to one message.
fn object_of(start: &Start, answered: Option<(&EmailAddress, &ProviderMessageId)>) -> Object {
    match answered {
        Some((account, id)) => {
            Object::new(format!("{start:?} {account} {}", id.0)).of(Thing::account(account))
        }
        None => Object::new(format!("{start:?}")),
    }
}

impl State {
    /// Open the compose dialog on `draft`. A message open with changes is
    /// not replaced: it stays, and the dialog asks what to do with it,
    /// `draft` waiting to open after it.
    pub(crate) fn compose(self, draft: Draft, proposal: Option<u64>, title: String) {
        let next = Compose {
            draft,
            proposal,
            title,
            opening: 0,
        };
        if self.composed_changed() {
            self.composer.waiting.set(Some(next));
        } else {
            self.open_compose(next);
        }
    }

    fn open_compose(self, mut next: Compose) {
        next.opening = untracked(|| self.composer.openings.get()) + 1;
        self.composer.openings.set(next.opening);
        self.compose_error.set(None);
        self.composing.set(Some(next));
    }

    /// Whether the message open differs from what it opened with, so that
    /// closing or replacing it would lose something.
    pub fn composed_changed(self) -> bool {
        untracked(|| {
            let Some(opening) = self.composing.with(|c| c.as_ref().map(|c| c.opening)) else {
                return false;
            };
            self.composer.form.with(|f| {
                f.as_ref()
                    .is_some_and(|f| f.opening == opening && f.changed())
            })
        })
    }

    /// The message waiting to open, taken before the one open is
    /// discarded or kept, which drops it.
    pub fn take_waiting(self) -> Option<Compose> {
        let next = untracked(|| self.composer.waiting.get());
        self.composer.waiting.set(None);
        next
    }

    /// Open `next`, taken by [`Self::take_waiting`], once the message
    /// before it is closed. If that one is still open (keeping it failed,
    /// and the dialog says why), `next` is dropped: it is opened again as
    /// it was.
    pub fn open_waiting(self, next: Option<Compose>) {
        if let Some(next) = next
            && untracked(|| self.composing.with(Option::is_none))
        {
            self.open_compose(next);
        }
    }

    /// Keep writing the message open; the one waiting is not opened.
    pub fn keep_writing(self) {
        self.composer.waiting.set(None);
    }

    /// Write: new mail, or an answer to the open conversation's latest
    /// message.
    pub fn write(self, start: Start) {
        self.answer(start, self.open_message_id().as_ref());
    }

    /// Write new mail, or answer `message` in the open conversation (its
    /// latest downloaded message when `None`).
    pub fn answer(self, start: Start, message: Option<&ProviderMessageId>) {
        let Some(commands) = commands() else {
            return;
        };
        match (&start, self.thread.get()) {
            (Start::New, _) => match self.writing_account() {
                Some(account) => self.start_draft(&commands, &account, None, start),
                None => {
                    let attempt = self.error.start(WRITE, object_of(&start, None));
                    attempt.failed("Add an account to write from.");
                }
            },
            (_, Some(thread)) => self.answer_in(&commands, start, &thread, message),
            (_, None) => {}
        }
    }

    /// Answer a row of the list, open or not: its one message when mail is
    /// listed a message at a time, else its conversation's latest.
    pub fn answer_row(self, start: Start, row: &crate::ui::list::RowId) {
        let Some(commands) = commands() else {
            return;
        };
        let reading = self.error.start(
            "read what is answered",
            Object::new(format!("{} {}", row.0, row.1.0)).of(Thing::account(&row.0)),
        );
        if let Some(Some(thread)) = reading.ended(commands.read_thread(&row.0, &row.1)) {
            self.answer_in(&commands, start, &thread, row.2.as_ref());
        }
    }

    /// Answer `message` of `thread`, or its latest downloaded message.
    fn answer_in(
        self,
        commands: &Commands,
        start: Start,
        thread: &Thread,
        message: Option<&ProviderMessageId>,
    ) {
        let chosen = match message {
            Some(id) => thread.messages.iter().find(|m| &m.id == id),
            None => thread
                .messages
                .iter()
                .rev()
                .find(|m| m.downloaded)
                .or(thread.messages.last()),
        };
        let Some(chosen) = chosen else {
            return;
        };
        let answering = (&thread.summary.id, &chosen.id);
        self.start_draft(commands, &thread.summary.account, Some(answering), start);
    }

    fn start_draft(
        self,
        commands: &Commands,
        account: &EmailAddress,
        answering: Option<(&ProviderThreadId, &ProviderMessageId)>,
        start: Start,
    ) {
        let answered = answering.map(|(_, message)| (account, message));
        let attempt = self.error.start(WRITE, object_of(&start, answered));
        let started = commands.start_draft(account, answering, &start);
        if let Some(draft) = attempt.ended(started) {
            let title = match start {
                Start::New => "New message".to_owned(),
                Start::Reply => format!("Reply: {}", topic(&draft)),
                Start::ReplyAll => format!("Reply to all: {}", topic(&draft)),
                Start::Forward => format!("Forward: {}", topic(&draft)),
            };
            self.compose(draft, None, title);
        }
    }

    /// Carry on writing one of the provider's drafts.
    pub fn edit_draft(self, message: &Message) {
        let Some(commands) = commands() else {
            return;
        };
        let attempt = self.error.start(
            "edit a draft",
            Object::new(format!("{} {}", message.account, message.id.0))
                .of(Thing::account(&message.account)),
        );
        if let Some(draft) = attempt.ended(commands.edit_draft(&message.account, message)) {
            self.compose(draft, None, "Draft".to_owned());
        }
    }

    /// Open an agent's proposal for the person to check and send.
    pub fn open_proposal(self, queued: &Queued) {
        let agent = queued
            .draft
            .proposal
            .as_ref()
            .map_or_else(|| "An agent".to_owned(), |p| p.agent.clone());
        let title = format!("{agent} wrote this and wants to send it");
        self.compose(queued.draft.clone(), Some(queued.id), title);
    }

    /// Send what the dialog holds.
    pub fn send_composed(self, draft: Draft) {
        self.finish(|c, proposal| c.send_draft(&draft, proposal));
    }

    /// Keep what the dialog holds as a draft with the provider.
    pub fn keep_composed(self, draft: Draft) {
        self.finish(|c, proposal| c.keep_draft(&draft, proposal));
    }

    /// Close the dialog on what it opened with, nothing written: an
    /// agent's proposal stays in Outgoing, to be opened again.
    pub fn close_composed(self) {
        self.closed();
    }

    /// The message closes, and nothing waits on it any more.
    fn closed(self) {
        self.composer.waiting.set(None);
        self.composing.set(None);
    }

    /// Throw away what the dialog holds, which only its Discard does; an
    /// agent's proposal goes too.
    pub fn discard_composed(self) {
        if let Some(proposal) = self.composing.get().and_then(|c| c.proposal)
            && let Some(commands) = commands()
            && let Err(e) = commands.discard_proposal(proposal)
        {
            tracing::warn!("discarding a proposal: {e}");
        }
        self.closed();
        self.revision.update(|n| *n += 1);
    }

    fn finish(
        self,
        act: impl FnOnce(
            &postrinch_commands::Commands,
            Option<u64>,
        ) -> postrinch_commands::CommandResult<()>,
    ) {
        let Some(commands) = commands() else {
            return;
        };
        let proposal = self.composing.get().and_then(|c| c.proposal);
        // Its failure is the dialog's to say.
        let attempt = self.error.start("send or keep what is written", "");
        match act(&commands, proposal) {
            Ok(()) => {
                self.closed();
                self.revision.update(|n| *n += 1);
                match sync() {
                    Some(sync) => {
                        sync.send.notify_one();
                        attempt.done();
                    }
                    None => attempt.said("Saved here; it goes when sync is on."),
                }
            }
            Err(e) => self.compose_error.set(Some(e.to_string())),
        }
    }

    /// The account new mail goes from: the one being looked at, else the
    /// first.
    fn writing_account(self) -> Option<postrinch_model::EmailAddress> {
        if let Some(account) = self.shown_account() {
            return Some(account);
        }
        self.sidebar.with(|s| {
            s.as_ref()
                .and_then(|s| s.accounts.first().map(|a| a.account.address.clone()))
        })
    }
}

fn topic(draft: &Draft) -> String {
    let subject = draft.subject.trim();
    subject
        .strip_prefix("Re: ")
        .or_else(|| subject.strip_prefix("Fwd: "))
        .unwrap_or(subject)
        .to_owned()
}
