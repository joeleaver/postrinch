//! The list's right-click menu (design/mockups/multi-select.html). Right-click
//! a selected row and it acts on the whole selection, and says how many;
//! right-click another row and it acts on that row alone, the selection
//! kept. One menu serves every row: the row pressed tells it which
//! (list_row.rs), and `Acting::MenuRow` is what it acts on.

use postrinch_commands::{LabelChoice, ThreadAction};
use postrinch_model::EmailAddress;
use rinch::prelude::*;

use crate::picking_ui::Acting;
use crate::state::State;
use crate::ui::label_menu::{account_name, applies, choices, label_face, tick_of, toggle};
use crate::ui::list::RowId;
use crate::ui::move_menu::{Place, menu_name, move_to, places};
use crate::ui::thread_actions::{
    archive_or_restore, read_or_unread, star_or_unstar, trash_or_restore,
};

/// "3 conversations", at the menu's top.
pub(crate) fn count(rows: &[RowId]) -> String {
    let messages = rows.iter().all(|r| r.2.is_some());
    match (rows.len(), messages) {
        (1, true) => "1 message".to_owned(),
        (1, false) => "1 conversation".to_owned(),
        (n, true) => format!("{n} messages"),
        (n, false) => format!("{n} conversations"),
    }
}

/// What a menu item says for `action`, and its key.
fn says(action: &ThreadAction) -> (&'static str, &'static str) {
    match action {
        ThreadAction::Archive => ("Archive", "E"),
        ThreadAction::MoveToInbox => ("Move to inbox", "E"),
        ThreadAction::Trash => ("Move to trash", "#"),
        ThreadAction::Untrash => ("Restore from trash", "#"),
        ThreadAction::MarkRead => ("Mark read", "Shift+I"),
        ThreadAction::MarkUnread => ("Mark unread", "Shift+U"),
        ThreadAction::Star => ("Star", "S"),
        ThreadAction::Unstar => ("Unstar", "S"),
        _ => ("", ""),
    }
}

/// The menu's items that each do one action, toggling as the toolbar's do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Archive,
    Trash,
    Read,
    Star,
}

impl Item {
    fn action(self, state: State) -> ThreadAction {
        let rows = state.acting_on(Acting::MenuRow);
        match self {
            Item::Archive => archive_or_restore(state, &rows),
            Item::Trash => trash_or_restore(state),
            Item::Read => read_or_unread(state, &rows),
            Item::Star => star_or_unstar(state, &rows),
        }
    }
}

#[component]
pub fn row_menu(state: State) -> NodeHandle {
    let rows = move || state.acting_on(Acting::MenuRow);
    let several = Memo::new(move || choices(state, Acting::MenuRow, "").len() > 1);
    rsx! {
        ContextMenuDropdown {
            div { class: "row-menu-head", {move || count(&rows())} }
            {item(__scope, state, Item::Archive)}
            {item(__scope, state, Item::Trash)}
            DropdownMenuDivider {}
            {item(__scope, state, Item::Read)}
            {item(__scope, state, Item::Star)}
            DropdownMenuDivider {}
            DropdownMenuSub { label: "Label",
                for (account, labels) in choices(state, Acting::MenuRow, "") {
                    div { key: format!("{}|{labels:?}", account.key()), class: "menu-account",
                        {account_name(__scope, several, account.clone())}
                        for choice in labels.clone() {
                            div { key: format!("{choice:?}"),
                                {label_item(__scope, state, account.clone(), choice.clone())}
                            }
                        }
                    }
                }
                div { class: "label-menu-foot", {move || applies(&rows())} }
            }
            DropdownMenuSub { label: "Move to",
                for (account, list) in places(state, Acting::MenuRow) {
                    div { key: format!("{}|{list:?}", account.key()), class: "menu-account",
                        {account_name(__scope, several, account.clone())}
                        for place in list.clone() {
                            div { key: format!("{place:?}"),
                                {place_item(__scope, state, account.clone(), place.clone())}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn item(state: State, which: Item) -> NodeHandle {
    let action = Memo::new(move || which.action(state));
    rsx! {
        DropdownMenuItem {
            onclick: move || state.act_on(state.acting_on(Acting::MenuRow), action.get()),
            span { class: "row-menu-item",
                span { {move || says(&action.get()).0} }
                span { class: "row-menu-key", {move || says(&action.get()).1} }
            }
        }
    }
}

#[component]
fn label_item(state: State, account: EmailAddress, choice: LabelChoice) -> NodeHandle {
    let tick = {
        let (account, label) = (account.clone(), choice.label.clone());
        Memo::new(move || tick_of(state, Acting::MenuRow, &account, &label))
    };
    let label = choice.label.clone();
    rsx! {
        DropdownMenuItem {
            onclick: move || toggle(state, Acting::MenuRow, &account, &label),
            {label_face(__scope, tick, choice.clone())}
        }
    }
}

#[component]
fn place_item(state: State, account: EmailAddress, place: Place) -> NodeHandle {
    let name = menu_name(&place);
    rsx! {
        DropdownMenuItem {
            onclick: move || move_to(state, Acting::MenuRow, &account, &place),
            {name.clone()}
        }
    }
}

/// The menu's styles. Its target, the list's rows, keeps their layout.
pub const CSS: &str = r#"
.list > .rinch-context-menu,
.list > .rinch-context-menu > .rinch-context-menu__target {
    flex: 1; min-height: 0;
    display: flex; flex-direction: column;
}
.row-menu-head {
    padding: 4px 10px 6px;
    font-size: 12px;
    color: var(--muted);
}
.row-menu-item { flex: 1; display: flex; align-items: center; gap: 16px; }
.row-menu-key { margin-left: auto; color: var(--faint); font-size: 12px; }
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_model::ProviderThreadId;

    #[test]
    fn the_menu_says_what_it_acts_on() {
        let me = EmailAddress::parse("me@example.org").unwrap();
        let row = |id: &str| (me.clone(), ProviderThreadId(id.into()), None);
        assert_eq!(count(&[row("a")]), "1 conversation");
        assert_eq!(count(&[row("a"), row("b"), row("c")]), "3 conversations");
    }
}
