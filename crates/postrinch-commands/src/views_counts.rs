//! The sidebar's counts: how many conversations each view has, and how
//! many with unread mail. While search by words is not ready (the store's
//! search_ready.rs), a view that searches by words cannot be counted, nor
//! Everything else when another view does (it leaves out what they show):
//! those are left out and named, and the others are counted as usual.

use postrinch_model::{SavedView, ViewCount};
use postrinch_store::{SearchState, StoreError, ThreadEntry};

use crate::views::Found;
use crate::{CommandResult, Commands, ViewTally};

/// The views counted, and those that could not be yet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewCounts {
    pub tallies: Vec<ViewTally>,
    /// Views left out because search by words is not ready; `None` when
    /// none was.
    pub uncounted: Option<Uncounted>,
}

/// Views not counted yet, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncounted {
    /// Their keys, in the order asked.
    pub views: Vec<String>,
    /// How search by words stood: being built, or failed to build.
    pub search: SearchState,
}

impl Uncounted {
    /// Why they are not counted, in the words a search by words fails with.
    pub fn reason(&self) -> String {
        match self.search {
            SearchState::Building(progress) => StoreError::SearchNotReady(progress).to_string(),
            // Never Ready: a view is left out only while search is not.
            SearchState::Failed | SearchState::Ready => StoreError::SearchFailed.to_string(),
        }
    }
}

impl Commands {
    /// What the sidebar needs to know of each view: how many
    /// conversations are in it and how many have unread mail. Views that
    /// count nothing and show while empty are left out. So is a view that
    /// cannot be counted until search by words is ready, and
    /// [`ViewCounts::uncounted`] names it. A search several views share
    /// (Everything else reads them all) is run once.
    pub fn view_counts(&self, views: &[SavedView]) -> CommandResult<ViewCounts> {
        let mut found = Found::new();
        tally(views, |view| self.view_threads(view, &mut found))
    }
}

/// [`Commands::view_counts`], with `threads` giving every conversation a
/// view shows.
fn tally(
    views: &[SavedView],
    mut threads: impl FnMut(&SavedView) -> CommandResult<Vec<ThreadEntry>>,
) -> CommandResult<ViewCounts> {
    let mut counts = ViewCounts::default();
    for view in views {
        if view.count == ViewCount::None && !view.hide_when_empty {
            continue;
        }
        let threads = match threads(view) {
            Ok(threads) => threads,
            Err(e) => {
                let Some(search) = e.search_unavailable() else {
                    return Err(e);
                };
                let uncounted = counts.uncounted.get_or_insert_with(|| Uncounted {
                    views: Vec::new(),
                    search,
                });
                uncounted.views.push(view.key.clone());
                uncounted.search = search;
                continue;
            }
        };
        counts.tallies.push(ViewTally {
            key: view.key.clone(),
            all: threads.len(),
            unread: threads.iter().filter(|t| t.unread).count(),
        });
    }
    Ok(counts)
}

#[cfg(test)]
#[path = "views_counts_tests.rs"]
mod tests;
