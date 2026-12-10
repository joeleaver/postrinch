use postrinch_commands::{SocialItem, SocialPlaceInfo};
use postrinch_store::{PlaceCursors, PlaceKind, PlaceRef, SocialPlace};
use serde_json::json;

use super::*;
use crate::social_stream::PAGE;
use crate::social_stream_older::Stamp;
use crate::social_test_world::{ADA, GENERAL, message};

const BOB: &str = "bob@far.example";
const GROUP: &str = "https://groups.example/api/groups/g1";
/// Thursday 16 November 2023, 10:05 UTC.
const WHEN: i64 = 1_700_129_100_000;

/// A post of `kind` in #general, `minutes` after [`WHEN`].
fn post(id: &str, kind: &str, minutes: i64, object: serde_json::Value) -> Shown {
    let mut m = message(GENERAL, id, BOB, WHEN + minutes * 60_000);
    m.kind = kind.into();
    m.message = object;
    Shown {
        item: SocialItem {
            message: m,
            posted: true,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        },
        html: "<p>Library again. Bring a laptop.</p>".into(),
        place: None,
        media: Vec::new(),
        answering: None,
    }
}

fn article(id: &str, minutes: i64, title: &str) -> Shown {
    post(
        id,
        "article",
        minutes,
        json!({ "id": id, "type": "article", "title": title, "summary": "Part three." }),
    )
}

fn general() -> SocialPlaceInfo {
    SocialPlaceInfo {
        place: SocialPlace {
            account: ADA.into(),
            id: GENERAL.into(),
            kind: PlaceKind::Channel,
            group: Some(GROUP.into()),
            followed: true,
            last_activity: None,
            object: json!({ "id": GENERAL, "name": "general" }),
            cursors: PlaceCursors::default(),
            read_marker: None,
            notices: None,
            muted: false,
        },
        name: "general".into(),
        group_name: Some("Synth Makers".into()),
        unread: 0,
        mentions: 0,
        may_post: Vec::new(),
        may_reply: Vec::new(),
        may_reply_to: None,
        may_react: true,
        may_moderate: false,
        call_powers: postrinch_commands::CallPowers::default(),
        group_owner: None,
        pending: None,
    }
}

/// What a list loaded, oldest first.
fn loaded(messages: Vec<Shown>) -> Loaded {
    Loaded {
        view: "v".into(),
        tab: None::<PlaceRef>,
        whole: false,
        messages,
        older: false,
        ask: None,
        limit: PAGE,
        at: Stamp::default(),
        places: vec![general()],
        thread: None,
        list: true,
        replies: Default::default(),
        kept: None,
    }
}

fn now() -> Zoned {
    jiff::Timestamp::from_millisecond(WHEN + 3_600_000)
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::UTC)
}

#[test]
fn a_lists_rows_are_its_posts_newest_first_with_who_wrote_them() {
    let mut gone = article("gone", 3, "Gone");
    gone.item.message.deleted = true;
    let l = loaded(vec![
        article("a1", 0, "Ladder filters"),
        post("chat", "message", 1, json!({ "id": "chat" })),
        post("m1", "memo", 2, json!({ "id": "m1", "type": "memo" })),
        gone,
    ]);
    let rows = rows(&l, false, &now());
    let ids: Vec<&str> = rows.iter().map(|r| r.at.id.as_str()).collect();
    assert_eq!(ids, ["m1", "a1"]);
    let (memo, article) = (&rows[0], &rows[1]);
    assert_eq!(
        article.head,
        Head::Author {
            actor: BOB.into(),
            name: name_for_window("bob"),
            kind: PostKind::Article,
        }
    );
    assert_eq!(article.title, Some(name_for_window("Ladder filters")));
    assert_eq!(article.line, Some(name_for_window("Part three.")));
    assert_eq!(article.time, "10:05");
    assert_eq!(article.at.place, GENERAL);
    // A memo has no title: its line is what it says.
    assert_eq!(memo.title, None);
    assert_eq!(
        memo.line,
        Some(name_for_window("Library again. Bring a laptop."))
    );
    assert!(matches!(
        memo.head,
        Head::Author {
            kind: PostKind::Memo,
            ..
        }
    ));
}

#[test]
fn home_heads_each_row_with_its_group_and_channel_and_says_who_wrote_it() {
    let l = loaded(vec![article("a1", 0, "Ladder filters")]);
    let rows = rows(&l, true, &now());
    assert_eq!(
        rows[0].head,
        Head::Place {
            group: Some(GroupMark {
                uri: GROUP.into(),
                name: "Synth Makers".into(),
            }),
            channel: name_for_window("general"),
        }
    );
    let line = format!(
        "{}: {}",
        name_for_window("bob"),
        name_for_window("Part three.")
    );
    assert_eq!(rows[0].line, Some(line));
}

#[test]
fn unread_posts_are_told_apart_and_reading_one_keeps_its_row() {
    let mut read = article("a1", 0, "Read");
    read.item.message.unread = false;
    let l = loaded(vec![read, article("a2", 1, "Unread")]);
    let unread = unread(&l);
    assert_eq!(unread.len(), 1);
    assert!(unread.contains(&MessageAt::of(&l.messages[1].item)));
    // Its row is the same, read or not: only its class changes.
    let before = rows(&l, false, &now());
    let mut marked = l.clone();
    marked.messages[1].item.message.unread = false;
    assert_eq!(rows(&marked, false, &now()), before);
}

#[test]
fn a_row_is_drawn_again_when_its_post_changes() {
    let l = loaded(vec![article("a1", 0, "First")]);
    let renamed = loaded(vec![article("a1", 0, "Second")]);
    let mut edited = renamed.clone();
    edited.messages[0].html = "<p>Changed.</p>".into();
    let key = |l: &Loaded| rows(l, false, &now())[0].key.clone();
    assert_ne!(key(&l), key(&renamed));
    assert_ne!(key(&renamed), key(&edited));
}
