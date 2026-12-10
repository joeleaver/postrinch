//! Social mode, after the Social mockup (design/mockups/ofscp-social.html):
//! the sidebar of views beside the open view, its header and tabs at the
//! top, the stream below them with its composer, and the thread or the post
//! open beside it (docs/ofscp.md, "Reading"; social_reader.rs). While the
//! view panel or the group panel is open it has the right pane, as Mail's
//! does: what is open takes the list's width beside it, and the thread or
//! the profile waits behind. A view read as a list shows its posts below
//! the header instead, at the list's width, and the post chosen beside them
//! (ui/social_list.rs); in a narrow window, the post alone. All channels
//! lists every group there (design/mockups/ofscp-joining.html), until one of
//! its channels is opened.
//! With no social account, each view says how to add one; a view with no
//! places says so. Drafts lists what is being written beside the editor
//! (ui/social_drafts.rs).

use postrinch_commands::BuiltInView;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::state::{State, View};
use crate::ui::{
    social_call, social_delete, social_directory, social_drafts, social_head, social_invites,
    social_list, social_messages, social_new_message, social_panel, social_person, social_reader,
    social_sidebar, social_stream, social_thread, social_writer, splitter,
};

/// The width below which there is no room for two panes: Messages' list
/// and a conversation, or what is open and a panel.
const TWO_PANES: f32 = 740.0;

