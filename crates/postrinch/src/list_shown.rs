//! What the loader's answer for a list does to the window: its rows, or,
//! for a list whose search has words while search by words is not ready,
//! the note saying so in their place (search_ready.rs). An answer for a
//! list the person has since left changes nothing they see.

use postrinch_commands::{CommandResult, Commands, SearchState, ThreadPage};

use crate::notice_board::Attempt;
use crate::recent::{self, ListKey};
use crate::state::State;

/// Show the list `key`'s answer, `page`, loaded from `loading`, with every
/// action numbered up to `as_of` in it.
pub fn show(
    commands: &Commands,
    state: State,
    key: ListKey,
    page: CommandResult<ThreadPage>,
    loading: Attempt,
    as_of: u64,
) {
    let page = match page {
        // A list by words waits for the index: not a failure, and not the
        // rows of the list shown before.
        Err(e) if let Some(search) = e.search_unavailable() => {
            loading.done();
            if recent::wanted(&key) {
                match search {
                    SearchState::Building(_) => {
                        crate::search_ready::watch_after_not_ready(commands, state)
                    }
                    // Failed: said in the same place, and not followed.
                    _ => state.search_ready.send(search),
                }
                state.list_waits.send(true);
                state.page.send(None);
            }
            return;
        }
        page => loading.ended(page),
    };
    let Some(page) = page else {
        if recent::wanted(&key) {
            state.list_waits.send(false);
        }
        return;
    };
    // Not a list the person has since left.
    if recent::loaded(key, &page) {
        state.list_waits.send(false);
        state.page.send(Some(page));
        state
            .pending
            .update_send(move |p| p.retain(|c| c.number > as_of));
    }
}

#[cfg(test)]
#[path = "list_shown_tests.rs"]
mod tests;
