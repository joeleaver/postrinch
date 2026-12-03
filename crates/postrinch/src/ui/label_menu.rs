//! The label menu (the LabelMenu mockup, with design/mockups/multi-select.html
//! for several conversations): every label of the accounts of what it acts
//! on, ticked where all of them have it, half-ticked where some do. A click
//! gives the label to all of them, or takes it off all of them when all
//! have it. The toolbar's opens from its button with a filter; the
//! right-click menu's is its Label submenu (row_menu.rs).

use postrinch_commands::{LabelChoice, ThreadAction};
use postrinch_model::{EmailAddress, ThreadSummary};
use rinch::prelude::*;

use crate::picking_ui::Acting;
use crate::state::State;
use crate::ui::icons::{Icon, icon};
use crate::ui::list::RowId;

/// How many of the conversations a menu acts on have a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tick {
    None,
    Some,
    All,
}

/// Whether `label` is on none, some or all of `summaries`.
pub(crate) fn tick(summaries: &[ThreadSummary], label: &str) -> Tick {
    let have = summaries
        .iter()
        .filter(|s| s.labels.iter().any(|l| l == label))
        .count();
    match have {
        0 => Tick::None,
        n if n == summaries.len() => Tick::All,
        _ => Tick::Some,
    }
}

/// What a click on a label does to conversations where it shows `tick`.
pub(crate) fn label_action(tick: Tick, label: &str) -> ThreadAction {
    match tick {
        Tick::All => ThreadAction::RemoveLabel(label.to_owned()),
        _ => ThreadAction::AddLabel(label.to_owned()),
    }
}

/// The rows `acting` acts on that are in `account`.
pub(crate) fn rows_in(state: State, acting: Acting, account: &EmailAddress) -> Vec<RowId> {
    state
        .acting_on(acting)
        .into_iter()
        .filter(|r| r.0 == *account)
        .collect()
}

/// The accounts of what `acting` acts on, each with its labels whose names
/// contain `filter`, ignoring case. Accounts with none to show are left out.
pub(crate) fn choices(
    state: State,
    acting: Acting,
    filter: &str,
) -> Vec<(EmailAddress, Vec<LabelChoice>)> {
    let filter = filter.trim().to_lowercase();
    let rows = state.acting_on(acting);
    state.label_choices.with(|all| {
        all.iter()
            .filter(|(account, _)| rows.iter().any(|r| r.0 == *account))
            .map(|(account, labels)| {
                let labels = labels
                    .iter()
                    .filter(|c| c.name.to_lowercase().contains(&filter))
                    .cloned()
                    .collect();
                (account.clone(), labels)
            })
            .filter(|(_, labels): &(EmailAddress, Vec<LabelChoice>)| !labels.is_empty())
            .collect()
    })
}

/// "Applies to all 3 conversations.", under the labels.
pub(crate) fn applies(rows: &[RowId]) -> String {
    let messages = rows.iter().all(|r| r.2.is_some());
    match (rows.len(), messages) {
        (1, true) => "Applies to this message.".to_owned(),
        (1, false) => "Applies to the whole conversation.".to_owned(),
        (n, true) => format!("Applies to all {n} messages."),
        (n, false) => format!("Applies to all {n} conversations."),
    }
}

/// A label's tick for what `acting` acts on in `account`, as shown.
pub(crate) fn tick_of(state: State, acting: Acting, account: &EmailAddress, label: &str) -> Tick {
    tick(&state.summaries(&rows_in(state, acting, account)), label)
}

/// Give `label` to what `acting` acts on in `account`, or take it off.
pub(crate) fn toggle(state: State, acting: Acting, account: &EmailAddress, label: &str) {
    let action = label_action(tick_of(state, acting, account, label), label);
    state.act_rows(rows_in(state, acting, account), vec![action], None);
}

