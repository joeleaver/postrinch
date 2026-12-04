//! When an account last posted in a place, kept as its messages are kept,
//! edited and removed (social/last_posted.rs).

use super::*;

const HELP: &str = "https://groups.example/api/groups/g1/channels/help";

/// A message of Ada's copy of `place` that she wrote.
fn hers(place: &str, id: &str, created: i64) -> SocialMessage {
    SocialMessage {
        author: ADA.into(),
        ..message(ADA, place, id, created)
    }
}

fn posted(store: &Store, place: &str) -> Option<i64> {
    store.social_last_posted(ADA, place).unwrap()
}

#[test]
fn an_older_message_kept_later_leaves_the_last_post() {
    let (_dir, store) = ada_with_general();
    store
        .put_social_message(&hers(GENERAL, "a2", 30), "")
        .unwrap();
    // Scrolling back keeps an older one of hers after it.
    store
        .put_social_message(&hers(GENERAL, "a1", 10), "")
        .unwrap();
    assert_eq!(posted(&store, GENERAL), Some(30));
    // One deleted by its provider is kept, and still counts.
    let mut deleted = hers(GENERAL, "a3", 40);
    deleted.deleted = true;
    store.put_social_message(&deleted, "").unwrap();
    assert_eq!(posted(&store, GENERAL), Some(40));
}

#[test]
fn an_edit_that_makes_the_last_post_older_finds_the_newest_again() {
    let (_dir, store) = ada_with_general();
    store
        .put_social_message(&hers(GENERAL, "a1", 20), "")
        .unwrap();
    store
        .put_social_message(&hers(GENERAL, "a2", 30), "")
        .unwrap();
    store
        .put_social_message(&hers(GENERAL, "a2", 10), "")
        .unwrap();
    assert_eq!(posted(&store, GENERAL), Some(20));
    // An edit of one that is not the last leaves it.
    store
        .put_social_message(&hers(GENERAL, "a2", 15), "")
        .unwrap();
    assert_eq!(posted(&store, GENERAL), Some(20));
    // An edit saying it is no longer hers: the newest of hers is.
    let theirs = message(ADA, GENERAL, "a1", 20);
    store.put_social_message(&theirs, "").unwrap();
    assert_eq!(posted(&store, GENERAL), Some(15));
}

#[test]
fn removing_the_last_post_finds_the_one_before() {
    let (_dir, store) = ada_with_general();
    for (id, created) in [("a1", 10), ("a2", 30), ("a3", 20)] {
        store
            .put_social_message(&hers(GENERAL, id, created), "")
            .unwrap();
    }
    store
        .put_social_message(&message(ADA, GENERAL, "b1", 50), "")
        .unwrap();
    // One that is not the last: it stays.
    store.remove_social_message(ADA, GENERAL, "a1").unwrap();
    assert_eq!(posted(&store, GENERAL), Some(30));
    store.remove_social_message(ADA, GENERAL, "a2").unwrap();
    assert_eq!(posted(&store, GENERAL), Some(20));
    store.remove_social_message(ADA, GENERAL, "a3").unwrap();
    assert_eq!(posted(&store, GENERAL), None);
}

#[test]
fn a_removal_cut_short_is_finished_by_a_repeat() {
    let (_dir, store) = ada_with_general();
    store
        .put_social_message(&hers(GENERAL, "a1", 10), "")
        .unwrap();
    store
        .put_social_message(&hers(GENERAL, "a2", 30), "")
        .unwrap();
    store.fail_updates("SocialLastPosted", 1);
    assert!(store.remove_social_message(ADA, GENERAL, "a2").is_err());
    assert!(store.social_message(ADA, GENERAL, "a2").unwrap().is_none());
    store.remove_social_message(ADA, GENERAL, "a2").unwrap();
    assert_eq!(posted(&store, GENERAL), Some(10));
}

#[test]
fn an_edit_cut_short_is_finished_by_a_repeat() {
    let (_dir, store) = ada_with_general();
    store
        .put_social_message(&hers(GENERAL, "a1", 10), "")
        .unwrap();
    store
        .put_social_message(&hers(GENERAL, "a2", 30), "")
        .unwrap();
    let edited = hers(GENERAL, "a2", 5);
    store.fail_updates("SocialLastPosted", 1);
    assert!(store.put_social_message(&edited, "").is_err());
    // The message is as edited, so a repeat changes nothing of it, and
    // still puts the last post right.
    let put = store.put_social_message(&edited, "").unwrap();
    assert!(!put.changed);
    assert_eq!(posted(&store, GENERAL), Some(10));
}

