//! Opening a store written by a release of an older format.

#[path = "format_last_posted_tests.rs"]
mod last_posted;
#[path = "format_runs_tests.rs"]
mod runs;
#[path = "format_runs_scale_tests.rs"]
mod scale;
#[path = "format_ties_tests.rs"]
mod ties;
#[path = "format_unread_tests.rs"]
mod unread;

use std::sync::Arc;

use rhypedb_engine::database::Database;

use super::{CURRENT, INFO, INFO_KEY};
use crate::codec::{Fields, FieldsBuilder};
use crate::{
    Mark, NewestPage, PlaceCursors, PlaceKind, ProfileChange, SocialAccount, SocialAccountState,
    SocialChange, SocialPlace, Stamp, Store,
};

/// The releases an upgrade starts from: their formats, and the schemas they
/// wrote, kept as they were. Postrinch 0.1.38's, 0.1.39's, 0.1.40's (0.1.41
/// wrote the same), 0.1.42's and 0.1.43's.
const RELEASED: [(u32, &str); 5] = [
    (3, include_str!("format_fixtures/schema-format-3.rhype")),
    (4, include_str!("format_fixtures/schema-format-4.rhype")),
    (5, include_str!("format_fixtures/schema-format-5.rhype")),
    (7, include_str!("format_fixtures/schema-format-7.rhype")),
    (9, include_str!("format_fixtures/schema-format-9.rhype")),
];

/// A database of `schema` and `format`, with nothing else in it.
fn database(root: &std::path::Path, format: u32, schema: &str) -> Arc<Database> {
    // A Windows checkout has CRLF line ends.
    let schema = schema.replace("\r\n", "\n");
    let schema = rhypedb_schema::parser::parse_schema(&schema).unwrap();
    let db = Database::open(schema, root.join("db")).unwrap();
    let info = FieldsBuilder::new()
        .str("key", INFO_KEY)
        .u32("version", format)
        .build();
    db.create(INFO, info).unwrap();
    db
}

/// A store as a release leaves it: its schema, its format, and an account
/// with a label, a thread and a message in it.
fn released_store(root: &std::path::Path, (format, schema): (u32, &str)) {
    let db = database(root, format, schema);
    let account = FieldsBuilder::new()
        .str("key", "ada@example.org")
        .str("address", "ada@example.org")
        .str("provider", "google")
        .json("state", &postrinch_model::AccountState::Active)
        .build();
    let account = db.create("Account", account).unwrap().id;
    let label = FieldsBuilder::new()
        .str("key", "ada@example.org\u{1f}INBOX")
        .relation("account", account)
        .str("provider_id", "INBOX")
        .str("name", "INBOX")
        .json(
            "kind",
            &postrinch_model::LabelKind::System(postrinch_model::SystemLabel::Inbox),
        )
        .build();
    db.create("Label", label).unwrap();
    let thread = FieldsBuilder::new()
        .str("key", "ada@example.org\u{1f}t1")
        .relation("account", account)
        .str("provider_id", "t1")
        .build();
    let thread = db.create("Thread", thread).unwrap().id;
    let message = FieldsBuilder::new()
        .str("key", "ada@example.org\u{1f}m1")
        .relation("thread", thread)
        .str("provider_id", "m1")
        .str("subject", "Hello")
        .str("snippet", "Hello there")
        .datetime("received", 1_700_000_000_000)
        .bool("unread", true)
        .bool("starred", false)
        .bool("has_attachments", false)
        .u64("size", 120)
        .bool("downloaded", true)
        .build();
    let message = db.create("Message", message).unwrap().id;
    let headers = postrinch_model::MessageHeaders {
        subject: Some("Hello".into()),
        ..Default::default()
    };
    let content = FieldsBuilder::new()
        .str("key", "ada@example.org\u{1f}m1")
        .relation("message", message);
    let content = if format < 6 {
        // As releases before format 6 wrote it: the body in body_text, and
        // again at the end of the search text.
        content
            .str("search_text", format!("Hello\n\n{RELEASED_BODY}"))
            .str("body_text", RELEASED_BODY)
    } else {
        // In the search text alone, from where it says.
        let (search_text, start) = crate::messages::search_text(&headers, RELEASED_BODY);
        content
            .str("search_text", search_text)
            .u64("body_start", start)
            .null("body_text")
    };
    let content = content
        .json("headers", &headers)
        .json(
            "attachments",
            &Vec::<postrinch_model::AttachmentInfo>::new(),
        )
        .build();
    db.create("MessageContent", content).unwrap();
    drop(db);
}

/// The body of the message in a release's store.
const RELEASED_BODY: &str = "Hello there, Ada. Café at noon?";

