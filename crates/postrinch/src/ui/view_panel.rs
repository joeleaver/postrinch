//! The view panel, after the "one pencil, one panel" mockup: everything
//! about a view in one place, opened by the pencil on its row (or + for a
//! new view, or the pencil on a search's row). It stands where the reader
//! does, so the list beside it shows the view as changed. Which mail it
//! shows is in view_panel_mail.rs; here are how it shows, how the
//! sidebar lists it, and its foot. Its order is only in the list bar
//! (list_order.rs).

use postrinch_commands::built_in_holds;
use postrinch_model::{SavedView, ViewCount, ViewRows};
use rinch::prelude::*;

use crate::edit_saves::Removal;
use crate::state::State;
use crate::ui::panel;
use crate::view_edit::{Editing, ViewEdit};

/// How the sidebar lists a view, as one choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listed {
    Always,
    WhenItHasMail,
    Hidden,
}

fn listed(view: &SavedView) -> Listed {
    match (view.hidden, view.hide_when_empty) {
        (true, _) => Listed::Hidden,
        (false, true) => Listed::WhenItHasMail,
        (false, false) => Listed::Always,
    }
}

fn set_listed(view: &mut SavedView, to: Listed) {
    view.hidden = to == Listed::Hidden;
    view.hide_when_empty = to == Listed::WhenItHasMail;
}

/// The panel's view as changed so far, read by `f`.
pub(crate) fn read<T: Default>(state: State, f: impl FnOnce(&ViewEdit) -> T) -> T {
    state
        .view_edit
        .with(|e| e.as_ref().map(f).unwrap_or_default())
}

/// A row of chips of which one is chosen, of the panel's view.
pub(crate) fn choice<T: Copy + PartialEq + 'static>(
    __scope: &mut RenderScope,
    state: State,
    label: &'static str,
    choices: Vec<(T, &'static str)>,
    get: impl Fn(&SavedView) -> T + Copy + 'static,
    set: fn(&mut SavedView, T),
) -> NodeHandle {
    panel::choice(
        __scope,
        label,
        choices,
        move || read(state, |e| Some(get(&e.draft))),
        move |value| state.change_edit(move |v| set(v, value)),
    )
}

/// The panel, while it is open.
#[component]
pub fn view_panel(state: State) -> NodeHandle {
    rsx! {
        section { class: "view-panel", aria-label: "View",
            // Keyed on the view, so the fields start from it (and stay put
            // when a new view is made as its name is typed).
            for key in state.view_edit.get().map(|e| e.draft.key) {
                div { key: key.clone(), class: "panel-inner",
                    {body(__scope, state)}
                }
            }
        }
    }
}

#[component]
fn body(state: State) -> NodeHandle {
    let kind = read(state, |e| Some(e.kind)).unwrap_or(Editing::View);
    let title = Memo::new(move || match read(state, |e| Some(e.kind)) {
        Some(Editing::New) => "NEW VIEW",
        Some(Editing::Search) => "SEARCH",
        _ => "EDIT VIEW",
    });
    let rows = choice(
        __scope,
        state,
        "Show",
        vec![
            (ViewRows::Conversations, "Conversations"),
            (ViewRows::Messages, "One message at a time"),
        ],
        // A view that hasn't chosen shows as Settings › Reading says.
        move |v| v.rows.unwrap_or_else(|| state.default_rows()),
        |v, r| v.rows = Some(r),
    );
    let counts = choice(
        __scope,
        state,
        "Count",
        vec![
            (ViewCount::Unread, "Unread"),
            (ViewCount::All, "Everything in it"),
            (ViewCount::None, "No count"),
        ],
        |v| v.count,
        |v, c| v.count = c,
    );
    let listing = choice(
        __scope,
        state,
        "In the sidebar",
        vec![
            (Listed::Always, "Always"),
            (Listed::WhenItHasMail, "Only when it has mail"),
            (Listed::Hidden, "Hidden"),
        ],
        listed,
        set_listed,
    );
    // What mail a built-in view shows is fixed: the panel says what it
    // holds instead.
    let key = read(state, |e| Some(e.draft.key.clone())).unwrap_or_default();
    let built = state.views.with(|v| {
        v.iter()
            .find(|e| e.view.key == key)
            .and_then(|e| e.original.as_ref())
            .map(|o| built_in_holds(&key, &o.name))
    });
    let fixed = built.is_some();
    let said = built.unwrap_or_default();
    let name_hint = match kind {
        Editing::Search => "Name it to keep it as a view",
        _ => "Name",
    };
    rsx! {
        div { class: "panel-parts",
        // The view's name heads the panel, as it heads the list.
        div { class: "panel-head",
            p { class: "panel-kind", {move || title.get()} }
            div { class: "panel-title",
                TextInput {
                    spellcheck: false,
                    placeholder: name_hint,
                    value_fn: move || read(state, |e| e.draft.name.clone()),
                    oninput: move |v: String| state.change_edit(|view| view.name = v),
                    onsubmit: move || if kind == Editing::Search { state.keep_search() } else { state.finish_edit() },
                }
            }
        }
        div { class: "panel-body",
            p { class: "panel-group", "WHICH MAIL" }
            div { class: "panel-fixed", style: {if fixed { "" } else { "display: none" }},
                p { class: "panel-holds", {said} }
                p { class: "panel-aside", "Built in, so the mail it shows stays as it is. Make a view of your own to show other mail." }
            }
            div { style: {if fixed { "display: none" } else { "" }},
                {crate::ui::view_panel_mail::which_mail(__scope, state)}
            }
            p { class: "panel-group", "HOW IT SHOWS" }
            {rows}
            {counts}
            {listing}
        }
        // A keyed loop, not `if let` (rinch#2105).
        for error in read(state, |e| e.error.clone()) {
            p { key: error.clone(), class: "panel-trouble", {error.clone()} }
        }
        {footer(__scope, state)}
        }
    }
}

/// The foot: Done on the right, or a search's Close and Keep as view.
#[component]
fn footer(state: State) -> NodeHandle {
    let kind = Memo::new(move || read(state, |e| Some(e.kind)).unwrap_or(Editing::View));
    // A built-in view that is as it first was has nothing to put back.
    let removal = Memo::new(move || {
        if kind.get() != Editing::View {
            return None;
        }
        let entry = state.saved_view()?;
        match &entry.original {
            None => Some(Removal::Delete),
            Some(original) if *original != entry.view => Some(Removal::PutBack),
            Some(_) => None,
        }
    });
    let foot = panel::Foot {
        removal,
        remove: State::remove_edited,
        name: Memo::new(move || read(state, |e| e.draft.name.clone())),
        changed: Memo::new(move || read(state, |e| e.changed())),
        undo: State::undo_edit,
        unnamed: Memo::new(move || {
            read(state, |e| {
                e.kind == Editing::New && e.draft.name.trim().is_empty()
            })
        }),
    };
    let searching = move || kind.get() == Editing::Search;
    let close = rsx! {
        div { style: "display: contents",
            div { style: {move || if searching() { "display: contents" } else { "display: none" }},
                Button { variant: "default", size: "sm", onclick: move || state.finish_edit(), "Close" }
                Button { variant: "filled", size: "sm", onclick: move || state.keep_search(), "Keep as view" }
            }
            div { style: {move || if searching() { "display: none" } else { "display: contents" }},
                Button { variant: "filled", size: "sm", onclick: move || state.finish_edit(), "Done" }
            }
        }
    };
    panel::foot(__scope, state, foot, close)
}