#[component]
pub fn social(state: State) -> NodeHandle {
    let grouped = Memo::new(move || state.group_panel_open());
    let editing = Memo::new(move || state.social.edit.with(Option::is_some));
    let panelled = Memo::new(move || state.social_panel_open());
    // Nothing to show beside a view not made yet.
    let making =
        Memo::new(move || state.making_social_view() && !state.social.messages.narrow.get());
    let shown_thread = social_thread::shown_thread(state);
    let reading = Memo::new(move || !panelled.get() && state.social.reader.open.get().is_some());
    let threads =
        Memo::new(move || !panelled.get() && !reading.get() && shown_thread.get().is_some());
    let thread_composer = state.social.stream.thread_composer;
    let messages = state.social.messages;
    let beside = Memo::new(move || beside(state));
    let listed = Memo::new(move || {
        let alone = messages.narrow.get() && occupied(state);
        state.in_messages() && beside.get() && (panelled.get() || !alone)
    });
    let paned = Memo::new(move || paned(state));
    // A list of posts, with the reader or, until a post is chosen, a word
    // beside it; in a narrow window, the post alone once one is.
    let listing = Memo::new(move || paned.get() && list_shown(state));
    let list_hidden = Memo::new(move || listing.get() && messages.narrow.get() && reading.get());
    let waiting = Memo::new(move || {
        listing.get()
            && !panelled.get()
            && !reading.get()
            && !threads.get()
            && !messages.narrow.get()
    });
    let pane_class = Memo::new(move || match (listing.get(), list_hidden.get()) {
        (_, true) => "social-pane listing hidden",
        (true, false) => "social-pane listing",
        (false, false) => "social-pane",
    });
    let profile = Memo::new(move || {
        !panelled.get() && messages.profile.get() && state.open_conversation().is_some()
    });
    // What is open has the list's width beside a panel, and all of it else.
    let width = Memo::new(move || match (panelled.get(), messages.narrow.get()) {
        (true, true) => "display: none".to_owned(),
        (true, false) => format!("flex: none; width: {}px", state.list_width.get()),
        (false, _) => String::new(),
    });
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
                div {
                    class: {move || if panelled.get() { "social-open beside" } else { "social-open" }},
                    style: {move || width.get()},
                    if listed.get() {
                        {social_messages::messages_list(__scope, state)}
                    }
                    if paned.get() {
                        {pane(__scope, state, listing, pane_class)}
                    }
                    if making.get() {
                        {not_made(__scope)}
                    }
                    if profile.get() {
                        {social_person::social_person(__scope, state)}
                    }
                    if threads.get() {
                        {social_thread::social_thread(__scope, state, thread_composer)}
                    }
                    if reading.get() {
                        {social_reader::social_post_pane(__scope, state)}
                    }
                    if waiting.get() {
                        {social_list::no_post(__scope)}
                    }
                }
                div {
                    style: {move || if panelled.get() && !messages.narrow.get() { "display: contents" } else { "display: none" }},
                    {splitter::splitter(__scope, state, splitter::Pane::List)}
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

/// What stands beside the panel of a view not made yet.
#[component]
fn not_made() -> NodeHandle {
    rsx! {
        div { class: "social-pane",
            div { class: "social-head",
                div { class: "social-head-row",
                    h2 { class: "social-title", span { class: "social-name", "New view" } }
                }
            }
            div { class: "social-unmade", "Add a place, and what it shows is here." }
        }
    }
}

/// Whether what is open stands beside the list or a panel: not while a
/// view is being made, and a panel has a narrow window to itself.
fn beside(state: State) -> bool {
    let narrow = state.social.messages.narrow.get();
    !state.making_social_view() && !(state.social_panel_open() && narrow)
}

/// Whether the pane, the open view's header and what it shows, is there:
/// beside, and not Messages' list in its place.
fn paned(state: State) -> bool {
    let narrow_list = state.social.messages.narrow.get() && !occupied(state);
    let in_messages = state.in_messages() && (state.social_panel_open() || narrow_list);
    beside(state) && !in_messages
}

/// What the pane shows under its header, in the order it is chosen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Body {
    /// Drafts, the writer or a new message: the header's part shows it.
    Nothing,
    /// No social account yet, outside Messages, which says so its own way.
    NoAccount,
    /// All channels' groups, no channel open.
    Directory,
    /// A view of no places.
    Placeless,
    /// The call's place: its call, getting ready, or the channel.
    Call,
    /// The posts: as a list, a stream, or nobody to message.
    Posts,
}

/// What the pane shows under its header now.
fn body(state: State) -> Body {
    let in_drafts = state.in_drafts() && !no_accounts(state);
    let picking = state.in_messages() && state.social.messages.picking.get();
    if in_drafts || state.social.writer.open.get() || picking {
        Body::Nothing
    } else if !state.in_messages() && no_accounts(state) {
        Body::NoAccount
    } else if crate::social_join::browsing(state) {
        Body::Directory
    } else if placeless(state) {
        Body::Placeless
    } else if social_call::shows_call(state) {
        Body::Call
    } else {
        Body::Posts
    }
}

/// Whether the call screen is in front: Social, with its pane shown and
/// at the call of the place shown, which is the call one is in. The call
/// card (`call_away.rs`) shows exactly when a call is on and this is not,
/// so the two never both hide, nor both show.
pub fn call_screen_shown(state: State) -> bool {
    state.view.get() == View::Social
        && paned(state)
        && body(state) == Body::Call
        && social_call::live_here(state)
}

/// Whether Messages has something for the conversation's place: in a
/// narrow window it is shown instead of the list.
fn occupied(state: State) -> bool {
    state.social.messages.picking.get() || state.social.open_tab().is_some()
}

/// The open view: its header, and what it shows; its posts when it is read
/// as a list (`listing`).
#[component]
fn pane(state: State, listing: Memo<bool>, class: Memo<&'static str>) -> NodeHandle {
    let in_messages = Memo::new(move || state.in_messages());
    let picking = Memo::new(move || state.in_messages() && state.social.messages.picking.get());
    let stream = social_stream::shown_stream(state);
    let streams = Memo::new(move || stream.get().is_some());
    let empty = Memo::new(move || state.in_messages() && state.social.open_tab().is_none());
    let body = Memo::new(move || body(state));
    let composer = state.social.stream.composer;
    let writing = Memo::new(move || state.social.writer.open.get());
    // Drafts lists them beside the editor.
    let in_drafts = Memo::new(move || state.in_drafts() && !no_accounts(state));
    rsx! {
        div { class: {move || class.get()},
            if in_drafts.get() {
                {social_drafts::social_drafts(__scope, state)}
            } else if writing.get() {
                {social_writer::social_writer(__scope, state)}
            } else if picking.get() {
                {social_new_message::social_new_message(__scope, state)}
            } else if in_messages.get() {
                {social_messages::conversation_head(__scope, state)}
            } else {
                {social_head::social_head(__scope, state)}
            }
            if body.get() == Body::Nothing {
                ""
            } else if body.get() == Body::NoAccount {
                {no_account_yet(__scope, state)}
            } else if body.get() == Body::Directory {
                {social_directory::social_directory(__scope, state)}
            } else if body.get() == Body::Placeless {
                div { class: "social-unmade", {move || placeless_line(state)} }
            } else if body.get() == Body::Call {
                {social_call::social_call(__scope, state)}
            } else if listing.get() {
                {social_list::social_list(__scope, state)}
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

/// Whether Social knows there is no social account on this computer.
fn no_accounts(state: State) -> bool {
    let messages = state.social.messages;
    messages.accounts_known.get() && messages.accounts.with(Vec::is_empty)
}

/// Whether the open view shows its list of posts: one read so, with an
/// account, places and nothing being written in its place, and no call
/// channel open, which shows its call instead.
fn list_shown(state: State) -> bool {
    state.social_lists()
        && !state.social.writer.open.get()
        && !social_call::shows_call(state)
        && !no_accounts(state)
        && !placeless(state)
}

/// Whether the open view says it has no places: what was loaded for it has
/// none.
fn placeless(state: State) -> bool {
    let open = state.social.open.get();
    let places = state.social.stream.loaded.with(|l| {
        l.as_ref()
            .filter(|l| l.view == open)
            .map(|l| l.places.is_empty())
    });
    places == Some(true) && placeless_view(state)
}

/// Where a view without places says so: Home, and the person's own views.
fn placeless_view(state: State) -> bool {
    state
        .social
        .open_entry()
        .is_some_and(|e| matches!(e.built_in, None | Some(BuiltInView::Home)))
}

/// What a view without places says.
fn placeless_line(state: State) -> &'static str {
    match state.social.open_entry().and_then(|e| e.built_in) {
        Some(BuiltInView::Home) => "Follow a channel in All channels, and its posts show here.",
        _ => "This view has no places now. Add one, and what it shows is here.",
    }
}

/// In a view's place while there is no social account, after Messages'
/// "No private messages yet".
#[component]
fn no_account_yet(state: State) -> NodeHandle {
    rsx! {
        div { class: "sdm-nobody",
            b { "No groups and messages account yet" }
            span { "Add one, and its groups, channels and private messages show here." }
            button {
                class: "social-btn filled",
                onclick: move || state.social.accounts.add.open(),
                "Add account\u{2026}"
            }
        }
    }
}

pub const CSS: &str = r#"
.social-main { position: relative; flex: 1; min-width: 0; display: flex; background: var(--surface); }
.social-open { flex: 1; min-width: 0; min-height: 0; display: flex; }
.social-measure { position: absolute; left: 0; right: 0; top: 0; height: 1px; pointer-events: none; }
.social-pane { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.social-unmade { flex: 1; display: flex; align-items: center; justify-content: center; padding: 24px; color: var(--muted); font-size: 13px; text-align: center; }
.social-open.beside { border-right: 1px solid var(--line); }
.beside .social-sub { display: none; }
.beside .sdir-filter { width: auto; flex: 1; min-width: 0; }
.beside .sdir-filter .rinch-text-input__input { width: 100%; min-width: 0; }
.beside .social-head-tools { flex: 0 1 265px; min-width: 0; }
.beside .sdm-list { width: auto; flex: 1; border-right: none; }
.social-view { flex: 1; min-height: 0; }
.social-pane.hidden { display: none; }
"#;

#[cfg(test)]
#[path = "social_tests.rs"]
mod tests;