fn recorded_format(store: &Store) -> u32 {
    let info = store.find(INFO, "key", INFO_KEY).unwrap().unwrap();
    Fields::u32(&info, "version").unwrap()
}

#[test]
fn a_released_store_is_upgraded_and_keeps_its_mail() {
    for released in RELEASED {
        a_release_is_upgraded_and_keeps_its_mail(released);
    }
}

fn a_release_is_upgraded_and_keeps_its_mail(released: (u32, &str)) {
    let dir = tempfile::tempdir().unwrap();
    released_store(dir.path(), released);

    let store = Store::open(dir.path()).expect("the release's store opens");
    assert_eq!(recorded_format(&store), CURRENT);
    let accounts = store.accounts().unwrap();
    assert_eq!(accounts.len(), 1);
    let ada = &accounts[0].address;
    assert_eq!(store.message_ids(ada).unwrap().len(), 1);
    // Its body is read from where it is kept now, and found as before.
    let m1 = postrinch_model::ProviderMessageId("m1".into());
    let message = store.message(ada, &m1).unwrap().expect("the message reads");
    assert_eq!(message.body_text, RELEASED_BODY);
    let find = crate::Find {
        text: Some("+café +noon".into()),
        ..Default::default()
    };
    let found = store.find_messages(&find).unwrap();
    assert_eq!(found.iter().map(|f| &f.id).collect::<Vec<_>>(), [&m1]);
    // And so once it is kept once, where it was not yet.
    let kept_once = usize::from(released.0 < 6);
    assert_eq!(store.keep_bodies_once().unwrap(), kept_once);
    let message = store.message(ada, &m1).unwrap().expect("the message reads");
    assert_eq!(message.body_text, RELEASED_BODY);
    assert_eq!(store.find_messages(&find).unwrap(), found);
    assert!(store.social_accounts().unwrap().is_empty());

    // What the new format holds is written and kept.
    let account = SocialAccount {
        actor: "ada@groups.example".into(),
        state: SocialAccountState::Active,
        profile: None,
        settings: None,
        key_id: Some("dk_1".into()),
        added: None,
        read_guessed: Default::default(),
        keeps_read_markers: false,
    };
    store.put_social_account(&account).unwrap();
    // The release's info has no outbox counter yet: the first change takes
    // the first number.
    let change = &SocialChange::Profile(ProfileChange::default());
    let queued = store
        .queue_social_change(&account.actor, "c1", None, change, 1)
        .unwrap();
    assert_eq!(queued.seq, 1);
    let mut place = ran_place(&account.actor);
    store.put_social_place(&place).unwrap();
    drop(store);
    let store = Store::open(dir.path()).expect("the upgraded store opens again");
    let kept = store.social_place(&account.actor, &place.id).unwrap();
    assert_eq!(kept.as_ref(), Some(&place));
    // A place with nothing read, as one is first kept.
    place.cursors = PlaceCursors::default();
    store.put_social_place(&place).unwrap();
    let kept = store.social_place(&account.actor, &place.id).unwrap();
    assert!(!kept.unwrap().cursors.side(false).is_known());
    assert_eq!(recorded_format(&store), CURRENT);
    assert_eq!(store.social_accounts().unwrap(), [account]);
    assert_eq!(store.accounts().unwrap().len(), 1);
}

#[test]
fn a_development_store_of_format_4_gains_draft_uploads() {
    // The type joined format 4 before any release wrote that format, so
    // development builds' stores of format 4 lack it.
    let dir = tempfile::tempdir().unwrap();
    let (format, schema) = RELEASED[1];
    let schema = schema.replace("\r\n", "\n");
    let (before, rest) = schema.split_once("type SocialDraftUpload {").unwrap();
    let (_, after) = rest.split_once("\n}\n").unwrap();
    drop(database(dir.path(), format, &format!("{before}{after}")));

    let store = Store::open(dir.path()).expect("it opens");
    assert_eq!(recorded_format(&store), CURRENT);
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
}

/// A place of `account`'s whose newest page was read.
fn ran_place(account: &str) -> SocialPlace {
    let mut place = SocialPlace {
        account: account.to_owned(),
        id: "https://groups.example/api/groups/g1/channels/c1".into(),
        kind: PlaceKind::Channel,
        group: None,
        followed: false,
        last_activity: None,
        object: serde_json::json!({}),
        cursors: PlaceCursors::default(),
        read_marker: None,
        notices: None,
        muted: false,
    };
    let mark = |at, id: &str| Mark { at, id: id.into() };
    let page = NewestPage {
        marks: vec![mark(2, "m2"), mark(1, "m1")],
        resume: Some("live".into()),
        next: Some("older".into()),
    };
    let side = place.cursors.side_mut(false);
    let asked = side.clone();
    assert!(side.begin(&asked, page, Stamp::fresh()));
    place
}

