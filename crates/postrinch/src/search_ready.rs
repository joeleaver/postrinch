//! Search while the full-text index is being built (the store's
//! search_ready.rs): after an upgrade of the database that rebuilds it,
//! a search by words cannot be answered for a minute or two, while every
//! other list loads as before. The window says search is getting ready,
//! with how far it has come, in place of the results or the list, and
//! loads what is shown again once it is done. If the build fails, it says
//! so in the same place, and that the next start tries again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postrinch_commands::{Commands, SearchState};

use crate::state::State;

/// How often the build's progress is read while it runs: in memory, no
/// work for the store.
const EVERY: Duration = Duration::from_secs(1);

/// Whether a watcher is running, so one starts at a time.
static WATCHING: AtomicBool = AtomicBool::new(false);

/// What the window says in place of what a search by words would show:
/// nothing once search is ready.
pub fn wait_line(search: &SearchState) -> String {
    match search {
        SearchState::Ready => String::new(),
        SearchState::Building(progress) if progress.total == 0 => {
            "Search is getting ready. Mail found by words shows when it is done.".to_owned()
        }
        SearchState::Building(progress) => format!(
            "Search is getting ready: {}% indexed. Mail found by words shows when it is done.",
            progress.percent()
        ),
        SearchState::Failed => "Search by words is unavailable: building its index failed. \
             Postrinch builds it again the next time it starts."
            .to_owned(),
    }
}

/// Follow the build while there is one, from the start: `state.search_ready`
/// says how far it has come, and once it is done, or has failed, what is
/// shown loads again.
pub fn watch(commands: &Commands, state: State) {
    let now = commands.search_state();
    state.search_ready.send(now);
    follow(commands, state, now);
}

/// [`watch`], after a search found the index not ready: if the build ended
/// between that answer and this look, nothing would follow it to load
/// what is shown again, and the window would wait with no end; so it
/// loads again now, as the watcher would have.
pub fn watch_after_not_ready(commands: &Commands, state: State) {
    let now = commands.search_state();
    if !look(state, now) {
        return;
    }
    follow(commands, state, now);
}

/// Start the watcher if the build `now` is still going and none runs.
fn follow(commands: &Commands, state: State, now: SearchState) {
    if !matches!(now, SearchState::Building(_)) || WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let commands = commands.clone();
    let started = std::thread::Builder::new()
        .name("search-ready".into())
        .spawn(move || {
            while look(state, commands.search_state()) {
                std::thread::sleep(EVERY);
            }
            WATCHING.store(false, Ordering::Release);
        });
    if let Err(e) = started {
        WATCHING.store(false, Ordering::Release);
        tracing::error!("cannot follow the search index's build: {e}");
    }
}

/// One look at the build, from the watcher, which runs while it does:
/// show how far it has come and keep following it, or, once it has ended
/// (done, or failed: not tried again until the next start), load what is
/// shown again, to show what was found or why nothing can be, and stop.
fn look(state: State, now: SearchState) -> bool {
    state.search_ready.send(now);
    if matches!(now, SearchState::Building(_)) {
        return true;
    }
    state.revision.update_send(|n| *n += 1);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_commands::IndexProgress;

    #[test]
    fn says_how_far_it_has_come_or_that_it_failed() {
        let progress = IndexProgress {
            indexed: 41,
            total: 100,
        };
        assert_eq!(
            wait_line(&SearchState::Building(progress)),
            "Search is getting ready: 41% indexed. Mail found by words shows when it is done."
        );
        let counting = IndexProgress {
            indexed: 0,
            total: 0,
        };
        assert!(
            wait_line(&SearchState::Building(counting)).starts_with("Search is getting ready. ")
        );
        assert_eq!(
            wait_line(&SearchState::Failed),
            "Search by words is unavailable: building its index failed. \
             Postrinch builds it again the next time it starts."
        );
        assert_eq!(wait_line(&SearchState::Ready), "");
    }

    #[test]
    fn following_stops_when_the_build_ends_and_loads_again() {
        let building = SearchState::Building(IndexProgress {
            indexed: 41,
            total: 100,
        });
        for end in [SearchState::Failed, SearchState::Ready] {
            let state = State::new();
            let revision = state.revision.get();
            assert!(look(state, building));
            assert_eq!(state.search_ready.get(), building);
            assert_eq!(state.revision.get(), revision);
            // Ended: no more looks, the end shown, what is shown loaded
            // again to say it.
            assert!(!look(state, end));
            assert_eq!(state.search_ready.get(), end);
            assert_eq!(state.revision.get(), revision + 1);
        }
    }

    #[test]
    fn a_build_over_before_it_is_followed_loads_again() {
        // A search found the index not ready, and the build had ended by
        // the time it was followed (a new store's is never building): what
        // is shown loads again, or the window would wait with no end.
        let dir = tempfile::tempdir().unwrap();
        let commands = Commands::new(postrinch_store::Store::open(dir.path()).unwrap());
        let state = State::new();
        let revision = state.revision.get();
        watch_after_not_ready(&commands, state);
        assert_eq!(state.search_ready.get(), SearchState::Ready);
        assert_eq!(state.revision.get(), revision + 1);
        // At start, nothing was waiting: nothing loads twice.
        watch(&commands, state);
        assert_eq!(state.revision.get(), revision + 1);
    }
}
