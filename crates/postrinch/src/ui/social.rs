//! Social mode, after the Social mockup (design/mockups/ofscp-social.html):
//! the sidebar of views beside the open view, its header and tabs at the
//! top, the stream below them with its composer, the thread open beside
//! it, and the view panel over the view while it is open (docs/ofscp.md,
//! "Reading"). A view read as a list or the reader shows its places' lists
//! below the header instead. All channels lists every group there
//! (design/mockups/ofscp-joining.html), until one of its channels is opened.

use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::state::State;
use crate::ui::{
    social_delete, social_directory, social_head, social_invites, social_messages,
    social_new_message, social_panel, social_person, social_sidebar, social_stream, social_thread,
    splitter,
};

/// The width below which Messages has no room for its list and a
/// conversation beside it.
const TWO_PANES: f32 = 740.0;

#[component]
pub fn social(state: State) -> NodeHandle {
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
    let threads = Memo::new(move || social_thread::shown_thread(state).get().is_some());
    let thread_composer = state.social.stream.thread_composer;
    let messages = state.social.messages;
    let listed =
        Memo::new(move || state.in_messages() && !(messages.narrow.get() && occupied(state)));
    let paned =
        Memo::new(move || !state.in_messages() || !messages.narrow.get() || occupied(state));
    let profile = Memo::new(move || messages.profile.get() && state.open_conversation().is_some());
    let measured = rsx! { div { class: "social-measure" } };
    let bounds = measured.bounds_signal();
    Effect::new(move || {
        let width = bounds.with(|b| b.width);
        let narrow = width > 0.0 && width < TWO_PANES;
        if width > 0.0 && untracked(|| messages.narrow.get()) != narrow {
            messages.narrow.set(narrow);
        }
    });
    rsx! {
        div { class: "panes",
            {social_sidebar::social_sidebar(__scope, state)}
            {splitter::splitter(__scope, state, splitter::Pane::Sidebar)}
            {social_delete::social_delete_dialog(__scope, state)}
            section { class: "social-main", aria-label: "View",
                {measured}
                if listed.get() {
                    {social_messages::messages_list(__scope, state)}
                }
                if paned.get() {
                    {pane(__scope, state)}
                }
                if profile.get() {
                    {social_person::social_person(__scope, state)}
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

/// Whether Messages has something for the conversation's place: in a
/// narrow window it is shown instead of the list.
fn occupied(state: State) -> bool {
    state.social.messages.picking.get() || state.social.open_tab().is_some()
}

/// The open view: its header, and what it shows.
#[component]
fn pane(state: State) -> NodeHandle {
    let in_messages = Memo::new(move || state.in_messages());
    let picking = Memo::new(move || state.in_messages() && state.social.messages.picking.get());
    let browsing = Memo::new(move || crate::social_join::browsing(state));
    let stream = social_stream::shown_stream(state);
    let streams = Memo::new(move || stream.get().is_some());
    let empty = Memo::new(move || state.in_messages() && state.social.open_tab().is_none());
    let composer = state.social.stream.composer;
    rsx! {
        div { class: "social-pane",
            if picking.get() {
                {social_new_message::social_new_message(__scope, state)}
            } else if in_messages.get() {
                {social_messages::conversation_head(__scope, state)}
            } else {
                {social_head::social_head(__scope, state)}
            }
            if picking.get() {
                div { class: "social-view" }
            } else if browsing.get() {
                {social_directory::social_directory(__scope, state)}
            } else if streams.get() {
                {social_stream::social_stream(__scope, state, composer)}
            } else if empty.get() {
                {social_messages::nobody(__scope, state)}
            } else {
                div { class: "social-view" }
            }
        }
    }
}

pub const CSS: &str = r#"
.social-main { position: relative; flex: 1; min-width: 0; display: flex; background: var(--surface); }
.social-measure { position: absolute; left: 0; right: 0; top: 0; height: 1px; pointer-events: none; }
.social-pane { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.social-view { flex: 1; min-height: 0; }
"#;