const ADA: &str = "ada@groups.example";

/// A place's record as format 4 wrote it.
fn format_4_place(id: &str, kind: PlaceKind, cursors: &str) -> serde_json::Value {
    serde_json::json!({
        "account": ADA,
        "id": id,
        "kind": kind,
        "group": null,
        "followed": true,
        "last_activity": 20_000,
        "object": { "name": id, "unknown": [1, 2] },
        "cursors": serde_json::from_str::<serde_json::Value>(cursors).unwrap(),
        "read_marker": "m1",
        "notices": null,
        "muted": true,
    })
}

fn put_record(db: &Database, kind: PlaceKind, id: &str, record: &serde_json::Value) {
    let fields = FieldsBuilder::new()
        .str("key", format!("{ADA}\u{1f}{id}"))
        .str("account", ADA)
        .str("kind", kind.name())
        .bool("followed", true)
        .datetime("last_activity", 20_000)
        .json("record", record)
        .build();
    db.create("SocialPlace", fields).unwrap();
}

/// A message in the place `place`.
fn put_message(db: &Database, place: &str) {
    let fields = FieldsBuilder::new()
        .str("key", format!("{ADA}\u{1f}{}\u{1f}m2", place))
        .str("author", ADA)
        .str("kind", "message")
        .bool("deleted", false)
        .bool("mentions_me", false)
        .str("place", format!("{ADA}\u{1f}{}", place))
        .datetime("created", 20_000)
        .bool("unread", true)
        .build();
    db.create("SocialMessage", fields).unwrap();
}

/// What a side's cursors said in format 4, as its JSON has the host's
/// `live`, `older`, `complete` and `reach`; whether a message of the place
/// is `here`; and what that is kept as, where nothing says where events
/// resume from and no run is kept: where the page below starts, whether all
/// of it is here, and whether anything is known of it.
struct Said {
    id: &'static str,
    kind: PlaceKind,
    parts: &'static str,
    here: bool,
    older: Option<&'static str>,
    complete: bool,
    known: bool,
}

const A_RUN: &str = r#"{"top":{"at":20,"id":"m2"},"bottom":{"at":10,"id":"m1"}}"#;
const NO_RUN: &str = r#"{"top":null,"bottom":null}"#;

/// What is said of a place nothing of which is here, and is kept as
/// nothing known.
fn said(id: &'static str, kind: PlaceKind, parts: &'static str) -> Said {
    Said {
        id,
        kind,
        parts,
        here: false,
        older: None,
        complete: false,
        known: false,
    }
}

