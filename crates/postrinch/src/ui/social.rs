//! Social mode, after the Social mockup (design/mockups/ofscp-social.html):
//! the sidebar of views beside the open view, its header and tabs at the
//! top, the stream below them with its composer, the thread open beside
//! it, and the view panel over the view while it is open (docs/ofscp.md,
//! "Reading"). A view read as a list or the reader shows its places' lists
//! below the header instead.

use rinch::prelude::*;

use crate::social_compose::Composer;
use crate::state::State;
use crate::ui::{
    social_delete, social_head, social_panel, social_sidebar, social_stream, social_thread,
    splitter,
};

#[component]
pub fn social(state: State) -> NodeHandle {
    let editing = Memo::new(move || state.social.edit.with(Option::is_some));
    let streams = Memo::new(move || social_stream::shown_stream(state).with(Option::is_some));
    let threads = Memo::new(move || social_thread::shown_thread(state).with(Option::is_some));
    // The stream's composer and the thread's, each kept while Social is
    // shown so a message half written survives a look elsewhere.
    let (stream_composer, thread_composer) = (Composer::new(), Composer::new());
    rsx! {
        div { class: "panes",
            {social_sidebar::social_sidebar(__scope, state)}
            {splitter::splitter(__scope, state, splitter::Pane::Sidebar)}
            {social_delete::social_delete_dialog(__scope, state)}
            section { class: "social-main", aria-label: "View",
                div { class: "social-pane",
                    {social_head::social_head(__scope, state)}
                    if streams.get() {
                        {social_stream::social_stream(__scope, state, stream_composer)}
                    } else {
                        div { class: "social-view" }
                    }
                }
                if threads.get() {
                    {social_thread::social_thread(__scope, state, thread_composer)}
                }
                if editing.get() {
                    {social_panel::social_panel(__scope, state)}
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.social-main { position: relative; flex: 1; min-width: 0; display: flex; background: var(--surface); }
.social-pane { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.social-view { flex: 1; min-height: 0; }
"#;
