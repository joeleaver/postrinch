//! Telling the notice boards what is gone, so that no error about it
//! stands or comes back (notice_board.rs): an account, agent, view or place
//! that was there and is no longer, however it was removed, and a list,
//! conversation or search left for another.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use rinch::{Effect, untracked};

use postrinch_model::{EmailAddress, ProviderThreadId};

use crate::notice_board::{Attempt, NoticeBoard};
use crate::notice_object::{Object, Thing};
use crate::social_directory::GroupAt;
use crate::state::State;

/// Tell `boards` each thing `here` had and no longer has, and each it now
/// has. `None` is not known yet (or any more): nothing is gone for that.
pub fn watch(boards: [NoticeBoard; 2], here: impl Fn() -> Option<HashSet<Thing>> + 'static) {
    let before = RefCell::new(HashSet::new());
    Effect::new(move || {
        let Some(now) = here() else {
            return;
        };
        let was = before.replace(now.clone());
        untracked(|| {
            for board in boards {
                for thing in was.difference(&now) {
                    board.gone(thing.clone());
                }
                for thing in now.difference(&was) {
                    board.here(thing.clone());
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
        let of = Object::new("").of(Thing::Search(query.clone()));
        (query, self.error.start_unasked("search", of))
    }

    /// Watch the things notices can be about. An event is gone when it is
    /// deleted here (calendar_edit.rs); mail and drafts go only with their
    /// account, and a social message once it no longer shows.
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
        watch(Box::new(move || Some(self.social.groups_here.get())));
        watch(Box::new(move || {
            let of_groups = |lists: &HashMap<GroupAt, HashSet<Thing>>| {
                lists.values().flatten().cloned().collect::<HashSet<_>>()
            };
            let invites = self.social.join.invites;
            let mut here = invites.requests_here.with(of_groups);
            here.extend(invites.invites_here.with(of_groups));
            Some(here)
        }));
        // What is on screen: the list, Social's stream, and the
        // search and conversation open.
        watch(Box::new(move || {
            let list = self.shown_view().map(|v| Thing::List(v.key));
            Some(list.into_iter().collect())
        }));
        watch(Box::new(move || {
            Some(self.shown_stream().into_iter().collect())
        }));
        watch(Box::new(move || self.shown_messages()));
        watch(Box::new(move || {
            let search = self.search.get().map(Thing::Search);
            Some(search.into_iter().collect())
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

    /// A download goes on while its conversation is left and opened again,
    /// and is not asked for twice.
    #[test]
    fn what_fails_once_its_conversation_is_open_again_is_told() {
        let boards = [NoticeBoard::new(), NoticeBoard::new()];
        let open = Signal::new("a");
        watch(boards, move || {
            Some(HashSet::from([Thing::Thread(open.get().into())]))
        });
        let download = |of: &str| {
            let object = Object::new("m").of(Thing::Thread(of.into()));
            boards[0].start_unasked("download a message", object)
        };
        let downloading = download("a");
        open.set("b");
        open.set("a");
        downloading.failed("no network");
        assert!(boards[0].shown().is_some());
        let again = download("a");
        open.set("b");
        assert!(boards[0].shown().is_none(), "left");
        again.failed("no network");
        assert!(boards[0].shown().is_none(), "and it fails once left");
    }

    /// The window's own watchers and attempts, the older search ending
    /// once another shows, or none.
    #[test]
    fn an_older_search_failing_late_tells_nothing() {
        let state = State::with(crate::appearance::Settings::default());
        state.watch_gone();
        let search = |query: &str| {
            state.search.set(Some(query.into()));
            state.searching(query.into()).1
        };
        let older = search("a");
        let newer = search("b");
        older.failed("a went wrong");
        assert!(state.error.shown().is_none(), "another search shows");
        newer.failed("b went wrong");
        let told = state.error.shown().expect("the search on screen");
        assert_eq!(told.text, "b went wrong");
        let last = search("c");
        assert!(state.error.shown().is_none(), "b is left");
        state.search.set(None);
        last.failed("c went wrong");
        assert!(state.error.shown().is_none(), "no search shows");
    }

    #[test]
    fn one_searchs_error_is_not_told_over_another() {
        let boards = [NoticeBoard::new(), NoticeBoard::new()];
        let search = Signal::new(Some("a".to_owned()));
        watch(boards, move || {
            Some(search.get().map(Thing::Search).into_iter().collect())
        });
        let object = |query: &str| Object::new("").of(Thing::Search(query.into()));
        boards[0].start_unasked("search", object("a")).failed("no");
        search.set(Some("b".into()));
        assert!(boards[0].shown().is_none());
        boards[0].start_unasked("search", object("b")).failed("no");
        search.set(None);
        assert!(boards[0].shown().is_none());
    }
}
