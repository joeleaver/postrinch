//! What the panels in the right pane share, Mail's view panel and Social's
//! view and group panels: their head, body and fields, the chips that
//! choose, and the view panels' foot.

use rinch::prelude::*;

use crate::edit_saves::Removal;
use crate::state::State;

/// A field: its name, and what is under it.
pub(crate) fn field(
    __scope: &mut RenderScope,
    label: &'static str,
    inner: NodeHandle,
) -> NodeHandle {
    rsx! {
        div { class: "panel-field",
            span { class: "panel-name", {label} }
            {inner}
        }
    }
}

/// A row of chips of which one is chosen: the one that is `now`.
pub(crate) fn choice<T: Copy + PartialEq + 'static>(
    __scope: &mut RenderScope,
    label: &'static str,
    choices: Vec<(T, &'static str)>,
    now: impl Fn() -> Option<T> + Copy + 'static,
    set: impl Fn(T) + Copy + 'static,
) -> NodeHandle {
    let chips: Vec<NodeHandle> = choices
        .into_iter()
        .map(|(value, name)| {
            let on = move || now() == Some(value);
            rsx! {
                button {
                    class: {move || if on() { "view-chip on" } else { "view-chip" }},
                    role: "radio",
                    aria-checked: {move || if on() { "true" } else { "false" }},
                    onclick: move || set(value),
                    {name}
                }
            }
        })
        .collect();
    let chips = rsx! {
        div { class: "view-chips", role: "radiogroup", aria-label: label, {chips} }
    };
    field(__scope, label, chips)
}

/// A chip that is on or off.
pub(crate) fn toggle(
    __scope: &mut RenderScope,
    name: &'static str,
    on: impl Fn() -> bool + Copy + 'static,
    change: impl Fn() + Copy + 'static,
) -> NodeHandle {
    rsx! {
        button {
            class: {move || if on() { "view-chip on" } else { "view-chip" }},
            aria-pressed: {move || if on() { "true" } else { "false" }},
            onclick: change,
            {name}
        }
    }
}

/// A view panel's foot: what it says, and what its buttons do.
pub(crate) struct Foot {
    /// What the left button does to the view, if anything.
    pub removal: Memo<Option<Removal>>,
    pub remove: fn(State),
    /// The view's name, for asking before it is deleted.
    pub name: Memo<String>,
    /// Whether there is something to undo.
    pub changed: Memo<bool>,
    pub undo: fn(State),
    /// Whether it is a view not made for want of a name.
    pub unnamed: Memo<bool>,
}

/// Delete (or put back) on the left; Undo changes, then `close`'s buttons,
/// on the right. Changes keep themselves, so there is nothing to save.
pub(crate) fn foot(
    __scope: &mut RenderScope,
    state: State,
    foot: Foot,
    close: NodeHandle,
) -> NodeHandle {
    let Foot {
        removal,
        remove,
        name,
        changed,
        undo,
        unnamed,
    } = foot;
    let confirming = Signal::new(false);
    rsx! {
        div { class: "panel-foot",
            button {
                class: "panel-remove",
                style: {move || if removal.get().is_some() && !confirming.get() { "" } else { "display: none" }},
                onclick: move || match removal.get() {
                    // Deleting can't be taken back: it asks first.
                    Some(Removal::Delete) => confirming.set(true),
                    _ => remove(state),
                },
                {move || removal.get().map(Removal::label).unwrap_or_default()}
            }
            div {
                class: "panel-confirm",
                style: {move || if confirming.get() { "" } else { "display: none" }},
                span { class: "panel-ask", {move || format!("Delete \u{201c}{}\u{201d}? This can\u{2019}t be undone.", name.get())} }
                Button { variant: "default", size: "sm", onclick: move || confirming.set(false), "Keep it" }
                Button { variant: "filled", size: "sm", color: "red", onclick: move || remove(state), "Delete" }
            }
            span {
                class: "panel-note",
                style: {move || if unnamed.get() { "" } else { "display: none" }},
                "Give it a name to make it."
            }
            span { class: "spacer" }
            div {
                style: {move || if confirming.get() { "display: none" } else { "display: contents" }},
                button {
                    class: "panel-undo",
                    style: {move || if changed.get() { "" } else { "display: none" }},
                    onclick: move || undo(state),
                    "Undo changes"
                }
                {close}
            }
        }
    }
}

pub const CSS: &str = r#"
.view-panel { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--surface); }
.panel-inner { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.panel-parts { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.panel-which { display: flex; flex-direction: column; gap: 8px; }
.panel-head { padding: 12px 24px 14px; border-bottom: 1px solid var(--line-soft); display: flex; flex-direction: column; gap: 6px; }
.panel-fixed { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; font-size: 13px; color: var(--muted); }
.panel-fixed p { margin: 0; }
.panel-fixed .panel-holds { color: var(--ink); }
.panel-kind { margin: 0; font-size: 11px; font-weight: 600; letter-spacing: 0.06em; color: var(--muted); }
.panel-title .rinch-text-input__input { height: 38px; font-size: 17px; font-weight: 600; }
.view-panel .rinch-text-input__input { min-height: 32px; }
.panel-body { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 24px 16px; display: flex; flex-direction: column; gap: 8px; }
.panel-group { margin: 12px 0 2px; padding-top: 12px; border-top: 1px solid var(--line-soft); font-size: 11px; font-weight: 600; letter-spacing: 0.06em; color: var(--muted); }
.panel-group:first-child { border-top: 0; padding-top: 0; }
.panel-field { display: grid; grid-template-columns: 120px minmax(0, 1fr); align-items: center; gap: 12px; min-height: 32px; }
.panel-name { font-size: 13px; color: var(--ink-2); }
.panel-query .rinch-text-input__input { font-family: "IBM Plex Mono", ui-monospace, monospace; font-size: 12px; }
.panel-trouble { margin: 0; padding: 8px 24px; background: var(--warn-bg); color: var(--trouble); font-size: 13px; border-top: 1px solid var(--warn-line); }
.panel-foot { display: flex; align-items: center; gap: 8px; padding: 12px 24px; border-top: 1px solid var(--line); }
.panel-foot .spacer { flex: 1; }
.panel-remove { border: 0; background: transparent; padding: 0 4px; color: var(--danger); font: inherit; font-size: 13px; cursor: pointer; }
.panel-remove:hover { text-decoration: underline; }
.panel-confirm { display: flex; align-items: center; gap: 8px; font-size: 13px; color: var(--ink-2); }
.panel-ask { min-width: 0; overflow-wrap: anywhere; }
.panel-confirm .rinch-button { flex-shrink: 0; }
.panel-note { font-size: 13px; color: var(--muted); }
.panel-undo { border: 0; background: transparent; padding: 0 6px; color: var(--ink-2); font: inherit; font-size: 13px; cursor: pointer; }
.panel-undo:hover { text-decoration: underline; }
.view-chips { display: flex; flex-wrap: wrap; gap: 6px; }
.view-chip {
    height: 28px; padding: 0 12px;
    display: flex; align-items: center; gap: 6px;
    border: 1px solid var(--field); border-radius: 14px;
    background: transparent; color: var(--ink-2);
    font: inherit; font-size: 13px; cursor: pointer;
}
.view-chip:hover { background: var(--hover); }
.view-chip.on { border-color: var(--notice-line); background: var(--accent-tint); color: var(--accent-ink); }
"#;
