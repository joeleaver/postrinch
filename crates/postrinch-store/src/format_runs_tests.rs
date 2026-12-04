//! Format 8 to 9: every side's run is forgotten, and all else in the store
//! stays as it was.

use std::collections::BTreeMap;

use rhypedb_engine::object::Value;
use serde_json::json;

use super::super::record_format;
use super::{CURRENT, INFO, RELEASED, recorded_format, released_store};
use crate::codec::FieldsBuilder;
use crate::{
    ContentKind, GroupFound, Mark, NewestPage, PlaceCursors, PlaceKind, ProfileChange, ReactionSum,
    Side, SocialAccount, SocialAccountState, SocialChange, SocialDraft, SocialGroup, SocialMessage,
    SocialNotification, SocialPlace, Stamp, Store,
};

pub(super) const ADA: &str = "ada@groups.example";
const GROUP: &str = "https://groups.example/api/groups/g1";

/// The format the step starts from: 0.1.42's with when each account last
/// posted in each place kept.
const FROM: u32 = 8;

/// A side whose newest page, of `marks` (newest first), with the next
/// below at `next`, was read: a run, or, with no marks, an empty side.
pub(super) fn read(marks: &[(i64, &str)], next: Option<&str>) -> Side {
    let mut side = Side::default();
    let asked = side.clone();
    let page = NewestPage {
        marks: marks
            .iter()
            .map(|&(at, id)| Mark { at, id: id.into() })
            .collect(),
        resume: Some("live".into()),
        next: next.map(str::to_owned),
    };
    assert!(side.begin(&asked, page, Stamp::fresh()));
    side
}

/// A conversation's side its provider knows nothing of.
fn not_there() -> Side {
    let mut side = Side::default();
    let asked = side.clone();
    assert!(side.not_there(&asked, false));
    side
}

/// A side nothing is known of, though a subscription was asked for.
fn named() -> Side {
    let mut side = Side::default();
    side.named(Stamp::fresh());
    side
}

fn cursors(host: Side, sent: Side) -> PlaceCursors {
    let mut cursors = PlaceCursors::default();
    *cursors.side_mut(false) = host;
    *cursors.side_mut(true) = sent;
    cursors
}

pub(super) fn place(id: &str, kind: PlaceKind, cursors: PlaceCursors) -> SocialPlace {
    SocialPlace {
        account: ADA.into(),
        id: id.into(),
        kind,
        group: (kind == PlaceKind::Channel).then(|| GROUP.into()),
        followed: true,
        last_activity: Some(30_000),
        object: json!({ "id": id, "name": id, "unknown": [1, 2] }),
        cursors,
        read_marker: Some(format!("{id}/m2")),
        notices: None,
        muted: kind == PlaceKind::Conversation,
    }
}

pub(super) fn message(place: &str, id: &str, created: i64) -> SocialMessage {
    SocialMessage {
        account: ADA.into(),
        place: place.into(),
        id: id.into(),
        author: "bob@other.example".into(),
        kind: "message".into(),
        created,
        seq: 0,
        parent: None,
        deleted: false,
        mentions_me: false,
        unread: created > 20,
        message: json!({ "id": id, "content": { "text": format!("message {id}") } }),
        reactions: vec![ReactionSum {
            key: "👍".into(),
            count: 2,
            mine: false,
        }],
    }
}

/// The places, by id, as each side was left.
fn places() -> Vec<SocialPlace> {
    use PlaceKind::{Channel, Conversation};
    let marks = [(30, "m3"), (20, "m2")];
    let both = cursors(read(&marks, Some("o1")), read(&marks, None));
    vec![
        place("a run", Channel, cursors(read(&marks, Some("o1")), named())),
        place("a whole run", Channel, cursors(read(&marks, None), named())),
        place("both runs", Conversation, both),
        place(
            "a run, empty",
            Conversation,
            cursors(read(&marks, None), read(&[], None)),
        ),
        place(
            "not there, a run",
            Conversation,
            cursors(not_there(), read(&marks, None)),
        ),
        place(
            "empty",
            Channel,
            cursors(read(&[], Some("o1")), Side::default()),
        ),
        place("not there", Conversation, cursors(not_there(), named())),
        place("unknown", Channel, PlaceCursors::default()),
        place("named", Channel, cursors(named(), named())),
    ]
}

