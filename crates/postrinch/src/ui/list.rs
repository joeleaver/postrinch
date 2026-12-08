//! The thread list: one row per conversation in the open view, or per
//! message when the person reads mail one message at a time. Only the
//! rows in view and a few either side are built (list_window.rs), and a
//! row finds itself in an index of what is loaded (list_index.rs), so a
//! list of thousands costs about what a screenful does.

use std::sync::Arc;

use postrinch_commands::{Sidebar, ThreadPage, ThreadRow};
use postrinch_model::{EmailAddress, ProviderMessageId, ProviderThreadId, ThreadSummary};
use rinch::prelude::*;
use rinch::reactive::ElementBounds;

use crate::state::{PAGE, State};
use crate::sync::thousands;
use crate::ui::list_index::latest_of;
use crate::ui::list_window;

pub(crate) use crate::ui::list_index::{find_row, row_ids};

#[component]
pub fn thread_list(state: State) -> NodeHandle {
    let searching = move || state.search.get().is_some();
    // Worked out once for every row, not by each.
    let picked = Memo::new(move || state.picked());
    let anchor = Memo::new(move || state.picking_anchor());
    let ids = Memo::new(move || row_ids(state));
    // How far the rows are scrolled, and the box they show in once laid out.
    let scroll = Signal::new(0.0_f64);
    let bounds: Signal<Option<Signal<ElementBounds>>> = Signal::new(None);
    let span = Memo::new(move || {
        let view = bounds.get().map_or(0.0, |b| f64::from(b.get().height));
        list_window::span(ids.get().len(), scroll.get(), view)
    });
    // The rows built, with their latest activity, as they are keyed.
    let built = Memo::new(move || {
        let (ids, loaded) = (ids.get(), state.loaded.get());
        ids[span.get()]
            .iter()
            .filter_map(|id| Some((id.clone(), latest_of(&loaded, id)?)))
            .collect::<Vec<_>>()
    });
    let rows = rsx! {
        div { class: "rows",
            onscroll: move |at: ScrollEvent| scroll.set(at.scroll_top),
            // The rows above the view, not built.
            div { class: "rows-above", style: {move || list_window::height(span.get().start)} }
            // Keyed by thread and its latest activity: a row is built
            // once and follows its thread's other changes in place, and
            // a thread that moves (new mail) gets a new row. So the list
            // only ever gains and loses rows, and never moves one:
            // rinch puts moved rows in the wrong order (rinch#2129).
            // Scrolling gains rows at one end and loses them at the other.
            for (thread, latest) in built.get() {
                div { key: format!("{}|{}|{}|{}", thread.0.key(), thread.1.0, thread.2.as_ref().map_or("", |m| m.0.as_str()), latest.as_millis()),
                    {crate::ui::list_row::row(__scope, state, thread.clone(), picked, anchor)}
                }
            }
            // The rows below the view, not built.
            div { class: "rows-below", style: {move || list_window::height(ids.get().len().saturating_sub(span.get().end))} }
            if !searching() && state.page.get().is_some_and(|p| p.threads.is_empty()) {
                div { class: "empty", "Nothing here." }
            }
            if searching() && state.search_error.get().is_none() && ids.get().is_empty() && state.results.get().is_some() {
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
    };
    bounds.set(Some(rows.bounds_signal()));
    reveal_open_row(__scope, state, &rows, ids, scroll);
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
                ContextMenuTarget { {rows.clone()} }
                {crate::ui::row_menu::row_menu(__scope, state)}
            }
        }
    }
}

/// Scroll the open row into view whenever another opens, or the far end
/// of a selection Shift+arrows move, so the keys never step off the
/// screen; and since only rows near the view are built, this is also
/// what builds it.
fn reveal_open_row(
    scope: &mut RenderScope,
    state: State,
    rows: &NodeHandle,
    ids: Memo<Arc<[RowId]>>,
    scroll: Signal<f64>,
) {
    let rows = rows.clone();
    // The row last brought into view: a write that leaves it open (a
    // selection cleared, a plan acted on) leaves where the person scrolled
    // to alone. One not yet listed or laid out is tried again.
    let shown: std::cell::RefCell<Option<RowId>> = std::cell::RefCell::default();
    scope.create_effect(move || {
        let target = state
            .selected
            .get()
            .or_else(|| state.picking.rows.with(|s| s.end().cloned()));
        let Some(target) = target else {
            shown.replace(None);
            return;
        };
        if shown.borrow().as_ref() == Some(&target) {
            return;
        }
        untracked(|| {
            let Some(place) = ids.get().iter().position(|id| *id == target) else {
                return;
            };
            let view = rows.client_height();
            if view <= 0.0 {
                return;
            }
            shown.replace(Some(target));
            if let Some(top) = list_window::reveal(place, rows.scroll_top(), view) {
                rows.set_scroll_top(top);
                // Built now, not after the frame's layout reports it.
                scroll.set(top);
            }
        });
    });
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

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
