//! The search box: showing the threads that match what it holds, and
//! going back from them to the folder. What a search loads is asked for in
//! [`State::load`](crate::state::State::load).

use rinch::batch;

use crate::state::{State, View};

impl State {
    /// Show the threads that match what the search box holds.
    pub fn run_search(self) {
        let query = self.search_draft.get();
        let refining = self.view_edit.with(|e| {
            e.as_ref()
                .is_some_and(|e| e.kind == crate::view_edit::Editing::Search)
        });
        batch(|| {
            self.selected.set(None);
            self.view.set(View::Mail);
            if refining {
                self.change_edit(|v| v.query = query.clone());
                return;
            }
            // A search from the box starts over in every account, and
            // closes the panel on whatever was being changed (kept).
            self.finish_edit();
            self.list_filter.set(String::new());
            self.search_accounts.set(Vec::new());
            self.search.set((!query.trim().is_empty()).then_some(query));
        });
    }

    /// Go back from search results to the folder.
    pub fn close_search(self) {
        let refining = self.view_edit.with(|e| {
            e.as_ref()
                .is_some_and(|e| e.kind == crate::view_edit::Editing::Search)
        });
        batch(|| {
            self.search.set(None);
            self.search_draft.set(String::new());
            self.search_accounts.set(Vec::new());
            if refining {
                self.view_edit.set(None);
            }
        });
    }
}
