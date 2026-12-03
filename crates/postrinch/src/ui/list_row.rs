//! One row of the thread list: who, the subject, its labels and snippet.
//! A click opens it, Ctrl-click and Shift-click select (picking_ui.rs),
//! and a press with the right button tells the list's one right-click
//! menu which row it is about (row_menu.rs).

use postrinch_model::ThreadSummary;
use rinch::prelude::*;

use crate::dates;
use crate::state::State;
use crate::ui::account_color;
use crate::ui::list::{RowId, account_index, find_row};

/// A row: its thread as now loaded, with pending actions on it applied.
#[component]
pub fn row(
    state: State,
    id: RowId,
    picked: Memo<Vec<RowId>>,
    anchor: Memo<Option<RowId>>,
) -> NodeHandle {
    let first = find_row(state, &id);
    let Some(first) = first else {
        return rsx! { div {} };
    };
    let thread = {
        let id = id.clone();
        let last = std::cell::RefCell::new(first);
        Memo::new(move || {
            if let Some(found) = find_row(state, &id) {
                *last.borrow_mut() = found;
            }
            last.borrow().clone()
        })
    };
    let summary = move || thread.get().summary;
    let chosen = id.clone();
    let answering = id.clone();
    let color = move || account_index(state.sidebar.get().as_ref(), &summary()).map(account_color);
    rsx! {
        div {
            class: {move || {
                let mut class = String::from("row");
                if summary().unread_count > 0 { class.push_str(" unread"); }
                if summary().replied_last.is_some() { class.push_str(" mine"); }
                if state.selected.get().as_ref() == Some(&chosen) { class.push_str(" chosen"); }
                if picked.get().contains(&chosen) { class.push_str(" picked"); }
                if anchor.get().as_ref() == Some(&chosen) { class.push_str(" cursor"); }
                class
            }},
            onclick: {
                let id = id.clone();
                move || state.click_row(id.clone())
            },
            // The right-click menu is the list's (row_menu.rs): tell it
            // which row it opens on.
            onmousedown: move || {
                if get_click_context().button == MouseButton::Right {
                    state.picking.menu_row.set(Some(id.clone()));
                }
            },
            div { class: "row-top",
                span {
                    class: "dot",
                    style: {move || match color() {
                        Some(c) => format!("background: {c}"),
                        None => "display: none".to_owned(),
                    }},
                }
                span { class: "who", {move || people(&summary())} }
                span {
                    class: "thread-count",
                    style: {move || shown(summary().message_count > 1)},
                    {move || summary().message_count.to_string()}
                }
                span {
                    class: "attachment",
                    title: "Has attachments",
                    style: {move || shown(summary().has_attachments)},
                    "📎"
                }
                span { class: "when", {move || dates::short(summary().latest, &dates::now())} }
                {row_answers(__scope, state, answering.clone())}
            }
            div { class: "subject", {move || or_none(&summary().subject, "(no subject)")} }
            div { class: "row-bottom",
                for chip in thread.get().chips {
                    span {
                        key: format!("{chip:?}"),
                        class: "label-chip",
                        title: "Show only this label's mail here",
                        onclick: {
                            let term = chip.search.clone();
                            move || state.edit_with(term.clone())
                        },
                        style: {match &chip.color {
                            Some(c) => format!("border-color: {c}; color: {c}"),
                            None => String::new(),
                        }},
                        {chip.name.clone()}
                    }
                }
                span {
                    class: "found-by",
                    style: {move || shown(thread.get().remote)},
                    "found on the server"
                }
                span { class: "snippet",
                    {move || match thread.get().excerpt {
                        Some(e) => e.before,
                        None => summary().snippet,
                    }}
                    mark {
                        style: {move || shown(thread.get().excerpt.is_some())},
                        {move || thread.get().excerpt.map(|e| e.hit).unwrap_or_default()}
                    }
                    {move || thread.get().excerpt.map(|e| e.after).unwrap_or_default()}
                }
            }
        }
    }
}

/// Reply, Reply all and Forward for a row, shown in place of its date
/// while the pointer is on it: they answer its latest message (its one
/// message, listed a message at a time) without opening it.
#[component]
fn row_answers(state: State, id: RowId) -> NodeHandle {
    use crate::ui::icons::{Icon, icon};
    use postrinch_commands::Start;
    let (reply, all, forward) = (id.clone(), id.clone(), id);
    rsx! {
        span { class: "answer-icons",
            button { class: "answer-icon", title: "Reply", aria-label: "Reply",
                onclick: move || state.answer_row(Start::Reply, &reply),
                {icon(__scope, Icon::Reply)}
            }
            button { class: "answer-icon", title: "Reply all", aria-label: "Reply all",
                onclick: move || state.answer_row(Start::ReplyAll, &all),
                {icon(__scope, Icon::ReplyAll)}
            }
            button { class: "answer-icon", title: "Forward", aria-label: "Forward",
                onclick: move || state.answer_row(Start::Forward, &forward),
                {icon(__scope, Icon::Forward)}
            }
        }
    }
}

/// A style that hides an element unless `show`.
fn shown(show: bool) -> &'static str {
    if show { "" } else { "display: none" }
}

/// Who a thread is between, by first name where there is one, leaving out
/// the account's own address unless it is all there is.
pub(crate) fn people(summary: &ThreadSummary) -> String {
    if let Some(answered) = &summary.replied_last {
        let names: Vec<String> = answered.iter().map(|m| m.display_name()).collect();
        return format!("↩ You, to {}", listed(&names));
    }
    let me = summary.account.key();
    let others: Vec<String> = summary
        .participants
        .iter()
        .filter(|m| m.address.key() != me)
        .map(|m| m.display_name())
        .collect();
    if others.is_empty() {
        return "me".to_owned();
    }
    listed(&others)
}

/// Names joined, the first two and how many more past three.
fn listed(names: &[String]) -> String {
    match names.len() {
        0..=3 => names.join(", "),
        n => format!("{}, {} and {} more", names[0], names[1], n - 2),
    }
}

pub(crate) fn or_none(text: &str, none: &str) -> String {
    if text.trim().is_empty() {
        none.to_owned()
    } else {
        text.to_owned()
    }
}
