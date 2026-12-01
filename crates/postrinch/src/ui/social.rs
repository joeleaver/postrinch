//! Social mode, after the Social mockup (design/mockups/ofscp-social.html):
//! the sidebar of views beside the open view, its header and tabs at the
//! top, the stream below them with its composer, the thread open beside
//! it, and the view panel over the view while it is open (docs/ofscp.md,
//! "Reading"). A view read as a list or the reader shows its places' lists
//! below the header instead. All channels lists every group there
//! (design/mockups/ofscp-joining.html), until one of its channels is opened.

use rinch::prelude::*;

use crate::state::State;
use crate::ui::{
    social_delete, social_directory, social_head, social_invites, social_messages, social_panel,
    social_sidebar, social_stream, social_thread, splitter,
};

#[component]
pub fn social(state: State) -> NodeHandle {
    let in_messages = Memo::new(move || state.in_messages());
    let browsing = Memo::new(move || crate::social_join::browsing(state));
    let grouped = Memo::new(move || {
        state
            .social
            .join
            .invites
            .open
            .get()
            .is_some_and(|at| state.social.join.group(&at).is_some())
    });
    let editing = Memo::new(move || state.social.edit.with(Option::is_some));
    let streams = Memo::new(move || social_stream::shown_stream(state).get().is_some());
    let threads = Memo::new(move || social_thread::shown_thread(state).get().is_some());
    let (stream_composer, thread_composer) = (
        state.social.stream.composer,
        state.social.stream.thread_composer,
    );
    rsx! {
        div { class: "panes",
            {social_sidebar::social_sidebar(__scope, state)}
            {splitter::splitter(__scope, state, splitter::Pane::Sidebar)}
            {social_delete::social_delete_dialog(__scope, state)}
            section { class: "social-main", aria-label: "View",
                if in_messages.get() {
                    {social_messages::messages_list(__scope, state)}
                }
                div { class: "social-pane",
                    if in_messages.get() {
                        {social_messages::conversation_head(__scope, state)}
                    } else {
                        {social_head::social_head(__scope, state)}
                    }
                    if browsing.get() {
                        {social_directory::social_directory(__scope, state)}
                    } else if streams.get() {
                        {social_stream::social_stream(__scope, state, stream_composer)}
                    } else {
                        div { class: "social-view" }
                    }
                }
                if threads.get() {
                    {social_thread::social_thread(__scope, state, thread_composer)}
                }
                if grouped.get() {
                    {social_invites::group_panel(__scope, state)}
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
