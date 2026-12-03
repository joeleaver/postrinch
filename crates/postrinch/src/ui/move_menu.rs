//! Move to (design/mockups/multi-select.html): give a label, or put back
//! in the inbox, and take out of where the conversations are listed (the
//! inbox, the label looked at, or the trash), as one action to undo. The
//! toolbar's opens from its button (key V); the right-click menu's is its
//! Move to submenu (row_menu.rs).

use postrinch_commands::{LabelChoice, ThreadAction};
use postrinch_model::EmailAddress;
use rinch::prelude::*;

use crate::picking_ui::Acting;
use crate::state::State;
use crate::ui::icons::{Icon, icon};
use crate::ui::label_menu::{account_name, choices, rows_in};

/// Where a move goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    Inbox,
    Label(LabelChoice),
}

impl Place {
    /// What the menu and the reading pane call it.
    pub(crate) fn name(&self) -> String {
        match self {
            Place::Inbox => "the inbox".to_owned(),
            Place::Label(choice) => choice.name.clone(),
        }
    }
}

/// The actions of a move to `place`, given what leaving where the rows are
/// listed takes (`State::leaving`): the place given first, then the leaving,
/// less what would take the rows out of `place` again.
pub(crate) fn move_actions(place: &Place, leaving: Vec<ThreadAction>) -> Vec<ThreadAction> {
    let (first, undoes) = match place {
        Place::Inbox => (ThreadAction::MoveToInbox, ThreadAction::Archive),
        Place::Label(choice) => (
            ThreadAction::AddLabel(choice.label.clone()),
            ThreadAction::RemoveLabel(choice.label.clone()),
        ),
    };
    std::iter::once(first)
        .chain(leaving.into_iter().filter(|a| *a != undoes))
        .collect()
}

/// Move what `acting` acts on in `account` to `place`.
pub(crate) fn move_to(state: State, acting: Acting, account: &EmailAddress, place: &Place) {
    let rows = rows_in(state, acting, account);
    let actions = move_actions(place, state.leaving());
    state.picking.moving.set(false);
    state.act_rows(rows, actions, Some(&place.name()));
}

/// The places to move what `acting` acts on to, by account: the inbox,
/// then the account's labels.
pub(crate) fn places(state: State, acting: Acting) -> Vec<(EmailAddress, Vec<Place>)> {
    choices(state, acting, "")
        .into_iter()
        .map(|(account, labels)| {
            let places = std::iter::once(Place::Inbox)
                .chain(labels.into_iter().map(Place::Label))
                .collect();
            (account, places)
        })
        .collect()
}

/// What a place is called in a menu: "Inbox", or the label's name.
pub(crate) fn menu_name(place: &Place) -> String {
    match place {
        Place::Inbox => "Inbox".to_owned(),
        Place::Label(choice) => choice.name.clone(),
    }
}

/// The toolbar's Move to button and its menu.
#[component]
pub fn move_menu(state: State) -> NodeHandle {
    let moving = state.picking.moving;
    let several = Memo::new(move || places(state, Acting::Targets).len() > 1);
    rsx! {
        Popover {
            opened_fn: move || moving.get(),
            onclose: move || moving.set(false),
            position: "bottom-start",
            width: "240px",
            PopoverTarget {
                button {
                    class: {move || if moving.get() { "icon-button open" } else { "icon-button" }},
                    title: "Move to (V)",
                    aria-label: "Move to",
                    aria-haspopup: "menu",
                    onclick: move || moving.update(|open| *open = !*open),
                    {icon(__scope, Icon::Move)}
                }
            }
            PopoverDropdown {
                div { class: "label-menu",
                    div { class: "label-choices move-choices",
                        for (account, list) in places(state, Acting::Targets) {
                            div { key: format!("{}|{list:?}", account.key()), class: "menu-account",
                                {account_name(__scope, several, account.clone())}
                                for place in list.clone() {
                                    div { key: format!("{place:?}"),
                                        {place_button(__scope, state, account.clone(), place.clone())}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn place_button(state: State, account: EmailAddress, place: Place) -> NodeHandle {
    let name = menu_name(&place);
    rsx! {
        button {
            class: "label-choice",
            role: "menuitem",
            onclick: move || move_to(state, Acting::Targets, &account, &place),
            span { class: "label-choice-name", {name.clone()} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(id: &str) -> Place {
        Place::Label(LabelChoice {
            label: id.into(),
            name: id.into(),
            color: None,
        })
    }

    #[test]
    fn moving_out_of_the_inbox_gives_the_label_and_archives() {
        assert_eq!(
            move_actions(&label("L1"), vec![ThreadAction::Archive]),
            vec![ThreadAction::AddLabel("L1".into()), ThreadAction::Archive]
        );
    }

    #[test]
    fn moving_to_the_label_looked_at_does_not_take_it_off_again() {
        let leaving = vec![
            ThreadAction::RemoveLabel("L1".into()),
            ThreadAction::RemoveLabel("L2".into()),
        ];
        assert_eq!(
            move_actions(&label("L1"), leaving),
            vec![
                ThreadAction::AddLabel("L1".into()),
                ThreadAction::RemoveLabel("L2".into())
            ]
        );
    }

    #[test]
    fn moving_to_the_inbox_from_the_trash_restores_too() {
        assert_eq!(
            move_actions(&Place::Inbox, vec![ThreadAction::Untrash]),
            vec![ThreadAction::MoveToInbox, ThreadAction::Untrash]
        );
        assert_eq!(
            move_actions(&Place::Inbox, vec![ThreadAction::Archive]),
            vec![ThreadAction::MoveToInbox],
            "from the inbox, nothing to leave"
        );
    }
}