/// What 0.1.39 kept, in each way it did.
fn all_said() -> Vec<Said> {
    use PlaceKind::{Channel, Conversation};
    vec![
        // A run may hold what was missed, as one taken for whole does: none
        // is kept, whatever went with it, and the side is read again.
        Said {
            here: true,
            ..said("a run", Channel, r#"["c9","o1",false,RUN]"#)
        },
        Said {
            here: true,
            ..said("a whole run", Conversation, r#"["c9",null,true,RUN]"#)
        },
        Said {
            here: true,
            ..said("a run to be found", Channel, "[null,null,false,RUN]")
        },
        said("a run of none here", Channel, r#"["c9",null,true,RUN]"#),
        // Read and found empty, or not there, with nothing here.
        Said {
            complete: true,
            known: true,
            ..said("empty", Channel, "[null,null,true,NONE]")
        },
        Said {
            complete: true,
            known: true,
            ..said("not there", Conversation, "[null,null,true,NONE]")
        },
        Said {
            older: Some("o1"),
            known: true,
            ..said("an empty page", Channel, r#"[null,"o1",false,NONE]"#)
        },
        // A message here says otherwise.
        Said {
            here: true,
            ..said("empty, one here", Channel, "[null,null,true,NONE]")
        },
        Said {
            here: true,
            ..said("not there, one here", Conversation, "[null,null,true,NONE]")
        },
        Said {
            here: true,
            ..said(
                "an empty page, one here",
                Channel,
                r#"[null,"o1",false,NONE]"#,
            )
        },
        // An event may have moved these past what was missed.
        said("empty, moved", Conversation, r#"["c9",null,true,NONE]"#),
        Said {
            here: true,
            ..said("no run", Channel, r#"["c9","o1",false,null]"#)
        },
        Said {
            here: true,
            ..said("unread", Channel, "[null,null,false,null]")
        },
    ]
}

/// The record's cursors, with the said on the host's side, or the other.
fn cursors_json(said: &Said, sent: bool) -> String {
    let parts = said.parts.replace("RUN", A_RUN).replace("NONE", NO_RUN);
    let parts: Vec<serde_json::Value> = serde_json::from_str(&parts).unwrap();
    let none = serde_json::json!([null, null, false, null]);
    let none = none.as_array().unwrap().clone();
    let (host, other) = if sent { (none, parts) } else { (parts, none) };
    serde_json::json!({
        "live": host[0], "older": host[1], "complete": host[2], "reach": host[3],
        "sent": other[0], "older_sent": other[1], "sent_complete": other[2],
        "reach_sent": other[3],
    })
    .to_string()
}

#[test]
fn the_places_of_the_last_release_keep_what_is_certain_of_how_far_they_were_read() {
    for sent in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), RELEASED[1].0, RELEASED[1].1);
        for said in all_said() {
            let record = format_4_place(said.id, said.kind, &cursors_json(&said, sent));
            put_record(&db, said.kind, said.id, &record);
            if said.here {
                put_message(&db, said.id);
            }
        }
        drop(db);

        let store = Store::open(dir.path()).expect("it opens");
        assert_eq!(recorded_format(&store), CURRENT);
        let check = |store: &Store| -> Vec<SocialPlace> {
            let places = all_said().into_iter().map(|said| {
                let place = store.social_place(ADA, said.id).unwrap().unwrap();
                let other = place.cursors.side(!sent);
                assert!(!other.is_known(), "{}", said.id);
                let side = place.cursors.side(sent);
                assert_eq!(side.run(), None, "{}", said.id);
                assert_eq!(side.resume(), None, "{}", said.id);
                assert_eq!(side.older(), said.older, "{}", said.id);
                assert_eq!(side.is_complete(), said.complete, "{}", said.id);
                assert_eq!(side.is_known(), said.known, "{}", said.id);
                assert_ne!(side.stamp(), Stamp::default(), "{}", said.id);
                // All else is as it was.
                let mut record = serde_json::to_value(&place).unwrap();
                let was = format_4_place(said.id, said.kind, "{}");
                record["cursors"] = was["cursors"].clone();
                assert_eq!(record, was);
                let ids = store.social_place_message_ids(ADA, said.id).unwrap();
                let here = [(20_000, "m2".to_owned())];
                assert_eq!(ids, &here[..usize::from(said.here)], "{}", said.id);
                place
            });
            places.collect()
        };
        let places = check(&store);
        // Interrupted before its format was recorded, it is done again.
        super::record_format(&store, RELEASED[1].0).unwrap();
        drop(store);
        let store = Store::open(dir.path()).expect("it opens again");
        assert_eq!(check(&store), places);
    }
}

#[test]
fn a_development_place_of_format_4_from_before_runs_is_read_again() {
    // Runs joined format 4 before any release wrote that format, so
    // development builds' places lack them, and, older still, the other
    // provider's cursors.
    let dir = tempfile::tempdir().unwrap();
    let db = database(dir.path(), RELEASED[1].0, RELEASED[1].1);
    let cursors = r#"{"live":"c9","older":"o1","complete":false}"#;
    let record = format_4_place("dm1", PlaceKind::Conversation, cursors);
    put_record(&db, PlaceKind::Conversation, "dm1", &record);
    drop(db);

    let store = Store::open(dir.path()).expect("it opens");
    let kept = store.social_place(ADA, "dm1").unwrap().unwrap();
    assert!(!kept.cursors.side(false).is_known());
    assert!(!kept.cursors.side(true).is_known());
}

#[test]
fn the_released_schemas_are_part_of_this_one() {
    // An upgrade never has to drop what a release kept: every type and
    // field of its schema is still here, of the same type.
    for (_, released) in RELEASED {
        let released = released.replace("\r\n", "\n");
        let released = rhypedb_schema::parser::parse_schema(&released).unwrap();
        let current = rhypedb_schema::parser::parse_schema(crate::SCHEMA).unwrap();
        for old in released.types.values() {
            let new = current
                .get_type(&old.name)
                .unwrap_or_else(|| panic!("{} is gone", old.name));
            for field in &old.fields {
                let kept = new
                    .get_field(&field.name)
                    .unwrap_or_else(|| panic!("{}.{} is gone", old.name, field.name));
                assert_eq!(
                    format!("{:?}", kept.field_type),
                    format!("{:?}", field.field_type),
                    "{}.{} changed type",
                    old.name,
                    field.name
                );
            }
        }
    }
}
