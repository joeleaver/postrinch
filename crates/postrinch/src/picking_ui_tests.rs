use postrinch_commands::{ThreadPage, ThreadRow};
use postrinch_model::{EmailAddress, ProviderThreadId, ThreadSummary, Timestamp};

use super::*;
use crate::appearance::Settings;

pub(crate) fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

pub(crate) fn row(id: &str) -> RowId {
    (me(), ProviderThreadId(id.into()), None)
}

/// A state listing a to f, unread and unstarred.
pub(crate) fn listing() -> State {
    let state = State::with(Settings::default());
    let threads = ["a", "b", "c", "d", "e", "f"]
        .iter()
        .map(|id| ThreadRow {
            summary: ThreadSummary {
                account: me(),
                id: ProviderThreadId((*id).into()),
                subject: format!("about {id}"),
                participants: Vec::new(),
                latest: Timestamp::from_millis(0),
                snippet: String::new(),
                message_count: 1,
                unread_count: 1,
                starred: false,
                has_attachments: false,
                labels: Vec::new(),
                replied_last: None,
            },
            chips: Vec::new(),
            excerpt: None,
            remote: false,
            message: None,
        })
        .collect::<Vec<_>>();
    state.page.set(Some(ThreadPage {
        total: threads.len(),
        offset: 0,
        threads,
    }));
    state
}

/// Select b to d.
pub(crate) fn pick(state: State) {
    let list = row_ids(state);
    state
        .picking
        .rows
        .update(|s| s.range(&list, Some(&row("b")), row("d"), false));
}

#[test]
fn the_toolbar_acts_on_the_batch_else_the_open_row() {
    let state = listing();
    assert!(state.targets().is_empty());
    state.select(Some(row("e")));
    assert_eq!(state.targets(), vec![row("e")]);
    pick(state);
    assert_eq!(state.targets(), vec![row("b"), row("c"), row("d")]);
}

#[test]
fn the_right_click_menu_acts_on_the_batch_only_from_inside_it() {
    let state = listing();
    pick(state);
    state.picking.menu_row.set(Some(row("c")));
    assert_eq!(state.acting_on(Acting::MenuRow).len(), 3);
    state.picking.menu_row.set(Some(row("f")));
    assert_eq!(state.acting_on(Acting::MenuRow), vec![row("f")]);
    assert_eq!(state.picked().len(), 3, "the selection stays");
}

#[test]
fn trashing_two_or_more_asks_first() {
    let state = listing();
    state.act_on(vec![row("a"), row("b")], ThreadAction::Trash);
    assert_eq!(state.picking.trashing.get(), Some(vec![row("a"), row("b")]));
    assert!(state.pending.with(Vec::is_empty), "nothing done yet");
}

#[test]
fn escape_lets_go_of_a_batch_only() {
    let state = listing();
    state.select(Some(row("a")));
    assert!(!state.let_go(), "one open is not a batch");
    pick(state);
    assert!(state.let_go());
    assert!(state.picked().is_empty());
}

#[test]
fn shift_arrows_make_a_batch_and_close_the_open_row() {
    let state = listing();
    state.select(Some(row("c")));
    assert!(state.extend_picking(1));
    assert_eq!(state.picked(), vec![row("c"), row("d")]);
    assert_eq!(state.selected.get(), None, "a batch has nothing open");
    assert!(state.extend_picking(-1));
    assert_eq!(state.selected.get(), Some(row("c")), "one left is open");
}

#[test]
fn the_batch_settles_when_the_list_loses_its_rows() {
    let state = listing();
    state.watch_picking();
    pick(state);
    state.page.update(|p| {
        if let Some(p) = p {
            p.threads
                .retain(|t| t.summary.id.0 != "b" && t.summary.id.0 != "c");
        }
    });
    assert!(state.picked().is_empty());
    assert_eq!(state.selected.get(), Some(row("d")), "the one left opens");
}
