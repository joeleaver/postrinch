//! Search while the full-text index is being built (the store's
//! search_ready.rs): after an upgrade of the database that rebuilds it,
//! a search by words cannot be answered for a minute or two, while every
//! other list loads as before. The window says search is getting ready,
//! with how far it has come, in place of the results or the list, and
//! loads what is shown again once it is done.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postrinch_commands::{Commands, IndexProgress};

use crate::state::State;

/// How often the build's progress is read while it runs: in memory, no
/// work for the store.
const EVERY: Duration = Duration::from_secs(1);

/// Whether a watcher is running, so one starts at a time.
static WATCHING: AtomicBool = AtomicBool::new(false);

/// What the window says in place of what a search by words would show.
pub fn ready_line(progress: &IndexProgress) -> String {
    match progress.total {
        0 => "Search is getting ready. Mail found by words shows when it is done.".to_owned(),
        _ => format!(
            "Search is getting ready: {}% indexed. Mail found by words shows when it is done.",
            progress.percent()
        ),
    }
}

/// Follow the build while there is one: `state.search_ready` says how far
/// it has come, and once it is done, what is shown loads again. Called at
/// start, and whenever a search finds the index not ready.
pub fn watch(commands: &Commands, state: State) {
    let Some(progress) = commands.search_progress() else {
        return;
    };
    state.search_ready.send(Some(progress));
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let commands = commands.clone();
    let started = std::thread::Builder::new()
        .name("search-ready".into())
        .spawn(move || {
            while let Some(progress) = commands.search_progress() {
                state.search_ready.send(Some(progress));
                std::thread::sleep(EVERY);
            }
            WATCHING.store(false, Ordering::Release);
            state.search_ready.send(None);
            state.revision.update_send(|n| *n += 1);
        });
    if let Err(e) = started {
        WATCHING.store(false, Ordering::Release);
        tracing::error!("cannot follow the search index's build: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_far_it_has_come() {
        let progress = IndexProgress {
            indexed: 41,
            total: 100,
        };
        assert_eq!(
            ready_line(&progress),
            "Search is getting ready: 41% indexed. Mail found by words shows when it is done."
        );
        let counting = IndexProgress {
            indexed: 0,
            total: 0,
        };
        assert!(ready_line(&counting).starts_with("Search is getting ready. "));
    }
}
