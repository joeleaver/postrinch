//! The row above the list, after the list header mockup: what can be done
//! to the open conversation or the ones selected (archive, trash, mark
//! read or unread, labels, Move to, the star). Write, the filter and the order are in the bar above (list_bar.rs).

use rinch::prelude::*;

use crate::state::State;
use crate::ui::thread_actions::toolbar;

#[component]
pub fn list_actions(state: State) -> NodeHandle {
    rsx! {
        div { class: "list-actions",
            div {
                // Nothing to act on until a conversation is open or some
                // are selected.
                class: {move || if state.targets().is_empty() { "list-tools idle" } else { "list-tools" }},
                {toolbar(__scope, state)}
            }
        }
    }
}

/// The row's styles.
pub const CSS: &str = r#"
.list-actions {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 14px 8px;
}
.list-actions .icon-button { width: 30px; height: 30px; }
.list-tools { flex: 1; min-width: 0; }
.list-tools .thread-actions { width: 100%; }
.list-tools.idle { opacity: 0.4; pointer-events: none; }
"#;
