//! Undo: an action is taken back exactly, message by message, through the
//! commands every change goes through.

mod fixture;

use fixture::*;
use postrinch_commands::ThreadAction;
use postrinch_model::{EmailAddress, Flags, ProviderThreadId};

/// The fixture's thread and a second one, in the inbox: m4 read and
/// starred.
fn two_threads() -> (
    tempfile::TempDir,
    postrinch_store::Store,
    postrinch_commands::Commands,
    EmailAddress,
) {
    let (dir, store, commands, me) = setup();
    let mut m4 = message(
        &me,
        "m4",
        400,
        &["INBOX"],
        Flags {
            unread: false,
            starred: true,
        },
    );
    m4.thread = ProviderThreadId("t2".into());
    store.put_message(&m4, None).unwrap();
    (dir, store, commands, me)
}

fn both(me: &EmailAddress) -> Vec<(EmailAddress, ProviderThreadId)> {
    vec![
        (me.clone(), ProviderThreadId("t1".into())),
        (me.clone(), ProviderThreadId("t2".into())),
    ]
}

/// Every message's labels and flags, both threads.
fn everything(store: &postrinch_store::Store, me: &EmailAddress) -> Vec<(Vec<String>, Flags)> {
    ["t1", "t2"]
        .iter()
        .flat_map(|t| {
            store
                .thread_messages(me, &ProviderThreadId((*t).into()))
                .unwrap()
        })
        .map(|m| (m.labels, m.flags))
        .collect()
}

#[test]
fn each_action_on_a_batch_is_taken_back_exactly() {
    for action in [
        ThreadAction::MarkRead,
        ThreadAction::MarkUnread,
        ThreadAction::Star,
        ThreadAction::Unstar,
        ThreadAction::Archive,
        ThreadAction::MoveToInbox,
        ThreadAction::Trash,
        ThreadAction::Untrash,
        ThreadAction::AddLabel("Label_1".into()),
        ThreadAction::RemoveLabel("Label_1".into()),
    ] {
        let (_dir, store, commands, me) = two_threads();
        let before = everything(&store, &me);
        let made = commands.act(&both(&me), &action).unwrap();
        commands.undo(&made).unwrap();
        assert_eq!(everything(&store, &me), before, "{action:?} taken back");
    }
}

#[test]
fn undoing_mark_read_leaves_what_was_read_already_read() {
    let (_dir, store, commands, me) = two_threads();
    let made = commands.act(&both(&me), &ThreadAction::MarkRead).unwrap();
    assert_eq!(made.messages(), 2, "only m2 and m3 were unread");
    commands.undo(&made).unwrap();
    let unread: Vec<bool> = everything(&store, &me)
        .into_iter()
        .map(|(_, f)| f.unread)
        .collect();
    assert_eq!(unread, [false, true, true, false]);
}

#[test]
fn an_action_that_changes_nothing_has_nothing_to_undo() {
    let (_dir, store, commands, me) = two_threads();
    // m4 is starred already, and the latest of t2.
    let t2 = [(me.clone(), ProviderThreadId("t2".into()))];
    assert!(commands.act(&t2, &ThreadAction::Star).unwrap().is_empty());
    assert!(
        commands
            .act(&t2, &ThreadAction::MarkRead)
            .unwrap()
            .is_empty()
    );
    let outbox = store.outbox(&me).unwrap().len();
    commands.undo(&Default::default()).unwrap();
    assert_eq!(store.outbox(&me).unwrap().len(), outbox, "nothing sent");
}

#[test]
fn a_move_of_two_actions_undoes_as_one() {
    let (_dir, store, commands, me) = two_threads();
    let before = everything(&store, &me);
    let mut made = commands
        .act(&both(&me), &ThreadAction::AddLabel("Label_1".into()))
        .unwrap();
    made.extend(commands.act(&both(&me), &ThreadAction::Archive).unwrap());
    commands.undo(&made).unwrap();
    assert_eq!(everything(&store, &me), before);
}

#[test]
fn undo_goes_to_the_provider_like_any_change() {
    let (_dir, store, commands, me) = two_threads();
    let made = commands.act(&both(&me), &ThreadAction::Archive).unwrap();
    let before = store.outbox(&me).unwrap().len();
    commands.undo(&made).unwrap();
    assert!(
        store.outbox(&me).unwrap().len() > before,
        "the undo is queued"
    );
}
