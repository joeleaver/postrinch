//! Keys that work anywhere in the window, outside text fields.

use rinch::prelude::*;

use crate::state::{State, View};
use crate::ui::list::row_ids;
use crate::ui::thread_actions;
use postrinch_commands::{Start, ThreadAction};

/// Listen for the window's keys: j and k (or the arrows) move through the
/// list, and with Shift select a range; Ctrl+Z undoes; Escape closes a
/// social message's menu (from a text field too) or steps back out of a
/// search, Settings, a selection or an open thread; and Gmail's keys act on
/// the open thread or the ones selected (see [`act`]).
pub fn listen(root: NodeHandle, state: State) {
    on_app_key(move |key: &KeyEventData| {
        // The question about quitting, or about trashing several, has the
        // window: nothing under it steps back or acts on a thread, and
        // Escape answers it.
        if state.closing.asking.get().is_some() || state.picking.trashing.with(Option::is_some) {
            return false;
        }
        let in_field = root
            .active_element()
            .and_then(|el| el.tag_name())
            .is_some_and(|t| t == "input" || t == "textarea");
        if key.is_down() && state.full_key(&key.key) {
            return true;
        }
        // Escape in the list's filter box clears it.
        let in_filter = root
            .active_element()
            .and_then(|el| el.get_attribute("id"))
            .is_some_and(|id| id == crate::ui::list_bar::FILTER_ID);
        if key.is_down() && in_filter && key.key == "Escape" {
            state.filter_list(String::new());
            return true;
        }
        if key.is_down() && key.key == "Escape" && state.escape_social_menu() {
            return true;
        }
        // An open menu's keys are its own: rinch's menus listen for keys
        // as this does, but were registered after it (rinch#3090).
        if menu_open(state) {
            return false;
        }
        if !key.is_down() || in_field || key.alt {
            return false;
        }
        // Ctrl+Z (Cmd+Z) takes back the newest action on mail.
        if key.ctrl || key.meta {
            return key.key.eq_ignore_ascii_case("z") && !key.shift && undo(state);
        }
        match key.key.as_str() {
            "J" | "ArrowDown" if key.shift => extend(state, 1),
            "K" | "ArrowUp" if key.shift => extend(state, -1),
            "j" | "ArrowDown" => step(state, 1),
            "k" | "ArrowUp" => step(state, -1),
            "Escape" => back(state),
            key => act(state, key),
        }
    });
}

/// Whether one of the list's menus is open: the order menu, the right-click
/// menu, or the toolbar's Label or Move to menu. Its keys are its own, and
/// a shortcut under it would act behind it (a trash question over the
/// right-click menu, say).
fn menu_open(state: State) -> bool {
    state.ordering.get()
        || state.picking.menu_open.get()
        || state.labelling.get()
        || state.picking.moving.get()
}

/// Open the next (`by` = 1) or previous (-1) thread in the list, letting
/// go of a selection.
fn step(state: State, by: isize) -> bool {
    if state.view.get() != View::Mail {
        return false;
    }
    let rows = row_ids(state);
    if rows.is_empty() {
        return false;
    }
    // From the open row, or from where a selection's range began.
    let current = state
        .selected
        .get()
        .or_else(|| state.picking_anchor())
        .and_then(|chosen| rows.iter().position(|r| *r == chosen));
    let next = match current {
        Some(i) => (i as isize + by).clamp(0, rows.len() as isize - 1) as usize,
        None => 0,
    };
    state.select(Some(rows[next].clone()));
    true
}

/// Step back: out of Settings; in Social, out of the panel open in the right
/// pane; in Mail, out of the view panel (both panels' changes kept), let go
/// of several selected, out of a search, or close the open thread.
fn back(state: State) -> bool {
    if state.view.get() == View::Settings {
        state.view.set(View::Mail);
    } else if state.view.get() == View::Social {
        return state.escape_social_panel();
    } else if state.view.get() != View::Mail {
        // Mail's panel, search and open thread are not shown: they stay.
        return false;
    } else if state.view_edit.get().is_some() {
        state.finish_edit();
    } else if state.let_go() {
        // Several were selected: Escape lets go of them first.
    } else if state.search.get().is_some() {
        state.close_search();
    } else if state.selected.get().is_some() {
        state.select(None);
    } else {
        return false;
    }
    true
}

/// Gmail's keys: c writes new mail; for the open thread, r replies, a
/// replies to all and f forwards; for it or the ones selected, e archives
/// (or moves back to the inbox), # trashes (or restores, in the trash),
/// Shift+U marks unread and Shift+I read, s stars or unstars, l opens the
/// label menu and v the Move to menu.
fn act(state: State, key: &str) -> bool {
    if state.view.get() != View::Mail || state.composing.get().is_some() {
        return false;
    }
    if key == "c" {
        state.write(Start::New);
        return true;
    }
    let rows = state.targets();
    if rows.is_empty() {
        return false;
    }
    let start = match key {
        "r" => Some(Start::Reply),
        "a" => Some(Start::ReplyAll),
        "f" => Some(Start::Forward),
        _ => None,
    };
    if let Some(start) = start {
        // Answers are to the open conversation, never a batch.
        if state.selected.get().is_none() {
            return false;
        }
        state.write(start);
        return true;
    }
    let action = match key {
        "e" => thread_actions::archive_or_restore(state, &rows),
        "#" => thread_actions::trash_or_restore(state),
        "U" => ThreadAction::MarkUnread,
        "I" => ThreadAction::MarkRead,
        "s" => thread_actions::star_or_unstar(state, &rows),
        "l" => {
            state.labelling.set(true);
            return true;
        }
        "v" => {
            state.picking.moving.set(true);
            return true;
        }
        _ => return false,
    };
    state.act_on(rows, action);
    true
}

/// Shift+↓ or Shift+↑ (Shift+J, Shift+K): grow or shrink the selection's
/// range.
fn extend(state: State, by: isize) -> bool {
    state.view.get() == View::Mail && state.extend_picking(by)
}

/// Ctrl+Z: take back the newest action, in Mail.
fn undo(state: State) -> bool {
    state.view.get() == View::Mail && state.composing.get().is_none() && state.undo_last()
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
