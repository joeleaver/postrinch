//! Removals that stop half way, and writers that were at work when the
//! account went.

use super::*;

fn erased(store: &Store, dir: &std::path::Path) {
    assert!(store.accounts().unwrap().is_empty());
    assert_nothing_left(dir, store);
}

#[test]
fn a_removal_that_stopped_is_finished_at_the_next_start() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    fill(&store, &me);
    store.begin_removal(&me).unwrap();
    drop(store);

    let store = Store::open(dir.path()).unwrap();
    assert!(store.being_removed(&me));
    assert!(store.account(&me).unwrap().is_none(), "gone to everyone");
    assert!(store.accounts().unwrap().is_empty());
    assert_eq!(store.finish_removals().unwrap(), 1);
    erased(&store, dir.path());
    assert!(!store.being_removed(&me));
    assert_eq!(store.finish_removals().unwrap(), 0);
}

/// Wherever it stops, what is left is found again: nothing that says what
/// to delete goes before what it says.
#[test]
fn a_removal_stopped_at_any_write_is_finished_on_the_next_try() {
    // The first update of each of these, in the order a removal makes them.
    for type_name in [PERSON, "SavedView", INFO] {
        let (dir, store) = store_with(&["me@example.org", "other@example.org"]);
        let (me, other) = (address("me@example.org"), address("other@example.org"));
        fill(&store, &me);
        let shared = message(&me, "m2", "b@example.net", Some("Only Mine"));
        store.put_message(&shared, None).unwrap();
        let kept = message(&other, "m2", "b@example.net", None);
        store.put_message(&kept, None).unwrap();
        store.put_view(&view("both", &[&me, &other])).unwrap();

        store.begin_removal(&me).unwrap();
        store.fail_updates(type_name, 1);
        assert!(store.finish_removal(&me).is_err(), "{type_name}");
        assert!(store.being_removed(&me));
        assert!(store.account(&me).unwrap().is_none());

        store.remove_account(&me).unwrap();
        assert!(!store.being_removed(&me));
        for (type_name, field) in OWNED {
            let left = store.owned(type_name, field, |o| o == me.key()).unwrap();
            assert!(left.is_empty(), "{type_name}");
        }
        assert_eq!(store.views().unwrap(), [view("both", &[&other])]);
        assert_eq!(store.find_people("b@", &[], 1).unwrap()[0].name, None);
        assert!(files_saying(dir.path(), MARK).is_empty());
    }
}

#[test]
fn an_account_is_not_added_while_its_removal_is_not_over() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    fill(&store, &me);
    store.begin_removal(&me).unwrap();
    let again = Account::new(me.clone(), Provider::Google);
    assert!(matches!(
        store.put_account(&again),
        Err(StoreError::BeingRemoved(_))
    ));
    store.finish_removal(&me).unwrap();
    erased(&store, dir.path());
    store.put_account(&again).unwrap();
    assert!(store.account(&me).unwrap().is_some());
    assert!(store.rules(&me).unwrap().0.rules.rules.is_empty());
    assert!(
        store.finish_removal(&me).is_ok(),
        "no removal: nothing goes"
    );
    assert!(store.account(&me).unwrap().is_some());
}

/// Every write for the account, by whoever still makes one, before and
/// after its data is deleted.
fn assert_refused(store: &Store, me: &EmailAddress) {
    let m = message(me, "late", "late@example.net", None);
    assert!(store.put_message(&m, Some(b"late")).is_err());
    assert!(
        store
            .put_label(me, &Label::new("L", "L", LabelKind::User))
            .is_err()
    );
    let late = draft(me, None);
    assert!(store.queue_outgoing(&late, OutgoingKind::Send).is_err());
    assert!(store.put_calendar(me, &calendar()).is_err());
    assert!(store.put_event(me, "c1", &event()).is_err());
    assert!(store.put_imap_folder(me, &folder()).is_err());
    let changed = store.change_messages(me, &[id("m1")], &MessageChange::read());
    assert!(changed.is_err());
}

#[test]
fn nothing_is_written_for_the_account_once_its_removal_begins() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    // What a sync pass works through.
    let pass = store.bound_to(&me).unwrap();
    store.begin_removal(&me).unwrap();
    assert_refused(&store, &me);
    assert_refused(&pass, &me);
    store.finish_removal(&me).unwrap();
    assert_refused(&store, &me);
    assert_refused(&pass, &me);
    assert!(store.update_rules(&me, |_, _| ()).is_err());
    erased(&store, dir.path());
}

#[test]
fn a_pass_of_the_account_as_it_was_writes_nothing_for_it_added_again() {
    let (_dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    let pass = store.bound_to(&me).unwrap();
    let name = store.name_as_added(&me);
    store.remove_account(&me).unwrap();
    add(&store, &me);
    assert!(pass.account(&me).unwrap().is_none());
    assert!(
        pass.put_message(&message(&me, "late", "late@example.net", None), None)
            .is_err()
    );
    assert!(store.message(&me, &id("late")).unwrap().is_none());
    assert_ne!(store.name_as_added(&me), name);
    assert_eq!(pass.name_as_added(&me), name);
    assert!(pass.bound_to(&me).is_err());
    let m = message(&me, "new", "new@example.net", None);
    store.bound_to(&me).unwrap().put_message(&m, None).unwrap();
}

/// What was read before the removal and is changed after it.
#[test]
fn late_changes_of_what_is_gone_bring_nothing_back() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    fill(&store, &me);
    let sending = store.outgoing_for(&me).unwrap()[0].id;
    let pending = store.outbox(&me).unwrap()[0].clone();
    store.remove_account(&me).unwrap();
    // Each may fail or find nothing: either way nothing comes back.
    let _ = store.outgoing_failed(sending, "late", false);
    let _ = store.outgoing_done(sending);
    let _ = store.outbox_failed(pending.id, "late");
    let _ = store.outbox_sent(pending.id);
    let _ = store.forget_sent(&me, crate::outbox::now());
    erased(&store, dir.path());
    assert!(store.outbox(&me).unwrap().is_empty());
}

/// Writers at work all through a removal.
#[test]
fn writers_racing_a_removal_leave_nothing() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    let writers: Vec<_> = (0..4)
        .map(|w| {
            let (store, me) = (store.clone(), me.clone());
            std::thread::spawn(move || {
                // Until it is refused, as it comes to be.
                for n in 0.. {
                    let from = format!("{MARK}{w}x{n}@example.net");
                    let m = message(&me, &format!("{w}x{n}"), &from, None);
                    let raw = format!("{MARK} {w} {n}");
                    if store.put_message(&m, Some(raw.as_bytes())).is_err() {
                        break;
                    }
                    let _ = store.queue_outgoing(&draft(&me, None), OutgoingKind::Keep);
                }
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(50));
    store.remove_account(&me).unwrap();
    for writer in writers {
        writer.join().unwrap();
    }
    erased(&store, dir.path());
    assert_eq!(store.collect_garbage(Duration::ZERO).unwrap(), 0);
}

/// A removal holds the gate while it deletes something; the window's
/// thread asks for the accounts meanwhile.
#[test]
fn the_accounts_are_read_while_a_removal_deletes() {
    let (_dir, store) = store_with(&["me@example.org"]);
    let _deleting = store.gate.write().unwrap();
    let (done, answer) = std::sync::mpsc::channel();
    let other = store.clone();
    std::thread::spawn(move || done.send(other.accounts().unwrap().len()));
    assert_eq!(answer.recv_timeout(Duration::from_secs(20)), Ok(1));
}
