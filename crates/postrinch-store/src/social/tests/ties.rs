//! Messages of a place made in the same instant come in the order their
//! provider gave them, else the order they were kept in; never by id, as
//! "10" would come before "9" as text (social/ties.rs).

use super::*;

const AT: i64 = 5_000;

fn put(store: &Store, id: &str) {
    let message = message(ADA, GENERAL, id, AT);
    store.put_social_message(&message, id).unwrap();
}

/// The place's messages, newest first, as a stream and as sync read them.
fn newest(store: &Store) -> Vec<String> {
    let shown: Vec<String> = store
        .social_messages(ADA, GENERAL, None, 100, &[])
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    let ids: Vec<String> = store
        .social_place_message_ids(ADA, GENERAL)
        .unwrap()
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    assert_eq!(shown, ids);
    shown
}

/// An older page, newest first as its provider gave it.
fn keep_older(store: &Store, ids: &[&str]) {
    let page = ids
        .iter()
        .map(|id| OlderMessage {
            message: message(ADA, GENERAL, id, AT),
            search_text: (*id).into(),
        })
        .collect();
    store
        .keep_older_social_messages(ADA, GENERAL, page, |_, o| Some(o), |_| true)
        .unwrap()
        .unwrap();
}

fn ids(page: &[&str]) -> Vec<(i64, String)> {
    page.iter().map(|id| (AT, (*id).to_owned())).collect()
}

#[test]
fn those_that_come_one_by_one_come_in_the_order_they_came() {
    let (_dir, store) = ada_with_general();
    put(&store, "9");
    put(&store, "10");
    assert_eq!(newest(&store), ["10", "9"]);
    // Kept again (an edit), it keeps its place.
    put(&store, "9");
    assert_eq!(newest(&store), ["10", "9"]);
}

#[test]
fn an_older_page_comes_below_those_of_its_instant_kept_before() {
    let (_dir, store) = ada_with_general();
    put(&store, "11");
    keep_older(&store, &["10", "9"]);
    assert_eq!(newest(&store), ["11", "10", "9"]);
}

#[test]
fn a_page_puts_those_it_has_in_its_order() {
    let (dir, store) = ada_with_general();
    // Events came "10" first, then "9", around one kept before.
    put(&store, "10");
    put(&store, "1");
    put(&store, "9");
    assert_eq!(newest(&store), ["9", "1", "10"]);
    // The provider's timeline, oldest first, says "9" came before "10".
    store
        .order_social_ties(ADA, GENERAL, &ids(&["9", "10"]))
        .unwrap();
    // "1" keeps its place; "9" and "10" swap theirs.
    assert_eq!(newest(&store), ["10", "1", "9"]);
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(newest(&store), ["10", "1", "9"]);
}

#[test]
fn a_page_of_messages_not_here_or_of_one_instant_each_changes_nothing() {
    let (_dir, store) = ada_with_general();
    put(&store, "9");
    put(&store, "10");
    store
        .order_social_ties(ADA, GENERAL, &ids(&["10", "gone"]))
        .unwrap();
    store
        .order_social_ties(ADA, GENERAL, &[(1, "10".into()), (AT, "9".into())])
        .unwrap();
    assert_eq!(newest(&store), ["10", "9"]);
}

#[test]
fn reading_up_to_one_of_an_instant_reads_those_before_it_alone() {
    let (_dir, store) = ada_with_general();
    put(&store, "9");
    put(&store, "10");
    let nine = store.social_message(ADA, GENERAL, "9").unwrap().unwrap();
    let up_to = (nine.created, nine.seq);
    assert_eq!(
        store.set_social_messages_read(ADA, GENERAL, up_to).unwrap(),
        1
    );
    let unread = store.social_unread_messages(ADA, GENERAL).unwrap();
    let unread: Vec<_> = unread.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(unread, ["10"]);
}

#[test]
fn one_kept_again_as_made_at_another_instant_comes_last_of_that_one() {
    let (_dir, store) = ada_with_general();
    put(&store, "9");
    let mut early = message(ADA, GENERAL, "1", AT - 1);
    store.put_social_message(&early, "1").unwrap();
    put(&store, "10");
    // Its provider now says "1" was made with the others: it came last.
    early.created = AT;
    store.put_social_message(&early, "1").unwrap();
    assert_eq!(newest(&store), ["1", "10", "9"]);
}