/// A format 8 store with mail, and with Ada's social account, its places,
/// their messages (one in each by her, so when she last posted there is
/// kept) and read markers, a draft, a post queued, and a notification.
/// Format 8 is not released: the store is built by this code, from 0.1.42's
/// schema, and recorded as of format 8.
fn format_8_store(root: &std::path::Path) -> Store {
    released_store(root, RELEASED[3]);
    let store = Store::open(root).unwrap();
    store.put_social_account(&account()).unwrap();
    store.put_social_group(&group()).unwrap();
    for place in places() {
        store.put_social_place(&place).unwrap();
        for (created, id) in [(10, "m1"), (20, "m2"), (30, "m3")] {
            let id = format!("{}/{id}", place.id);
            let mut message = message(&place.id, &id, created);
            if created == 20 {
                message.author = ADA.into();
            }
            store.put_social_message(&message, &id).unwrap();
        }
    }
    store.put_social_draft(&draft()).unwrap();
    let change = SocialChange::Profile(ProfileChange::default());
    store
        .queue_social_change(ADA, "c1", None, &change, 1)
        .unwrap();
    let notification = SocialNotification {
        account: ADA.into(),
        id: "n1".into(),
        created: 5,
        read: false,
        notification: json!({ "id": "n1", "type": "mention" }),
    };
    store.put_social_notification(&notification).unwrap();
    record_format(&store, FROM).unwrap();
    store
}

fn account() -> SocialAccount {
    SocialAccount {
        actor: ADA.into(),
        state: SocialAccountState::Active,
        profile: Some(json!({ "handle": "ada" })),
        settings: None,
        key_id: Some("dk_1".into()),
        added: None,
        read_guessed: Default::default(),
        keeps_read_markers: true,
    }
}

fn group() -> SocialGroup {
    SocialGroup {
        account: ADA.into(),
        uri: GROUP.into(),
        provider: "groups.example".into(),
        group: json!({ "id": GROUP, "name": "Group" }),
        role: Some("member".into()),
        found: GroupFound::Member,
        notices: None,
        asked_page: None,
        unconfirmed: false,
    }
}

fn draft() -> SocialDraft {
    SocialDraft {
        id: "d1".into(),
        account: ADA.into(),
        place: Some("a run".into()),
        reply_to: Some("a run/m1".into()),
        updated: 10,
        kind: ContentKind::Article,
        title: Some("Title".into()),
        body: "# Hello".into(),
        tags: vec![],
        cover: None,
        attachments: vec![],
        edits: None,
        proposal: None,
    }
}

/// Every object of every type in the store, by type and id, field by field.
type Dump = BTreeMap<String, BTreeMap<u64, BTreeMap<String, Value>>>;

fn dump(store: &Store) -> Dump {
    let schema = rhypedb_schema::parser::parse_schema(crate::SCHEMA).unwrap();
    let mut dump = Dump::new();
    for name in schema.types.keys() {
        let objects = dump.entry(name.clone()).or_default();
        for mut object in store.db.scan_type(name).unwrap() {
            object.ensure_fields_deserialized();
            objects.insert(object.id, object.fields.into_iter().collect());
        }
    }
    dump
}

/// The same, without what the step may change: the format, and how far
/// each place was read.
fn all_else(mut dump: Dump) -> Dump {
    for info in dump.get_mut(INFO).unwrap().values_mut() {
        assert!(info.remove("version").is_some());
    }
    for place in dump.get_mut("SocialPlace").unwrap().values_mut() {
        let Some(Value::Json(record)) = place.get_mut("record") else {
            panic!("a place's record: {place:?}");
        };
        assert!(record.as_object_mut().unwrap().remove("cursors").is_some());
    }
    dump
}

fn cursors_of(store: &Store) -> BTreeMap<String, PlaceCursors> {
    let places = places().into_iter().map(|p| {
        let kept = store.social_place(ADA, &p.id).unwrap().expect("the place");
        (p.id, kept.cursors)
    });
    places.collect()
}

/// `after` is `before` with every run forgotten: a side that had one is
/// now one nothing is known of, under a new stamp, and every other side is
/// as it was, stamp and all.
fn assert_runs_forgotten(
    before: &BTreeMap<String, PlaceCursors>,
    after: &BTreeMap<String, PlaceCursors>,
) {
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (id, was) in before {
        for sent in [false, true] {
            let (was, now) = (was.side(sent), after[id].side(sent));
            if was.run().is_some() {
                assert!(!now.is_known(), "{id}, sent {sent}: {now:?}");
                assert_eq!(now.resume(), None, "{id}, sent {sent}");
                assert_ne!(now.stamp(), was.stamp(), "{id}, sent {sent}");
                assert_ne!(now.stamp(), Stamp::default(), "{id}, sent {sent}");
            } else {
                assert_eq!(now, was, "{id}, sent {sent}");
            }
        }
    }
}

