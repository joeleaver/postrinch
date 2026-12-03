//! The reading pane with several conversations selected, and after a batch
//! (design/mockups/multi-select.html): what is selected, with the keys,
//! and what was done, with Undo. The actions themselves are only in the
//! toolbar over the list.

use rinch::prelude::*;

use crate::state::State;
use crate::ui::list::RowId;
use crate::ui::list_row::{or_none, people};

/// How many of the selected rows the pane lists.
const LISTED: usize = 6;

/// "3 conversations selected", or messages when mail is listed one
/// message at a time.
pub(crate) fn heading(rows: &[RowId]) -> String {
    let what = if rows.iter().all(|r| r.2.is_some()) {
        "messages"
    } else {
        "conversations"
    };
    format!("{} {what} selected", rows.len())
}

/// "and 9 more" under the rows listed, when there are more.
pub(crate) fn more(n: usize) -> Option<String> {
    (n > LISTED).then(|| format!("and {} more", n - LISTED))
}

#[component]
pub fn batch_pane(state: State) -> NodeHandle {
    let rows = move || state.picked();
    // Each listed row with its summary: the row keys it, as a thread's
    // messages listed one at a time share the thread's summary id.
    let listed = move || {
        let mut shown = rows();
        shown.truncate(LISTED);
        shown
            .into_iter()
            .filter_map(|row| state.summary_of(&row).map(|summary| (row, summary)))
            .collect::<Vec<_>>()
    };
    rsx! {
        div { class: "batch",
            h2 { {move || heading(&rows())} }
            div { class: "batch-stack",
                for (row, summary) in listed() {
                    div { key: format!("{}|{}|{:?}", row.0.key(), row.1.0, row.2), class: "batch-row",
                        span { class: "batch-who", {people(&summary)} }
                        span { class: "batch-subject", {or_none(&summary.subject, "(no subject)")} }
                    }
                }
                if more(rows().len()).is_some() {
                    div { class: "batch-row batch-more", {move || more(rows().len()).unwrap_or_default()} }
                }
            }
            div { class: "batch-keys",
                div {
                    kbd { "E" } " archive · " kbd { "#" } " trash · " kbd { "Shift+I" } " read · "
                    kbd { "S" } " star · " kbd { "L" } " label · " kbd { "V" } " move to"
                }
                div {
                    kbd { "Ctrl" } "-click adds or takes out one · " kbd { "Shift" } "-click or "
                    kbd { "Shift+↑↓" } " a range · " kbd { "Esc" } " lets go"
                }
            }
        }
    }
}

/// What the last batch did, with Undo.
#[component]
pub fn done_pane(state: State) -> NodeHandle {
    rsx! {
        div { class: "batch-done",
            p { {move || state.picking.told.get().unwrap_or_default()} }
            div { class: "batch-undo",
                button { class: "batch-undo-button", onclick: move || { state.undo_last(); }, "Undo" }
                span { class: "batch-undo-key", "or Ctrl+Z" }
            }
        }
    }
}

/// The panes' styles.
pub const CSS: &str = r#"
.batch { padding: 40px 36px; display: flex; flex-direction: column; gap: 14px; max-width: 520px; }
.batch h2 { margin: 0; font-size: 20px; font-weight: 600; }
.batch-stack {
    display: flex; flex-direction: column;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--surface);
    overflow: hidden;
}
.batch-row { display: flex; gap: 10px; padding: 8px 12px; border-bottom: 1px solid var(--line-soft); font-size: 13px; }
.batch-row:last-child { border-bottom: 0; }
.batch-who { width: 130px; flex-shrink: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--ink-2); }
.batch-subject { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.batch-more { color: var(--muted); }
.batch-keys { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 12.5px; }
.batch-keys kbd {
    font: 11.5px ui-monospace, monospace;
    padding: 1px 5px;
    border: 1px solid var(--field);
    border-bottom-width: 2px;
    border-radius: 4px;
    background: var(--surface);
    color: var(--ink-2);
}
.batch-done { padding: 40px 36px; display: flex; flex-direction: column; gap: 10px; align-items: flex-start; }
.batch-done p { margin: 0; font-size: 15px; }
.batch-undo { display: flex; align-items: center; gap: 10px; }
.batch-undo-button {
    height: 32px; padding: 0 14px;
    border: 1px solid var(--field);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
    cursor: pointer;
}
.batch-undo-button:hover { background: var(--hover); }
.batch-undo-key { color: var(--muted); font-size: 12.5px; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pane_lists_six_then_says_how_many_more() {
        assert_eq!(more(6), None);
        assert_eq!(more(15).as_deref(), Some("and 9 more"));
    }
}
