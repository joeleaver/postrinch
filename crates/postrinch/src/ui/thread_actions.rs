//! The toolbar over the list, after the Main mockup's reader header and
//! design/mockups/multi-select.html: archive (or back to the inbox), trash
//! (or restore), mark read or unread, then the label menu (label_menu.rs),
//! Move to (move_menu.rs) and the star. They act on the selection, or the
//! open conversation when nothing is selected (`State::targets`).

use postrinch_commands::{Folder, ThreadAction};
use postrinch_model::{EmailAddress, SystemLabel, ThreadSummary};
use rinch::prelude::*;

use crate::changes::patch;
use crate::state::State;
use crate::ui::icons::{Icon, icon};
use crate::ui::list::RowId;

/// The open row's summary (its conversation, or the one message open), with
/// the pending actions that reach it applied.
pub fn open_summary(state: State) -> Option<ThreadSummary> {
    let thread = state.thread.get()?;
    let row = state.selected.get()?;
    let mut summary = match &row.2 {
        Some(id) => ThreadSummary::from_messages(thread.messages.iter().filter(|m| &m.id == id))?,
        None => thread.summary,
    };
    state.pending.with(|p| {
        for change in p.iter().filter(|c| c.covers(&row)) {
            patch(&mut summary, &change.action);
        }
    });
    Some(summary)
}

/// The provider's id for an account's inbox, from the sidebar.
fn inbox_of(state: State, account: &EmailAddress) -> Option<String> {
    state.sidebar.with(|s| {
        let found = s
            .as_ref()?
            .accounts
            .iter()
            .find(|a| a.account.address == *account)?;
        match &found.inbox.folder {
            Folder::Label { label, .. } => Some(label.clone()),
            Folder::Everywhere(_) => None,
        }
    })
}

/// Whether a conversation is in its account's inbox.
fn in_inbox(state: State, summary: &ThreadSummary) -> bool {
    inbox_of(state, &summary.account).is_some_and(|inbox| summary.labels.contains(&inbox))
}

/// Whether the person is looking at the trash.
fn in_trash(state: State) -> bool {
    state.shows_label(SystemLabel::Trash)
}

/// Archive while any of `rows` is in the inbox, else back to the inbox:
/// what `e` and the first button do.
pub fn archive_or_restore(state: State, rows: &[RowId]) -> ThreadAction {
    if state.summaries(rows).iter().any(|s| in_inbox(state, s)) {
        ThreadAction::Archive
    } else {
        ThreadAction::MoveToInbox
    }
}

/// Trash, or out of the trash while looking at it: what `#` and the
/// second button do.
pub fn trash_or_restore(state: State) -> ThreadAction {
    if in_trash(state) {
        ThreadAction::Untrash
    } else {
        ThreadAction::Trash
    }
}

/// Mark read while any of `rows` has unread mail, else mark unread: what
/// the envelope button does, as in Gmail.
pub fn read_or_unread(state: State, rows: &[RowId]) -> ThreadAction {
    if state.summaries(rows).iter().any(|s| s.unread_count > 0) {
        ThreadAction::MarkRead
    } else {
        ThreadAction::MarkUnread
    }
}

/// Unstar when all of `rows` are starred, else star: what `s` and the
/// star do.
pub fn star_or_unstar(state: State, rows: &[RowId]) -> ThreadAction {
    let summaries = state.summaries(rows);
    if !summaries.is_empty() && summaries.iter().all(|s| s.starred) {
        ThreadAction::Unstar
    } else {
        ThreadAction::Star
    }
}

#[component]
pub fn toolbar(state: State) -> NodeHandle {
    rsx! {
        div { class: "thread-actions", role: "toolbar", aria-label: "Conversation actions",
            {action_button(__scope, state, Kind::Archive)}
            {action_button(__scope, state, Kind::Trash)}
            {action_button(__scope, state, Kind::Unread)}
            span { class: "thread-actions-gap" }
            {crate::ui::label_menu::label_menu(__scope, state)}
            {crate::ui::move_menu::move_menu(__scope, state)}
            {action_button(__scope, state, Kind::Star)}
            // A rule is made from one message: not for a batch.
            if state.picked().is_empty() {
                {crate::ui::rule_from_message::rule_menu(__scope, state)}
            }
            {picked_count(__scope, state)}
        }
    }
}

