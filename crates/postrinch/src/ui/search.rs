//! Search's own parts of the window, after the Search mockup: the box in
//! the title bar, which is the mode's own, and mail search's lines under
//! the results' heading about the servers' part and about a query that does
//! not read. A search is refined in the view panel, from the pencil on its
//! row in the sidebar.

use rinch::prelude::*;

use crate::remote_search::remote_line;
use crate::state::{State, View};

/// The middle of the title bar: the search box of the mode shown. Only
/// Mail has a search; in the other modes it is empty and the window is
/// dragged by it, as by the rest of the bar.
#[component]
pub fn title_center(state: State) -> NodeHandle {
    rsx! {
        div { class: "title-center",
            match state.view.get() {
                View::Mail => {mail_search(__scope, state)},
                View::Calendar | View::Social | View::Settings => "",
            }
        }
    }
}

/// Mail's search box. What it holds is the state's, so it is there again
/// when the person comes back to Mail.
#[component]
fn mail_search(state: State) -> NodeHandle {
    rsx! {
        div { class: "title-search",
            TextInput {
                spellcheck: false,
                size: "xs",
                placeholder: "Search all mail",
                value_fn: move || state.search_draft.get(),
                oninput: move |v: String| state.search_draft.set(v),
                onsubmit: move || state.run_search(),
            }
        }
    }
}

/// The lines under the results' heading.
#[component]
pub fn search_notes(state: State) -> NodeHandle {
    rsx! {
        div { class: "search-notes",
            div {
                class: "search-note",
                style: {move || {
                    let line = remote_line(state.remote.get().as_ref());
                    if line.is_empty() || state.search_error.get().is_some() { "display: none".to_owned() } else { String::new() }
                }},
                {move || remote_line(state.remote.get().as_ref())}
            }
            div {
                class: "search-note",
                style: {move || if state.search_waits.get() { String::new() } else { "display: none".to_owned() }},
                {move || waiting_line(state)}
            }
            for why in state.search_error.get() {
                div { key: why.clone(), class: "search-error", {why.clone()} }
            }
        }
    }
}

/// What a search or list that waits for the full-text index says.
pub fn waiting_line(state: State) -> String {
    let progress = state.search_ready.get();
    progress
        .as_ref()
        .map(crate::search_ready::ready_line)
        .unwrap_or_default()
}

pub const CSS: &str = r#"
.title-search { display: flex; align-items: center; gap: 6px; }
.title-search > :first-child { flex: 1; min-width: 0; }
.search-notes { display: flex; flex-direction: column; }
.search-note {
    padding: 8px 16px;
    border-bottom: 1px solid var(--line-soft);
    background: var(--panel);
    font-size: 13px;
    color: var(--ink-2);
}
.search-error { padding: 8px 16px; border-bottom: 1px solid var(--line-soft); background: var(--warn-bg); color: var(--trouble); font-size: 13px; }
.found-by {
    flex-shrink: 0;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--warn-bg);
    color: var(--trouble);
    font-size: 11px;
    /* 16 + the 2px of padding fits the row's 20px bottom line. */
    line-height: 16px;
    font-family: 'IBM Plex Mono', monospace;
}
"#;

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
