//! Upgrading a store with social places that do not read.

use super::*;

/// A store of the last release, with a place of each of `records`, and a
/// message in each.
fn with_places(root: &std::path::Path, records: &[(&str, serde_json::Value)]) {
    released_store(root, RELEASED[1]);
    let schema = RELEASED[1].1.replace("\r\n", "\n");
    let schema = rhypedb_schema::parser::parse_schema(&schema).unwrap();
    let db = Database::open(schema, root.join("db")).unwrap();
    for (id, record) in records {
        put_record(&db, PlaceKind::Channel, id, record);
        put_message(&db, id);
    }
}

fn raw_record(store: &Store, id: &str) -> serde_json::Value {
    let key = format!("{ADA}\u{1f}{id}");
    let row = store.find("SocialPlace", "key", &key).unwrap().unwrap();
    row.json("record").unwrap()
}

fn messages(store: &Store, id: &str) -> usize {
    store.social_place_message_ids(ADA, id).unwrap().len()
}

fn without_cursors(mut record: serde_json::Value) -> serde_json::Value {
    record.as_object_mut().unwrap().remove("cursors");
    record
}

#[test]
fn a_place_whose_cursors_do_not_read_is_read_again_and_the_rest_kept() {
    let dir = tempfile::tempdir().unwrap();
    let of = |id, cursors| (id, format_4_place(id, PlaceKind::Channel, cursors));
    let unread = [
        of("wrong", r#"{"live":7}"#),
        of("none", "null"),
        of("list", "[1]"),
        of("half", r#"{"host":7,"sent":7}"#),
        ("lacking", without_cursors(of("lacking", "{}").1)),
    ];
    let mut all = unread.to_vec();
    all.push(of("whole", &cursors_json(&all_said()[1], false)));
    with_places(dir.path(), &all);

    for _ in 0..2 {
        let store = Store::open(dir.path()).expect("it opens");
        assert_eq!(recorded_format(&store), CURRENT);
        assert_eq!(store.accounts().unwrap().len(), 1, "the mail is here");
        for (id, was) in &unread {
            let place = store.social_place(ADA, id).unwrap().unwrap();
            for sent in [false, true] {
                let side = place.cursors.side(sent);
                assert!(!side.is_known() && !side.is_complete(), "{id}");
                assert_ne!(side.stamp(), Stamp::default(), "{id}");
            }
            let now = without_cursors(raw_record(&store, id));
            assert_eq!(now, without_cursors(was.clone()));
            assert_eq!(messages(&store, id), 1);
        }
        // One that reads is kept as sides too; a run of 0.1.39's is not.
        let place = store.social_place(ADA, "whole").unwrap().unwrap();
        assert!(!place.cursors.side(false).is_known());
        // Interrupted before its format was recorded, it is done again.
        super::super::record_format(&store, RELEASED[1].0).unwrap();
    }
}

#[test]
fn a_place_that_does_not_read_is_left_as_it_is_with_its_messages() {
    let dir = tempfile::tempdir().unwrap();
    let mut odd = format_4_place("odd", PlaceKind::Channel, r#"{"live":7}"#);
    odd["kind"] = "no such kind".into();
    let unread = [("odd", odd), ("text", "not an object".into())];
    let mut all = unread.to_vec();
    all.push(("good", format_4_place("good", PlaceKind::Channel, "null")));
    with_places(dir.path(), &all);

    drop(Store::open(dir.path()).expect("it opens"));
    let store = Store::open(dir.path()).expect("and again");
    assert_eq!(store.accounts().unwrap().len(), 1, "the mail is here");
    let ids = |places: Vec<SocialPlace>| places.into_iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(ids(store.social_places(ADA).unwrap()), ["good"]);
    assert_eq!(ids(store.social_followed_places().unwrap()), ["good"]);
    let untouched = || {
        for (id, was) in &unread {
            assert_eq!(raw_record(&store, id), *was);
            assert_eq!(messages(&store, id), 1);
        }
    };
    untouched();
    for (id, _) in &unread {
        assert_eq!(store.social_place(ADA, id).unwrap(), None);
        // Nothing is written over it.
        let mut fresh = ran_place(ADA);
        fresh.id = (*id).to_owned();
        let kept = [
            store.put_social_place(&fresh),
            store.keep_social_place(fresh, |_, fresh| fresh).map(drop),
        ];
        for kept in kept {
            let corrupt = matches!(kept, Err(crate::StoreError::Corrupt { .. }));
            assert!(corrupt, "{kept:?}");
        }
        let changed = store.change_social_place(ADA, id, |_| ()).unwrap();
        assert_eq!(changed, None);
    }
    untouched();
    // It goes when it is removed, as it does with its account.
    store.remove_social_place(ADA, "odd").unwrap();
    assert_eq!(messages(&store, "odd"), 0);
    store.remove_social_account(ADA).unwrap();
    assert_eq!(store.db.count_type("SocialPlace").unwrap(), 0);
    assert_eq!(store.db.count_type("SocialMessage").unwrap(), 0);
}