/// The buttons that do one action, which may depend on the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Archive,
    Trash,
    Unread,
    Star,
}

impl Kind {
    fn action(self, state: State) -> ThreadAction {
        let rows = state.targets();
        match self {
            Kind::Archive => archive_or_restore(state, &rows),
            Kind::Trash => trash_or_restore(state),
            Kind::Unread => read_or_unread(state, &rows),
            Kind::Star => star_or_unstar(state, &rows),
        }
    }

    /// What the button says (its tooltip) for `action`.
    fn title(action: &ThreadAction) -> &'static str {
        match action {
            ThreadAction::Archive => "Archive (E)",
            ThreadAction::MoveToInbox => "Move to inbox (E)",
            ThreadAction::Trash => "Move to trash (#)",
            ThreadAction::Untrash => "Restore from trash (#)",
            ThreadAction::MarkUnread => "Mark unread (Shift+U)",
            ThreadAction::MarkRead => "Mark read (Shift+I)",
            ThreadAction::Star => "Star (S)",
            ThreadAction::Unstar => "Unstar (S)",
            _ => "",
        }
    }

    fn icon(action: &ThreadAction) -> Icon {
        match action {
            ThreadAction::Archive => Icon::Archive,
            ThreadAction::MoveToInbox => Icon::Inbox,
            ThreadAction::Trash => Icon::Trash,
            ThreadAction::Untrash => Icon::Restore,
            ThreadAction::Unstar => Icon::Starred,
            ThreadAction::Star => Icon::Star,
            ThreadAction::MarkRead => Icon::Read,
            _ => Icon::Unread,
        }
    }
}

#[component]
fn action_button(state: State, kind: Kind) -> NodeHandle {
    let action = Memo::new(move || kind.action(state));
    rsx! {
        button {
            class: {move || match action.get() {
                ThreadAction::Unstar => "icon-button starred",
                _ => "icon-button",
            }},
            title: {move || Kind::title(&action.get())},
            aria-label: {move || Kind::title(&action.get())},
            onclick: move || state.act_on(state.targets(), action.get()),
            // Keyed on the icon, so it is drawn again only when it changes.
            for which in [Kind::icon(&action.get())] {
                span { key: format!("{which:?}"), class: "icon-slot", {icon(__scope, which)} }
            }
        }
    }
}

/// "3 selected ×" at the toolbar's right while there is a batch; the ×
/// lets go of it.
#[component]
fn picked_count(state: State) -> NodeHandle {
    let n = move || state.picked().len();
    rsx! {
        span {
            class: "picked-count",
            style: {move || if n() >= 2 { "" } else { "display: none" }},
            span { {move || format!("{} selected", n())} }
            button {
                class: "picked-clear",
                title: "Clear the selection (Esc)",
                aria-label: "Clear the selection",
                onclick: move || { state.let_go(); },
                "×"
            }
        }
    }
}

/// The toolbar's styles.
pub const CSS: &str = r#"
.thread-actions { display: flex; align-items: center; gap: 4px; flex-shrink: 0; }
.thread-actions-gap { width: 1px; height: 22px; margin: 0 4px; background: var(--line); }
/* The label menu's popover wraps its button in inline blocks, which sit on
   the text's baseline, a little off the other buttons: lay them out as
   boxes so the button centres like the rest. */
.thread-actions .rinch-popover,
.thread-actions .rinch-popover__target { display: flex; }
.icon-button {
    width: 34px; height: 34px;
    display: flex; align-items: center; justify-content: center;
    border: 1px solid var(--field);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    cursor: pointer;
}
.icon-button:hover { background: var(--hover); }
.icon-button.open { border-color: var(--accent); background: var(--accent-tint); color: var(--accent); }
.icon-button.starred { color: #d99a06; }
.icon-slot { display: flex; }
.picked-count {
    margin-left: auto;
    display: flex; align-items: center; gap: 4px;
    height: 26px; padding: 0 4px 0 10px;
    border-radius: 13px;
    background: var(--accent-tint);
    color: var(--accent);
    font-size: 12.5px; font-weight: 600;
}
.picked-clear {
    width: 20px; height: 20px;
    border: 0; border-radius: 10px;
    background: transparent;
    color: inherit;
    font: inherit; font-size: 14px;
    cursor: pointer;
}
.picked-clear:hover { background: var(--hover); }
"#;
