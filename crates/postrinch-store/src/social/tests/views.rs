//! Views kept while an account's removal changes them.

use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::StoreError;

fn general(account: &str) -> PlaceRef {
    PlaceRef {
        account: account.into(),
        id: GENERAL.into(),
    }
}

/// A view of Ada's and Bob's general.
fn both() -> SocialView {
    SocialView {
        id: "v1".into(),
        order: 1,
        name: "Both".into(),
        places: vec![general(ADA), general(BOB)],
        groups: Vec::new(),
        filters: SocialFilters::default(),
        read_as: ReadAs::Stream,
        count: SocialCount::Unread,
        replies: SocialReplies::Threads,
    }
}

/// A save that read the views before Ada's removal took her places out of
/// them does not put them back: the removal waits for the save, then takes
/// them out of what it wrote.
#[test]
fn a_save_racing_an_accounts_removal_does_not_put_its_places_back() {
    let (_dir, store) = store();
    store.put_social_account(&account(ADA)).unwrap();
    store.put_social_account(&account(BOB)).unwrap();
    store.put_social_view(&both()).unwrap();

    let (done, finished) = mpsc::channel();
    let removing = std::cell::RefCell::new(None);
    let saved = store
        .decide_social_view(|views| {
            let mut view = views.iter().find(|v| v.id == "v1").unwrap().clone();
            // Ada is removed after the save read the view, before it writes.
            let remover = store.clone();
            *removing.borrow_mut() = Some(std::thread::spawn(move || {
                remover.remove_social_account(ADA).unwrap();
                done.send(()).unwrap();
            }));
            // Given every chance to finish first, it cannot: it waits.
            let waited = finished.recv_timeout(Duration::from_millis(500));
            assert!(waited.is_err(), "the removal changed the views meanwhile");
            view.name = "Both, renamed".into();
            Ok::<_, StoreError>(view)
        })
        .unwrap();
    assert_eq!(saved.places, [general(ADA), general(BOB)]);
    removing.into_inner().unwrap().join().unwrap();

    let view = store.social_view("v1").unwrap().unwrap();
    assert_eq!(view.name, "Both, renamed");
    assert_eq!(view.places, [general(BOB)]);
}