#[test]
fn a_store_of_format_8_forgets_its_runs_and_keeps_all_else() {
    let dir = tempfile::tempdir().unwrap();
    let store = format_8_store(dir.path());
    let (before, cursors) = (dump(&store), cursors_of(&store));
    let runs = cursors.values().flat_map(|c| [c.side(false), c.side(true)]);
    assert_eq!(runs.filter(|s| s.run().is_some()).count(), 6, "{cursors:?}");
    for (name, objects) in [
        ("Message", 1),
        ("MessageContent", 1),
        ("Label", 1),
        ("SocialMessage", 27),
        ("SocialMessageContent", 27),
        ("SocialLastPosted", 9),
        ("SocialDraft", 1),
        ("SocialOutbox", 1),
        ("SocialNotification", 1),
        ("SocialGroup", 1),
    ] {
        assert_eq!(before[name].len(), objects, "{name}");
    }
    drop(store);

    let store = Store::open(dir.path()).expect("it opens");
    assert_eq!(recorded_format(&store), CURRENT);
    assert_runs_forgotten(&cursors, &cursors_of(&store));
    let after = dump(&store);
    assert_eq!(all_else(after.clone()), all_else(before));
    // What is read of the places is as it was, by what reads it too.
    for p in places() {
        let kept = store.social_place(ADA, &p.id).unwrap().unwrap();
        assert_eq!(
            SocialPlace {
                cursors: p.cursors.clone(),
                ..kept
            },
            p
        );
        let ids = store.social_place_message_ids(ADA, &p.id).unwrap();
        assert_eq!(ids.len(), 3, "{}", p.id);
        assert_eq!(store.social_last_posted(ADA, &p.id).unwrap(), Some(20));
    }

    // Done again, it changes nothing more.
    store.forget_runs().unwrap();
    assert_eq!(dump(&store), after);
}

#[test]
fn a_step_stopped_part_way_is_finished_by_the_next_opening() {
    let dir = tempfile::tempdir().unwrap();
    let store = format_8_store(dir.path());
    let (before, cursors) = (dump(&store), cursors_of(&store));
    // The process dies after two places were written.
    store.fail_writes_after(Some(2));
    store.forget_runs().expect_err("the third write fails");
    store.fail_writes_after(None);
    let partly = cursors_of(&store);
    let done = partly.iter().filter(|(id, c)| cursors[*id] != **c);
    assert_eq!(done.count(), 2, "two places were written");
    assert_eq!(recorded_format(&store), FROM);
    drop(store);

    let store = Store::open(dir.path()).expect("it opens");
    assert_eq!(recorded_format(&store), CURRENT);
    let now = cursors_of(&store);
    assert_runs_forgotten(&cursors, &now);
    // The places written before it stopped are as they were left then.
    for (id, left) in &partly {
        if *left != cursors[id] {
            assert_eq!(&now[id], left, "{id}");
        }
    }
    assert_eq!(all_else(dump(&store)), all_else(before));
}

#[test]
fn a_place_whose_record_or_cursors_do_not_read_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let store = format_8_store(dir.path());
    let mut cursors = cursors_of(&store);
    // "a run" keeps cursors that are no cursors, "both runs" a record that
    // is no place's; each had a run.
    let broken = [
        ("a run", json!({ "id": "a run", "cursors": "garbage" })),
        ("both runs", json!("no record")),
    ];
    let mut objects = Vec::new();
    for (id, record) in &broken {
        let key = format!("{ADA}\u{1f}{id}");
        let kept = store.find("SocialPlace", "key", &key).unwrap().unwrap();
        let fields = FieldsBuilder::new().json("record", record).build();
        store.db_update("SocialPlace", kept.id(), fields).unwrap();
        objects.push(kept.id());
    }
    let before = dump(&store);
    for (id, _) in &broken {
        cursors.remove(*id);
    }
    drop(store);

    let store = Store::open(dir.path()).expect("it opens");
    assert_eq!(recorded_format(&store), CURRENT);
    let after = dump(&store);
    // The two are as they were, field by field, and so are their messages.
    for object in &objects {
        let (was, is) = (
            &before["SocialPlace"][object],
            &after["SocialPlace"][object],
        );
        assert_eq!(is, was, "place {object}");
    }
    assert_eq!(after["SocialMessage"], before["SocialMessage"]);
    // The others forget their runs as ever.
    let now = places().into_iter().filter_map(|p| {
        let id = p.id;
        (!broken.iter().any(|(b, _)| *b == id)).then(|| {
            let kept = store.social_place(ADA, &id).unwrap().expect("the place");
            (id, kept.cursors)
        })
    });
    assert_runs_forgotten(&cursors, &now.collect());
}
