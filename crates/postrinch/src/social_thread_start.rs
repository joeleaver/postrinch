//! "Look further back" in a thread that begins further back than its place
//! keeps (the unkept-replies mockup, option 1): pages of the place's older
//! messages are fetched, one after another, until the message the thread
//! begins with is here, the beginning of the place's history is, or
//! [`PAGES`] pages have come with neither, or the thread is closed. Only
//! while the person asks: the start of a busy thread may be many pages
//! back.

use postrinch_store::PlaceRef;

use crate::social_accounts::on_engine;
use crate::social_stream::MessageAt;
use crate::social_stream_older::Answer;
use crate::social_write::older_answer;
use crate::state::State;

/// How many pages one press of "Look further back" fetches at most.
pub const PAGES: usize = 20;

/// Looking for where a thread begins.
#[derive(Debug, Clone, PartialEq)]
pub struct Seek {
    /// The message the thread was opened from ([`LoadedThread::at`]):
    /// what it begins with may change as pages come, this doesn't.
    ///
    /// [`LoadedThread::at`]: crate::social_stream::LoadedThread::at
    pub thread: MessageAt,
    pub state: Seeking,
    /// How many pages have come since the person asked.
    pub pages: usize,
}

/// Where looking is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seeking {
    /// A page is on its way.
    Looking,
    /// [`PAGES`] pages came without it: the person may ask again.
    NotYet,
    /// The place's provider couldn't be asked; `retry` when that is worth
    /// trying again.
    Failed { retry: bool },
    /// The whole history is here, and the message the thread began with
    /// isn't in it: gone from its provider.
    Gone,
}

/// What to do once a page has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Ask for the next page.
    Again,
    /// Stop, saying so.
    Stop(Seeking),
    /// The thread's start is here: the thread shows it.
    Found,
}

/// What to do once a page came to `answer`, with `pages` come before it,
/// and `found` whether the thread's start is now here.
pub fn step(answer: Answer, pages: usize, found: bool) -> Step {
    if found {
        return Step::Found;
    }
    match answer {
        Answer::Failed { retry } => Step::Stop(Seeking::Failed { retry }),
        Answer::Page { more: false, .. } => Step::Stop(Seeking::Gone),
        Answer::Page { .. } if pages + 1 >= PAGES => Step::Stop(Seeking::NotYet),
        Answer::Page { .. } => Step::Again,
    }
}

/// What the thread pane says while looking, or after.
pub fn seeking_line(state: Seeking) -> &'static str {
    match state {
        Seeking::Looking => "Looking further back\u{2026}",
        Seeking::NotYet => "Not found yet.",
        Seeking::Failed { .. } => "Couldn't get older messages.",
        Seeking::Gone => "Its start is no longer at its provider.",
    }
}

impl State {
    /// "Look further back" (or "Try again") in the open thread.
    pub fn seek_thread_start(self) {
        let Some((thread, place)) = self.social.stream.loaded.with(|l| {
            let t = l.as_ref()?.thread.as_ref()?;
            t.root.item.apart.then(|| {
                let place = crate::social_ui::place_ref(&t.place);
                (t.at.clone(), place)
            })
        }) else {
            return;
        };
        let looking = self.social.stream.seek.with(|s| {
            s.as_ref()
                .is_some_and(|s| s.thread == thread && s.state == Seeking::Looking)
        });
        if looking {
            return;
        }
        self.social.stream.seek.set(Some(Seek {
            thread: thread.clone(),
            state: Seeking::Looking,
            pages: 0,
        }));
        self.ask_thread_page(thread, place);
    }

    /// Fetch the page of `place` older than what is kept.
    fn ask_thread_page(self, thread: MessageAt, place: PlaceRef) {
        let PlaceRef { account, id } = place.clone();
        let asked = thread.clone();
        let started = on_engine(
            move |social| async move { social.fetch_older(&account, &id).await },
            move |answer| self.thread_page_came(asked, place, older_answer(answer)),
        );
        if !started {
            self.seek_stops(&thread, Seeking::Failed { retry: false });
        }
    }

    /// A page came while looking for where the thread opened from
    /// `thread` begins.
    pub(crate) fn thread_page_came(self, thread: MessageAt, place: PlaceRef, answer: Answer) {
        let Some(pages) = self.social.stream.seek.with(|s| {
            s.as_ref()
                .filter(|s| s.thread == thread && s.state == Seeking::Looking)
                .map(|s| s.pages)
        }) else {
            // The view changed, or another look began.
            return;
        };
        if self.social.stream.thread.get().as_ref() != Some(&thread) {
            // The thread closed, or another opened: looking ends with it.
            self.social.stream.seek.set(None);
            return;
        }
        match step(answer, pages, self.thread_start_here(&thread)) {
            Step::Again => {
                self.social.stream.seek.update(|s| {
                    if let Some(s) = s {
                        s.pages += 1;
                    }
                });
                self.ask_thread_page(thread, place);
            }
            Step::Stop(state) => self.seek_stops(&thread, state),
            Step::Found => {
                self.social.stream.seek.set(None);
                // The thread loads again from what it begins with now.
                self.social.changed.update(|n| *n += 1);
            }
        }
    }

    /// Whether the thread opened from `thread` begins with a message that
    /// answers none, or one gone from its provider, here now.
    fn thread_start_here(self, thread: &MessageAt) -> bool {
        let Some(commands) = crate::actions::commands() else {
            return false;
        };
        match commands.social_thread(&thread.account, &thread.place, &thread.id) {
            Ok(Some(t)) => !t.root.apart,
            Ok(None) => false,
            Err(e) => {
                tracing::warn!(error = %e, "the thread could not be read");
                false
            }
        }
    }

    fn seek_stops(self, thread: &MessageAt, state: Seeking) {
        self.social.stream.seek.update(|s| {
            if let Some(s) = s.as_mut().filter(|s| s.thread == *thread) {
                s.state = state;
            }
        });
    }
}

#[cfg(test)]
#[path = "social_thread_start_tests.rs"]
mod tests;
