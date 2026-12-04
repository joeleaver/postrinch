//! The backfill's own steps, without a provider.

use postrinch_ofscp::ofscp_core::Authority;
use postrinch_ofscp::ofscp_core::wire::Message;
use postrinch_store::{Mark, PlaceCursors, PlaceKind, SocialMessage, SocialPlace};
use serde_json::json;

use super::*;

fn held(id: &str, author: &str) -> Held {
    let message: Message = serde_json::from_value(json!({
        "id": id, "type": "message", "author": author,
        "createdAt": "2026-01-01T00:00:00Z",
        "content": { "text": "hi", "mime": "text/plain" },
    }))
    .unwrap();
    Held {
        holder: Authority::canonicalize("a.example").unwrap(),
        message,
        reactions: Vec::new(),
    }
}

const ADA: &str = "ada@a.example";
const PLACE: &str = "https://a.example/api/groups/g1/channels/c1";

fn place() -> SocialPlace {
    SocialPlace {
        account: ADA.into(),
        id: PLACE.into(),
        kind: PlaceKind::Channel,
        group: None,
        object: json!({}),
        followed: true,
        muted: false,
        notices: None,
        read_marker: None,
        last_activity: None,
        cursors: PlaceCursors::default(),
    }
}

/// Keep the messages made at the times `at`, as pages are.
fn put(store: &Store, at: &[i64]) -> NewestPage {
    for at in at {
        let m = SocialMessage {
            account: ADA.into(),
            place: PLACE.into(),
            id: format!("m{at}"),
            parent: None,
            author: "bob@a.example".into(),
            kind: "message".into(),
            created: *at,
            seq: 0,
            unread: false,
            mentions_me: false,
            deleted: false,
            message: json!({}),
            reactions: Vec::new(),
        };
        store.put_social_message(&m, "").unwrap();
    }
    let mark = |at: &i64| Mark {
        at: *at,
        id: format!("m{at}"),
    };
    NewestPage {
        marks: at.iter().map(mark).collect(),
        resume: Some("resume".into()),
        next: None,
    }
}

#[test]
fn pages_gone_with_their_place_are_not_part_of_its_run() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let kept = || store.social_place(ADA, PLACE).unwrap().unwrap().cursors;
    for begun in [false, true] {
        store.put_social_place(&place()).unwrap();
        let had = HashSet::from(["m1".to_owned()]);
        let side = || kept().side(false).clone();
        let join = |before: &Side, page: NewestPage| {
            super::join(&store, ADA, PLACE, false, before, page, &had).unwrap()
        };
        let begin = || {
            let page = put(&store, &[1]);
            assert!(matches!(join(&side(), page), Joined::Run(_)));
        };
        if begun {
            begin();
        }
        let before = side();
        // The walk's oldest page was kept, then the place left and
        // joined again, with the same run, and the walk's newest kept.
        let mut walked = put(&store, &[3, 2, 1]);
        store.remove_social_place(ADA, PLACE).unwrap();
        store.put_social_place(&place()).unwrap();
        if begun {
            begin();
        }
        let newest = put(&store, &[5, 4]).marks;
        walked.marks.splice(0..0, newest);
        let now = kept();
        assert_eq!(join(&before, walked.clone()), Joined::No, "begun: {begun}");
        assert_eq!(kept(), now);
        // Kept whole, it is.
        put(&store, &[3, 2, 1]);
        let joined = join(&before, walked.clone());
        assert_eq!(joined, Joined::Run(side().stamp()));
        assert!(side().is_complete());
        store.remove_social_place(ADA, PLACE).unwrap();
        assert_eq!(join(&before, walked), Joined::Gone);
    }
}

#[test]
fn what_is_after_the_marker_is_unread_across_pages() {
    let mut walk = Walk {
        marker: Some("m2".into()),
        passed_marker: false,
    };
    let me = &Mine::only(["ada@a.example"]);
    let newest = [held("m3", "bob@a.example"), held("m4", "ada@a.example")];
    assert_eq!(walk.unread(&newest, me), [true, false]);
    let older = [held("m1", "bob@a.example"), held("m2", "bob@a.example")];
    assert_eq!(walk.unread(&older, me), [false, false]);
}

#[test]
fn without_a_marker_everything_from_others_is_unread() {
    let mut walk = Walk {
        marker: None,
        passed_marker: false,
    };
    let page = [held("m1", "bob@a.example"), held("m2", "ada@a.example")];
    let me = &Mine::only(["ada@a.example"]);
    assert_eq!(walk.unread(&page, me), [true, false]);
}

#[test]
fn what_any_of_the_persons_accounts_wrote_is_read() {
    let mut walk = Walk {
        marker: None,
        passed_marker: false,
    };
    let page = [held("m1", "bob@a.example"), held("m2", "carl@b.example")];
    let mine = &Mine::only(["ada@a.example", "carl@b.example"]);
    assert_eq!(walk.unread(&page, mine), [true, false]);
}
