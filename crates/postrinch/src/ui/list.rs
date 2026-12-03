//! The thread list: one row per conversation in the open view, or per
//! message when the person reads mail one message at a time.

use postrinch_commands::{Sidebar, ThreadPage, ThreadRow};
use postrinch_model::{
    EmailAddress, ProviderMessageId, ProviderThreadId, ThreadSummary, Timestamp,
};
use rinch::prelude::*;

use crate::state::{PAGE, State};
use crate::sync::thousands;

#[component]
pub fn thread_list(state: State) -> NodeHandle {
    let searching = move || state.search.get().is_some();
    // Worked out once for every row, not by each.
    let picked = Memo::new(move || state.picked());
    let anchor = Memo::new(move || state.picking_anchor());
    rsx! {
        section {
            class: "list",
            style: {move || format!("width: {}px", state.list_width.get())},
            {crate::ui::list_bar::list_bar(__scope, state)}
            if searching() {
                {crate::ui::search::search_notes(__scope, state)}
            }
            // What the open conversation can have done to it.
            {crate::ui::list_head::list_actions(__scope, state)}
            // One right-click menu for every row: the row pressed says
            // which it is about (list_row.rs).
            ContextMenu {
                opened: state.picking.menu_open,
                ContextMenuTarget {
            div { class: "rows",
                // Keyed by thread and its latest activity: a row is built
                // once and follows its thread's other changes in place, and
                // a thread that moves (new mail) gets a new row. So the list
                // only ever gains and loses rows, and never moves one:
                // rinch puts moved rows in the wrong order (rinch#2129).
                for (thread, latest) in row_keys(state) {
                    div { key: format!("{}|{}|{}|{}", thread.0.key(), thread.1.0, thread.2.as_ref().map_or("", |m| m.0.as_str()), latest.as_millis()),
                        {crate::ui::list_row::row(__scope, state, thread.clone(), picked, anchor)}
                    }
                }
                if !searching() && state.page.get().is_some_and(|p| p.threads.is_empty()) {
                    div { class: "empty", "Nothing here." }
                }
                if searching() && state.search_error.get().is_none() && row_ids(state).is_empty() && state.results.get().is_some() {
                    div { class: "empty", "No mail matches." }
                }
                if !searching() && state.page.get().is_some_and(|p| p.total > p.threads.len()) {
                    button {
                        class: "more",
                        onclick: move || state.shown.update(|n| *n += PAGE),
                        {move || more_label(state.page.get().as_ref())}
                    }
                }
            }
                }
                {crate::ui::row_menu::row_menu(__scope, state)}
            }
        }
    }
}

/// What a row shows: a thread, and the one message of it when mail is
/// listed one message at a time.
pub(crate) type RowId = (EmailAddress, ProviderThreadId, Option<ProviderMessageId>);

/// A loaded row's id.
pub(crate) fn id_of(row: &ThreadRow) -> RowId {
    (
        row.summary.account.clone(),
        row.summary.id.clone(),
        row.message.clone(),
    )
}

/// The rows to show: the search's, with what the servers found after them,
/// while there is one, or the folder's.
fn with_rows<R>(state: State, f: impl FnOnce(&[ThreadRow]) -> R) -> R {
    if state.search.get().is_some() {
        let mut rows: Vec<ThreadRow> = state
            .results
            .with(|r| r.as_ref().map(|r| r.threads.clone()).unwrap_or_default());
        state.remote.with(|remote| {
            if let Some(remote) = remote
                && state
                    .results
                    .with(|r| r.as_ref().is_some_and(|r| r.query == remote.query))
            {
                // The servers were asked in every account the text names; a
                // search kept to some accounts shows only theirs.
                let only = state.search_accounts.get();
                rows.extend(
                    remote
                        .rows
                        .iter()
                        .filter(|r| only.is_empty() || only.contains(&r.summary.account))
                        .cloned(),
                );
            }
        });
        f(&rows)
    } else {
        state
            .page
            .with(|p| f(p.as_ref().map_or(&[], |p| &p.threads)))
    }
}

/// The threads listed, less those a pending action takes out.
pub(crate) fn row_ids(state: State) -> Vec<RowId> {
    let ids: Vec<RowId> = with_rows(state, |rows| rows.iter().map(id_of).collect());
    ids.into_iter()
        .filter(|id| !state.pending_removal(id))
        .collect()
}

/// The threads listed with their latest activity, as the rows are keyed.
fn row_keys(state: State) -> Vec<(RowId, Timestamp)> {
    let rows: Vec<(RowId, Timestamp)> = with_rows(state, |rows| {
        rows.iter().map(|r| (id_of(r), r.summary.latest)).collect()
    });
    rows.into_iter()
        .filter(|(id, _)| !state.pending_removal(id))
        .collect()
}

/// The row's thread as now loaded, with pending actions on it applied.
pub(crate) fn find_row(state: State, id: &RowId) -> Option<ThreadRow> {
    let found = with_rows(state, |rows| rows.iter().find(|r| id_of(r) == *id).cloned());
    found.map(|row| state.patched(row))
}

/// "Show more (100 of 1,799)".
fn more_label(page: Option<&ThreadPage>) -> String {
    page.map(|p| {
        format!(
            "Show more ({} of {})",
            thousands(p.threads.len()),
            thousands(p.total)
        )
    })
    .unwrap_or_default()
}

pub(crate) fn account_index(sidebar: Option<&Sidebar>, summary: &ThreadSummary) -> Option<usize> {
    let accounts = &sidebar?.accounts;
    if accounts.len() < 2 {
        return None;
    }
    accounts
        .iter()
        .position(|a| a.account.address == summary.account)
}