#[test]
fn a_check_weighs_the_message_as_it_is_now() {
    let (_dir, store) = ada_with_general();
    store
        .put_social_message(&hers(GENERAL, "a2", 40), "")
        .unwrap();
    // A caller read a2, then it went before the caller checked it: the
    // check finds it gone, and keeps no last post of it.
    store.remove_social_message(ADA, GENERAL, "a2").unwrap();
    store.check_social_last_post(ADA, GENERAL, "a2").unwrap();
    assert_eq!(posted(&store, GENERAL), None);
    store
        .put_social_message(&hers(GENERAL, "a1", 5), "")
        .unwrap();
    assert_eq!(posted(&store, GENERAL), Some(5));
    // Edited to be older meanwhile: weighed as it is now.
    store
        .put_social_message(&hers(GENERAL, "a1", 3), "")
        .unwrap();
    store.check_social_last_post(ADA, GENERAL, "a1").unwrap();
    assert_eq!(posted(&store, GENERAL), Some(3));
}

#[test]
fn removing_a_place_forgets_its_last_post() {
    let (_dir, store) = ada_with_general();
    store.put_social_place(&channel(ADA, HELP, None)).unwrap();
    store
        .put_social_message(&hers(GENERAL, "a1", 30), "")
        .unwrap();
    store.put_social_message(&hers(HELP, "a2", 40), "").unwrap();
    store.remove_social_place(ADA, GENERAL).unwrap();
    assert_eq!(posted(&store, GENERAL), None);
    assert_eq!(posted(&store, HELP), Some(40));
    // Kept again, with an older message of hers only: that one is the
    // last, not what was kept before the place went.
    store
        .put_social_place(&channel(ADA, GENERAL, None))
        .unwrap();
    store
        .put_social_message(&hers(GENERAL, "a0", 5), "")
        .unwrap();
    assert_eq!(posted(&store, GENERAL), Some(5));
}

#[test]
fn removing_an_account_forgets_its_last_posts_alone() {
    let (_dir, store) = ada_with_general();
    store.put_social_account(&account(BOB)).unwrap();
    store
        .put_social_message(&hers(GENERAL, "a1", 30), "")
        .unwrap();
    let bobs = SocialMessage {
        author: BOB.into(),
        ..message(BOB, GENERAL, "b1", 20)
    };
    store.put_social_message(&bobs, "").unwrap();
    // One of hers in a place she does not keep: removing her places does
    // not reach it, removing her messages does.
    store.put_social_message(&hers(HELP, "a2", 40), "").unwrap();
    store.remove_social_account(ADA).unwrap();
    assert_eq!(posted(&store, GENERAL), None);
    assert_eq!(posted(&store, HELP), None);
    assert_eq!(store.social_last_posted(BOB, GENERAL).unwrap(), Some(20));
    // Added again, with an older message of hers there: that one is the
    // last, not what was kept before she went.
    store.put_social_account(&account(ADA)).unwrap();
    store.put_social_message(&hers(HELP, "a1", 5), "").unwrap();
    assert_eq!(posted(&store, HELP), Some(5));
}

/// How long finding when an account last posted takes, against what it
/// cost to walk the author index for it. Run by hand, in release:
/// `cargo test --release -p postrinch-store last_post_lookup_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand"]
fn last_post_lookup_cost() {
    let (_dir, store) = ada_with_general();
    const PLACES: usize = 10;
    const EACH: usize = 200;
    let places: Vec<String> = (0..PLACES).map(|p| format!("{GENERAL}-{p}")).collect();
    for place in &places {
        store.put_social_place(&channel(ADA, place, None)).unwrap();
        for i in 0..EACH {
            let created = i64::try_from(i).unwrap();
            let id = format!("a{i}");
            store
                .put_social_message(&hers(place, &id, created), "")
                .unwrap();
        }
    }
    let started = std::time::Instant::now();
    for place in &places {
        assert_eq!(
            posted(&store, place),
            Some(i64::try_from(EACH - 1).unwrap())
        );
    }
    let kept = started.elapsed();
    let started = std::time::Instant::now();
    for place in &places {
        let in_place = format!("{ADA}\u{1f}{place}");
        let mut last = None;
        for scalars in store
            .social_where(super::super::messages::MESSAGE, "author", ADA)
            .unwrap()
        {
            if scalars.str("place").unwrap() == in_place {
                last = last.max(Some(scalars.datetime("created").unwrap()));
            }
        }
        assert_eq!(last, Some(i64::try_from(EACH - 1).unwrap()));
    }
    let walked = started.elapsed();
    println!(
        "{PLACES} places, {} of her messages: kept {kept:?}, walked {walked:?}",
        PLACES * EACH
    );
}
