//! The Social view panel, after the Social mockup's "Edit a view": opened by
//! ✎ on a view's row (or "New view…"), in the right pane beside the view,
//! which shows as changed. It is Mail's panel (panel.rs) with Social's
//! fields: the view's name, its places (social_panel_places.rs), which kinds
//! it shows, a filter, how it reads, where a stream's replies show, and
//! its count; notices are the places' own, changed on their chips. Its
//! changes keep themselves (social_keep.rs).

use postrinch_commands::BuiltInView;
use postrinch_store::{ContentKind, ReadAs, SocialCount, SocialReplies};
use rinch::prelude::*;

use crate::social_edit::{KINDS, SocialEdit};
use crate::social_shown::built_in_holds;
use crate::state::State;
use crate::ui::panel;

/// The panel's draft, read by `f`.
pub(crate) fn read<T: Default>(state: State, f: impl FnOnce(&SocialEdit) -> T) -> T {
    state
        .social
        .edit
        .with(|e| e.as_ref().map(f).unwrap_or_default())
}

/// The panel, while it is open.
#[component]
pub fn social_panel(state: State) -> NodeHandle {
    // Keyed on the panel's opening, so the fields start from its view and
    // stay put when a new one is made as its name is typed.
    let turn = Memo::new(move || state.social.edit.with(|e| e.as_ref().map(|e| e.turn)));
    rsx! {
        section { class: "view-panel", aria-label: "View",
            for turn in turn.get() {
                div { key: turn, class: "panel-inner",
                    {body(__scope, state)}
                }
            }
        }
    }
}

#[component]
fn body(state: State) -> NodeHandle {
    let built_in = read(state, |e| e.built_in);
    let filters = read(state, |e| Some(e.filters_apply())).unwrap_or(true);
    let title = Memo::new(move || {
        if read(state, SocialEdit::is_new) {
            "NEW VIEW"
        } else {
            "EDIT VIEW"
        }
    });
    let places = match built_in {
        Some(kind) => rsx! {
            div { class: "panel-fixed",
                p { class: "panel-holds", {built_in_holds(kind)} }
                p { class: "panel-aside", "Built in, so the places it shows stay as they are. Make a view of your own to choose places." }
            }
        },
        None => crate::ui::social_panel_places::places_field(__scope, state),
    };
    let kinds = filters.then(|| kinds_field(__scope, state));
    let only = filters.then(|| {
        rsx! {
            div { class: "panel-field panel-query",
                span { class: "panel-name", "Only" }
                TextInput {
                    spellcheck: false,
                    size: "sm",
                    placeholder: "from:mira tag:meetup",
                    value_fn: move || read(state, |e| e.draft.filters.search.clone()),
                    oninput: move |v: String| state.change_social_edit(|e| e.draft.filters.search = v),
                }
            }
        }
    });
    // Messages is a list of people beside a conversation, however it reads.
    let read_as = (built_in != Some(BuiltInView::Messages)).then(|| {
        panel::choice(
            __scope,
            "Read as",
            vec![
                (ReadAs::Stream, "Stream"),
                (ReadAs::List, "List and reader"),
            ],
            move || read(state, |e| Some(e.draft.read_as)),
            move |value| state.change_social_edit(|e| e.draft.read_as = value),
        )
    });
    // Where replies show is a stream's: a list reads each thread whole.
    let replies = panel::choice(
        __scope,
        "Replies",
        vec![
            (SocialReplies::Threads, "In threads"),
            (SocialReplies::Stream, "In the stream"),
        ],
        move || read(state, |e| Some(e.draft.replies)),
        move |value| state.change_social_edit(|e| e.draft.replies = value),
    );
    let streams = move || read(state, |e| e.draft.read_as == ReadAs::Stream);
    let count = panel::choice(
        __scope,
        "Count",
        vec![
            (SocialCount::Unread, "Unread"),
            (SocialCount::Mentions, "Unread mentions"),
            (SocialCount::None, "No count"),
        ],
        move || read(state, |e| Some(e.draft.count)),
        move |value| state.change_social_edit(|e| e.draft.count = value),
    );
    let foot = foot(__scope, state);
    rsx! {
        div { class: "panel-parts",
            div { class: "panel-head",
                p { class: "panel-kind", {move || title.get()} }
                div { class: "panel-title",
                    TextInput {
                        spellcheck: false,
                        placeholder: "Name",
                        value_fn: move || read(state, |e| e.draft.name.clone()),
                        oninput: move |v: String| state.change_social_edit(|e| e.draft.name = v),
                        onsubmit: move || state.finish_social_edit(),
                    }
                }
            }
            div { class: "panel-body",
                p { class: "panel-group", "WHICH MESSAGES" }
                div { class: "panel-which",
                    {places}
                    {kinds}
                    {only}
                }
                p { class: "panel-group", "HOW IT SHOWS" }
                {read_as}
                div { style: {move || if streams() { "display: contents" } else { "display: none" }},
                    {replies}
                }
                {count}
            }
            // A keyed loop, not `if let` (rinch#2105).
            for error in read(state, |e| e.error.clone()) {
                p { key: error.clone(), class: "panel-trouble", role: "alert", {error.clone()} }
            }
            {foot}
        }
    }
}

/// Kinds: which kinds of message the view shows.
fn kinds_field(__scope: &mut RenderScope, state: State) -> NodeHandle {
    let chips: Vec<NodeHandle> = KINDS
        .into_iter()
        .map(|kind| {
            let name = match kind {
                ContentKind::Chat => "Chat",
                ContentKind::Memo => "Memos",
                ContentKind::Article => "Articles",
            };
            panel::toggle(
                __scope,
                name,
                move || read(state, |e| e.shows(kind)),
                move || state.change_social_edit(|e| e.toggle_kind(kind)),
            )
        })
        .collect();
    let chips = rsx! { div { class: "view-chips", {chips} } };
    panel::field(__scope, "Kinds", chips)
}

fn foot(__scope: &mut RenderScope, state: State) -> NodeHandle {
    let foot = panel::Foot {
        removal: Memo::new(move || read(state, SocialEdit::removal)),
        remove: State::remove_social_edit,
        name: Memo::new(move || read(state, |e| e.kept.name.clone())),
        changed: Memo::new(move || read(state, SocialEdit::changed)),
        undo: State::undo_social_edit,
        unnamed: Memo::new(move || read(state, |e| e.is_new() && e.unnamed())),
    };
    let done = rsx! {
        Button { variant: "filled", size: "sm", onclick: move || state.finish_social_edit(), "Done" }
    };
    panel::foot(__scope, state, foot, done)
}

#[cfg(test)]
#[path = "social_panel_tests.rs"]
mod tests;
