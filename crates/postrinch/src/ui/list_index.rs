//! Where each row of the thread list is loaded, worked out once each time
//! what is loaded changes, so a row, a key or a position is found without
//! going through the whole list.

use std::collections::HashMap;
use std::sync::Arc;

use postrinch_commands::{SearchResults, ThreadPage, ThreadRow};
use postrinch_model::{EmailAddress, Timestamp};
use rinch::prelude::*;

use crate::remote_search::RemoteSearch;
use crate::state::State;
use crate::ui::list::{RowId, id_of};

/// Which list a row was loaded in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The open view's page.
    Page,
    /// The search's results, as found here.
    Found,
    /// What the servers found after them.
    Remote,
}

/// The rows loaded, in the list's order, pending actions not applied.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Loaded {
    /// Every row, as listed (a row listed twice is here twice).
    ids: Arc<[RowId]>,
    /// Each row's latest activity, by its place in `ids`.
    latest: Vec<Timestamp>,
    /// Where each row is loaded, by its place in `ids`.
    at: Vec<(Source, usize)>,
    /// Each row's first place in `ids`.
    by_id: HashMap<RowId, usize>,
}

impl Loaded {
    fn of<'a>(rows: impl Iterator<Item = (Source, usize, &'a ThreadRow)>) -> Self {
        let mut ids = Vec::new();
        let mut latest = Vec::new();
        let mut at = Vec::new();
        let mut by_id = HashMap::new();
        for (source, n, row) in rows {
            let id = id_of(row);
            by_id.entry(id.clone()).or_insert(ids.len());
            ids.push(id);
            latest.push(row.summary.latest);
            at.push((source, n));
        }
        Self {
            ids: ids.into(),
            latest,
            at,
            by_id,
        }
    }

    /// The latest activity of the row at `place` in [`ids`](Self::ids).
    pub(crate) fn latest(&self, place: usize) -> Option<Timestamp> {
        self.latest.get(place).copied()
    }
}

/// The index of what the list shows: the search's rows, with what the
/// servers found after them, while there is a search, or the open view's.
/// Built once per change to any of them, and kept for the window's life.
pub(crate) fn loaded_memo(
    page: Signal<Option<ThreadPage>>,
    search: Signal<Option<String>>,
    results: Signal<Option<SearchResults>>,
    remote: Signal<Option<RemoteSearch>>,
    search_accounts: Signal<Vec<EmailAddress>>,
) -> Memo<Arc<Loaded>> {
    Memo::new(move || {
        if search.with(Option::is_none) {
            return Arc::new(page.with(|p| {
                let threads = p.as_ref().map_or(&[][..], |p| &p.threads);
                Loaded::of(
                    threads
                        .iter()
                        .enumerate()
                        .map(|(n, r)| (Source::Page, n, r)),
                )
            }));
        }
        results.with(|results| {
            let Some(results) = results else {
                return Arc::new(Loaded::default());
            };
            remote.with(|remote| {
                let found = results
                    .threads
                    .iter()
                    .enumerate()
                    .map(|(n, r)| (Source::Found, n, r));
                // The servers were asked in every account the text names; a
                // search kept to some accounts shows only theirs.
                let only = search_accounts.get();
                let more = remote
                    .as_ref()
                    .filter(|remote| remote.query == results.query)
                    .map_or(&[][..], |remote| &remote.rows)
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| only.is_empty() || only.contains(&r.summary.account))
                    .map(|(n, r)| (Source::Remote, n, r));
                Arc::new(Loaded::of(found.chain(more)))
            })
        })
    })
    .leak()
}

/// The rows listed, less those a pending action takes out. Shares the
/// index's list while nothing is pending.
pub(crate) fn row_ids(state: State) -> Arc<[RowId]> {
    let loaded = state.loaded.get();
    if state.pending.with(Vec::is_empty) {
        return loaded.ids.clone();
    }
    let listing = state.listing();
    loaded
        .ids
        .iter()
        .filter(|id| !state.pending_removal(&listing, id))
        .cloned()
        .collect()
}

/// The row as now loaded, with pending actions on it applied: one lookup,
/// and only that row copied.
pub(crate) fn find_row(state: State, id: &RowId) -> Option<ThreadRow> {
    let loaded = state.loaded.get();
    let place = *loaded.by_id.get(id)?;
    let (source, n) = loaded.at[place];
    let row = match source {
        Source::Page => state
            .page
            .with(|p| p.as_ref().and_then(|p| p.threads.get(n).cloned())),
        Source::Found => state
            .results
            .with(|r| r.as_ref().and_then(|r| r.threads.get(n).cloned())),
        Source::Remote => state
            .remote
            .with(|r| r.as_ref().and_then(|r| r.rows.get(n).cloned())),
    }?;
    Some(state.patched(row))
}

/// The latest activity of the row `id`, as loaded.
pub(crate) fn latest_of(loaded: &Loaded, id: &RowId) -> Option<Timestamp> {
    loaded.by_id.get(id).and_then(|&place| loaded.latest(place))
}