/// The toolbar's label button and its menu.
#[component]
pub fn label_menu(state: State) -> NodeHandle {
    let filter = Signal::new(String::new());
    let several = Memo::new(move || choices(state, Acting::Targets, &filter.get()).len() > 1);
    rsx! {
        Popover {
            opened_fn: move || state.labelling.get(),
            onclose: move || {
                state.labelling.set(false);
                filter.set(String::new());
            },
            // The button is at the list's left: the menu opens rightward.
            position: "bottom-start",
            width: "280px",
            PopoverTarget {
                button {
                    class: {move || if state.labelling.get() { "icon-button open" } else { "icon-button" }},
                    title: "Label (L)",
                    aria-label: "Label",
                    aria-haspopup: "menu",
                    onclick: move || state.labelling.update(|open| *open = !*open),
                    {icon(__scope, Icon::Label)}
                }
            }
            PopoverDropdown {
                div { class: "label-menu",
                    input {
                        spellcheck: "false",
                        class: "label-filter",
                        placeholder: "Find a label",
                        aria-label: "Find a label",
                        value: {move || filter.get()},
                        oninput: move |value: String| filter.set(value),
                    }
                    div { class: "label-choices",
                        for (account, labels) in choices(state, Acting::Targets, &filter.get()) {
                            div { key: format!("{}|{labels:?}", account.key()), class: "menu-account",
                                {account_name(__scope, several, account.clone())}
                                for choice in labels.clone() {
                                    div { key: format!("{choice:?}"),
                                        {label_choice(__scope, state, account.clone(), choice.clone())}
                                    }
                                }
                            }
                        }
                        if choices(state, Acting::Targets, &filter.get()).is_empty() {
                            div { class: "label-none", "No label matches." }
                        }
                    }
                    div { class: "label-menu-foot", {move || applies(&state.targets())} }
                }
            }
        }
    }
}

/// An account's address over its labels, while the menu shows several
/// accounts. `shown` follows the menu: a heading is kept while what the
/// menu acts on changes, and a second account can join later.
#[component]
pub(crate) fn account_name(shown: Memo<bool>, account: EmailAddress) -> NodeHandle {
    let name = account.to_string();
    rsx! {
        div {
            class: "menu-account-name",
            style: {move || if shown.get() { "" } else { "display: none" }},
            {name.clone()}
        }
    }
}

#[component]
fn label_choice(state: State, account: EmailAddress, choice: LabelChoice) -> NodeHandle {
    let tick = {
        let (account, label) = (account.clone(), choice.label.clone());
        Memo::new(move || tick_of(state, Acting::Targets, &account, &label))
    };
    let label = choice.label.clone();
    rsx! {
        button {
            class: "label-choice",
            role: "menuitemcheckbox",
            aria-checked: {move || match tick.get() {
                Tick::All => "true",
                Tick::Some => "mixed",
                Tick::None => "false",
            }},
            onclick: move || toggle(state, Acting::Targets, &account, &label),
            {label_face(__scope, tick, choice.clone())}
        }
    }
}

/// A label's box, colour and name, in either menu.
#[component]
pub(crate) fn label_face(tick: Memo<Tick>, choice: LabelChoice) -> NodeHandle {
    let dot = choice
        .color
        .clone()
        .map(|c| format!("background: {c}"))
        .unwrap_or_else(|| "background: var(--muted)".into());
    rsx! {
        span { class: "label-face",
            span {
                class: {move || match tick.get() {
                    Tick::None => "label-box",
                    _ => "label-box ticked",
                }},
                svg {
                    xmlns: "http://www.w3.org/2000/svg",
                    viewBox: "0 0 24 24",
                    width: "12",
                    height: "12",
                    fill: "none",
                    stroke: "currentColor",
                    stroke-width: "3",
                    stroke-linecap: "round",
                    stroke-linejoin: "round",
                    aria-hidden: "true",
                    path { d: {move || match tick.get() {
                        Tick::Some => "M6 12h12",
                        _ => "M5 12l5 5 9-10",
                    }} }
                }
            }
            span { class: "dot", style: {dot.clone()} }
            span { class: "label-choice-name", {choice.name.clone()} }
        }
    }
}

/// The label menus' styles.
pub const CSS: &str = r#"
.label-menu { display: flex; flex-direction: column; }
.label-filter {
    margin: 10px;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--field);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
}
.label-filter:focus { border-color: var(--accent); outline: none; }
.label-choices {
    display: flex; flex-direction: column;
    padding: 0 6px 6px;
    max-height: 250px;
    overflow-y: auto;
}
.menu-account { display: flex; flex-direction: column; }
.menu-account-name { padding: 6px 8px 2px; font-size: 11.5px; color: var(--muted); }
.label-choice {
    display: flex; align-items: center;
    height: 34px; padding: 0 8px;
    border: 0; border-radius: 6px;
    background: transparent;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
}
.label-choice:hover { background: var(--row-hover); }
.label-face { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; }
.label-box {
    width: 16px; height: 16px; flex-shrink: 0;
    display: flex; align-items: center; justify-content: center;
    border: 1px solid var(--field);
    border-radius: 4px;
    color: transparent;
}
.label-box.ticked { background: var(--accent); border-color: var(--accent); color: #ffffff; }
.label-choice-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.label-none { padding: 8px; color: var(--muted); }
.label-menu-foot { padding: 8px 12px; border-top: 1px solid var(--line-soft); font-size: 12px; color: var(--muted); }
"#;

#[cfg(test)]
#[path = "label_menu_tests.rs"]
mod tests;
