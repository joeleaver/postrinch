//! Places whose record does not read: told from those not here, removed
//! by id, and repaired from a fresh record.

use super::*;
use crate::StoreError;
use crate::social::places::PLACE;

const DM: &str = "dm_abc";

fn read(account: &str, place: &str, id: &str, created: i64) -> SocialMessage {
    SocialMessage {
        unread: false,
        ..message(account, place, id, created)
    }
}

fn ids(messages: &[SocialMessage]) -> Vec<&str> {
    messages.iter().map(|m| m.id.as_str()).collect()
}

/// Ada's store, her channel's record spoilt, with two of its messages.
fn spoilt_general() -> (tempfile::TempDir, Store) {
    let (dir, store) = ada_with_general();
    store
        .put_social_message(&message(ADA, GENERAL, "m1", 1), "the rocket launched")
        .unwrap();
    store
        .put_social_message(&message(ADA, GENERAL, "m2", 2), "another rocket")
        .unwrap();
    store.spoil_social_place(ADA, GENERAL);
    (dir, store)
}

#[test]
fn a_place_that_does_not_read_is_told_from_one_not_here() {
    let (_dir, store) = spoilt_general();
    assert_eq!(store.social_place(ADA, GENERAL).unwrap(), None);
    assert!(store.social_places(ADA).unwrap().is_empty());
    let unreadable = KeptPlace::Unreadable(UnreadablePlace {
        account: ADA.into(),
        id: GENERAL.into(),
        kind: Some(PlaceKind::Channel),
        group: Some(GROUP.into()),
        followed: true,
    });
    assert_eq!(
        store.social_kept_place(ADA, GENERAL).unwrap(),
        Some(unreadable.clone())
    );
    assert_eq!(store.social_kept_place(ADA, "elsewhere").unwrap(), None);
    assert_eq!(
        store.social_kept_places(ADA).unwrap(),
        std::slice::from_ref(&unreadable)
    );
    assert_eq!(
        store.social_kept_places_of_group(ADA, GROUP).unwrap(),
        [unreadable]
    );
    assert!(store.social_kept_places(BOB).unwrap().is_empty());
}

