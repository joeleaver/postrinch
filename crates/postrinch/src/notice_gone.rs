//! Telling the notice boards what is gone, so that no error about it
//! stands or comes back (notice_board.rs): an account, agent, view, place
//! or such that was there and is no longer, however it was removed, and a
//! list, conversation or search left for another.

use std::cell::RefCell;
use std::collections::HashSet;

use rinch::{Effect, untracked};

use postrinch_model::{EmailAddress, ProviderThreadId};

use crate::notice_board::{Attempt, NoticeBoard};
use crate::notice_object::{Object, Thing};
use crate::state::State;

/// Tell `boards` each thing `here` had and no longer has. `None` is not
/// known yet (or any more): nothing is gone for that.
pub fn watch(boards: [NoticeBoard; 2], here: impl Fn() -> Option<HashSet<Thing>> + 'static) {
    let before = RefCell::new(HashSet::new());
    Effect::new(move || {
        let Some(now) = here() else {
            return;
        };
        let was = before.replace(now.clone());
        untracked(|| {
            for thing in was.difference(&now) {
                for board in boards {
                    board.gone(thing.clone());
                }
            }
        });
    });
}

impl State {
    /// A conversation about to load, and the attempt at loading it: leaving
    /// it before it loads tells nothing of it.
    pub fn opening(
        self,
        account: EmailAddress,
        thread: ProviderThreadId,
    ) -> (EmailAddress, ProviderThreadId, Attempt) {
        let of =
            Object::new(format!("{account} {}", thread.0)).of(Thing::thread(&account, &thread));
        let attempt = self.error.start_unasked("open a conversation", of);
        (account, thread, attempt)
    }

    /// A search about to run, and the attempt at it, as with `opening`.
    pub fn searching(self, query: String) -> (String, Attempt) {
        let of = Object::new("").of(Thing::Search);
        (query, self.error.start_unasked("search", of))
    }

    /// Watch everything notices can be about, except what an action takes
    /// away itself and says so (an event).
    pub fn watch_gone(self) {
        let watch = |here: Box<dyn Fn() -> Option<HashSet<Thing>>>| {
            watch([self.error, self.notice], here);
        };
        watch(Box::new(move || {
            self.sidebar.with(|sidebar| {
                let accounts = &sidebar.as_ref()?.accounts;
                let here = accounts.iter().map(|a| Thing::account(&a.account.address));
                Some(here.collect())
            })
        }));
        watch(Box::new(move || {
            self.views.with(|views| {
                let here = views.iter().map(|e| Thing::View(e.view.key.clone()));
                Some(here.collect())
            })
        }));
        watch(Box::new(move || {
            self.agent_list.with(|agents| {
                let here = agents.iter().map(|a| Thing::Agent(a.id.clone()));
                Some(here.collect())
            })
        }));
        watch(Box::new(move || {
            self.social.accounts.list.with(|rows| {
                let here = rows.iter().map(|r| Thing::social_account(&r.info.actor));
                Some(here.collect())
            })
        }));
        watch(Box::new(move || {
            self.social.views.with(|views| {
                let here = views.iter().map(|e| Thing::SocialView(e.view.id.clone()));
                Some(here.collect())
            })
        }));
        watch(Box::new(move || Some(self.social.here.get())));
        // What is on screen: the list and the search and conversation open.
        watch(Box::new(move || {
            let list = self.shown_view().map(|v| Thing::List(v.key));
            Some(list.into_iter().collect())
        }));
        watch(Box::new(move || {
            let searching = self.search.with(Option::is_some);
            Some(searching.then_some(Thing::Search).into_iter().collect())
        }));
        watch(Box::new(move || {
            let open = self.selected.get();
            let thread = open.map(|(account, thread, _)| Thing::thread(&account, &thread));
            Some(thread.into_iter().collect())
        }));
    }
}

#[cfg(test)]
mod tests {
    use rinch::prelude::*;

    use super::*;

    #[test]
    fn what_is_no_longer_there_takes_its_errors_with_it() {
        let boards = [NoticeBoard::new(), NoticeBoard::new()];
        let here: Signal<Option<Vec<&str>>> = Signal::new(None);
        watch(boards, move || {
            let here = here.get()?;
            Some(here.iter().map(|v| Thing::View((*v).into())).collect())
        });
        let fail = |board: NoticeBoard, view: &str| {
            let object = Object::new(view).of(Thing::View(view.into()));
            board.start("order a view", object).failed(view);
        };
        here.set(Some(vec!["a", "b"]));
        fail(boards[0], "a");
        fail(boards[1], "b");
        here.set(None);
        assert!(boards[0].shown().is_some(), "not known is not gone");
        here.set(Some(vec!["b", "c"]));
        assert!(boards[0].shown().is_none());
        assert!(boards[1].shown().is_some(), "still there");
        here.set(Some(Vec::new()));
        assert!(boards[1].shown().is_none());
    }
}