#[test]
fn removing_its_group_takes_a_place_that_does_not_read_with_its_messages() {
    let (_dir, store) = spoilt_general();
    store.remove_social_group(ADA, GROUP).unwrap();
    assert_eq!(store.social_kept_place(ADA, GENERAL).unwrap(), None);
    assert!(
        store
            .social_place_messages(ADA, GENERAL)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_place_kept_apart_from_its_group_stays_whether_or_not_it_reads() {
    let (_dir, store) = spoilt_general();
    let mut dm = channel(ADA, DM, None);
    (dm.kind, dm.group) = (PlaceKind::Conversation, None);
    store.put_social_place(&dm).unwrap();
    let random = "https://groups.example/api/groups/g1/channels/random";
    store.put_social_place(&channel(ADA, random, None)).unwrap();

    store.ungroup_social_place(ADA, GENERAL).unwrap();
    store.ungroup_social_place(ADA, random).unwrap();
    store.ungroup_social_place(ADA, "not here").unwrap();
    store.remove_social_group(ADA, GROUP).unwrap();

    let Some(KeptPlace::Unreadable(general)) = store.social_kept_place(ADA, GENERAL).unwrap()
    else {
        panic!("the channel stays as it was, not reading");
    };
    assert_eq!(general.group, None);
    assert!(general.followed);
    assert_eq!(store.social_place_messages(ADA, GENERAL).unwrap().len(), 2);
    let random = store.social_place(ADA, random).unwrap().expect("it reads");
    assert_eq!(random.group, None);
}

#[test]
fn keeping_a_place_leaves_one_that_does_not_read() {
    let (_dir, store) = spoilt_general();
    let kept = store.keep_social_place(channel(ADA, GENERAL, None), |kept, _| kept);
    assert!(matches!(kept, Err(StoreError::Corrupt { .. })));
    assert_eq!(store.social_place(ADA, GENERAL).unwrap(), None);
}

#[test]
fn a_repaired_place_is_read_up_to_its_newest_message_read() {
    let (_dir, store) = spoilt_general();
    store
        .put_social_message(&read(ADA, GENERAL, "m0", 0), "the first")
        .unwrap();
    store
        .put_social_message(&read(ADA, GENERAL, "m1b", 1), "read too")
        .unwrap();
    let mut fresh = channel(ADA, GENERAL, None);
    fresh.read_marker = Some("from the provider".into());
    fresh.object = json!({ "id": GENERAL, "name": "renamed" });
    let (repaired, was) = store
        .keep_or_repair_social_place(fresh, |_, _| unreachable!("nothing reads to merge"))
        .unwrap();
    assert_eq!(was, PlaceWas::Unreadable);
    assert_eq!(repaired.read_marker.as_deref(), Some("m1b"));
    assert_eq!(repaired.cursors.side(false).resume(), None);
    assert_eq!(store.social_place(ADA, GENERAL).unwrap(), Some(repaired));
    let messages = store.social_place_messages(ADA, GENERAL).unwrap();
    assert_eq!(ids(&messages), ["m2", "m1b", "m1", "m0"]);
    assert!(
        messages[0].unread && messages[2].unread,
        "nothing more is read"
    );
}

#[test]
fn a_repaired_place_is_read_up_to_the_later_of_one_second() {
    let (_dir, store) = spoilt_general();
    // "10" came after "9", though it is the lesser as text.
    for id in ["9", "10"] {
        store
            .put_social_message(&read(ADA, GENERAL, id, 5), "read")
            .unwrap();
    }
    let (repaired, _) = store
        .keep_or_repair_social_place(channel(ADA, GENERAL, None), |_, _| {
            unreachable!("nothing reads to merge")
        })
        .unwrap();
    assert_eq!(repaired.read_marker.as_deref(), Some("10"));
}

#[test]
fn a_repaired_place_with_nothing_read_has_no_marker() {
    let (_dir, store) = spoilt_general();
    let (repaired, _) = store
        .keep_or_repair_social_place(channel(ADA, GENERAL, None), |kept, _| kept)
        .unwrap();
    // A marker naming an unread message would keep reading it here from
    // moving home's marker.
    assert_eq!(repaired.read_marker, None);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 2);

    // With no messages, nothing says how far it was read.
    let mut dm = channel(ADA, DM, None);
    (dm.kind, dm.group) = (PlaceKind::Conversation, None);
    store.put_social_place(&dm).unwrap();
    store.spoil_social_place(ADA, DM);
    let (repaired, _) = store
        .keep_or_repair_social_place(dm, |kept, _| kept)
        .unwrap();
    assert_eq!(repaired.read_marker, None);
}

#[test]
fn keeping_or_repairing_merges_with_a_place_that_reads() {
    let (_dir, store) = ada_with_general();
    let mut fresh = channel(ADA, GENERAL, Some(5));
    fresh.muted = true;
    let (kept, was) = store
        .keep_or_repair_social_place(fresh, |kept, fresh| SocialPlace {
            muted: kept.muted,
            ..fresh
        })
        .unwrap();
    assert_eq!((kept.last_activity, kept.muted), (Some(5), false));
    assert_eq!(was, PlaceWas::Read);
    let new = channel(ADA, DM, None);
    assert_eq!(
        store
            .keep_or_repair_social_place(new.clone(), |_, _| unreachable!("nothing here"))
            .unwrap(),
        (new, PlaceWas::NotHere)
    );
}

#[test]
fn search_leaves_out_the_messages_of_a_place_that_does_not_read() {
    let (_dir, store) = spoilt_general();
    let random = "https://groups.example/api/groups/g1/channels/random";
    store.put_social_place(&channel(ADA, random, None)).unwrap();
    store
        .put_social_message(&message(ADA, random, "r1", 3), "a rocket here")
        .unwrap();
    // A message whose place is not here (yet) is left out too.
    store
        .put_social_message(&message(ADA, "nowhere", "n1", 4), "a rocket nowhere")
        .unwrap();
    assert_eq!(
        ids(&store.search_social_messages("rocket", 10).unwrap()),
        ["r1"]
    );
    store
        .keep_or_repair_social_place(channel(ADA, GENERAL, None), |kept, _| kept)
        .unwrap();
    let mut found = store.search_social_messages("rocket", 10).unwrap();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(ids(&found), ["m1", "m2", "r1"]);
}

/// Matches passed over do not count toward the limit: the best that are
/// shown are found below them.
#[test]
fn search_finds_as_many_as_asked_below_matches_passed_over() {
    let (_dir, store) = spoilt_general();
    let random = "https://groups.example/api/groups/g1/channels/random";
    store.put_social_place(&channel(ADA, random, None)).unwrap();
    // Better matches, all of places not here: short, and kept first.
    for (n, at) in ["n1", "n2", "n3", "n4", "n5"].into_iter().zip(10..) {
        store
            .put_social_message(&message(ADA, "nowhere", n, at), "rocket")
            .unwrap();
    }
    store
        .put_social_message(
            &message(ADA, random, "r1", 3),
            "a rocket here, and a long way from the others",
        )
        .unwrap();
    assert_eq!(
        ids(&store.search_social_messages("rocket", 1).unwrap()),
        ["r1"]
    );
    assert_eq!(
        ids(&store.search_social_messages("rocket", 10).unwrap()),
        ["r1"]
    );
    assert!(
        store
            .search_social_messages("rocket", 0)
            .unwrap()
            .is_empty()
    );
}

/// A place whose very key does not read names nothing to keep or remove:
/// the account's other places are listed all the same.
#[test]
fn a_place_whose_key_does_not_read_is_passed_over() {
    let (_dir, store) = spoilt_general();
    let mut dm = channel(ADA, DM, None);
    (dm.kind, dm.group) = (PlaceKind::Conversation, None);
    store.put_social_place(&dm).unwrap();
    let kept = store
        .find(PLACE, KEY, &scoped(ADA, GENERAL))
        .unwrap()
        .unwrap();
    let key = FieldsBuilder::new().str(KEY, "not a place key").build();
    store.db_update(PLACE, kept.id(), key).unwrap();
    let ids: Vec<_> = store
        .social_kept_places(ADA)
        .unwrap()
        .iter()
        .map(|p| p.id().to_owned())
        .collect();
    assert_eq!(ids, [DM]);
}

/// [`spoilt_general`], with the key of the channel's record not scoped by
/// Ada's account either: nothing names the place.
fn garbled_general() -> (tempfile::TempDir, Store) {
    let (dir, store) = spoilt_general();
    store.garble_social_place_key(ADA, GENERAL);
    (dir, store)
}

#[test]
fn a_place_whose_key_does_not_read_is_passed_over_and_goes_with_its_group() {
    let (_dir, store) = garbled_general();
    assert!(store.social_kept_places(ADA).unwrap().is_empty());
    assert!(
        store
            .social_kept_places_of_group(ADA, GROUP)
            .unwrap()
            .is_empty()
    );
    store.remove_social_group(ADA, GROUP).unwrap();
    assert!(store.social_place_records(ADA).unwrap().is_empty());
    // Its messages are kept under the key nothing names any more: they go
    // with the account.
    assert_eq!(store.social_place_messages(ADA, GENERAL).unwrap().len(), 2);
    // Removing it again finds nothing left to remove.
    store.remove_social_group(ADA, GROUP).unwrap();
}

#[test]
fn a_place_whose_key_does_not_read_goes_with_its_account() {
    let (_dir, store) = garbled_general();
    store.remove_social_account(ADA).unwrap();
    assert!(store.social_place_records(ADA).unwrap().is_empty());
    assert!(
        store
            .social_place_messages(ADA, GENERAL)
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.social_account(ADA).unwrap(), None);
}

/// A group or account removal lists place records, then removes each:
/// one removed in between (by a sync, say) is passed over, not an error.
#[test]
fn a_place_record_removed_meanwhile_is_left_gone() {
    let (_dir, store) = ada_with_general();
    let record = store.social_place_records(ADA).unwrap()[0].id();
    store.remove_social_place(ADA, GENERAL).unwrap();
    store.remove_kept_social_place(record).unwrap();
    assert!(store.social_place_records(ADA).unwrap().is_empty());
}
