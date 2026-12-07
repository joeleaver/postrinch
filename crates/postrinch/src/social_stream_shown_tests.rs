use jiff::Zoned;
use postrinch_commands::{SocialItem, SocialPending};
use postrinch_store::{ReactionSum, SocialMessage};
use serde_json::json;

use crate::social_stream_shown::*;

const MIN: i64 = 60_000;

fn now() -> Zoned {
    "2026-11-27T12:00:00+00:00[UTC]".parse().unwrap()
}

fn at(now: &Zoned, minutes_ago: i64) -> i64 {
    now.timestamp().as_millisecond() - minutes_ago * MIN
}

fn message(id: &str, author: &str, created: i64) -> SocialMessage {
    SocialMessage {
        account: "sam@forumall.example".into(),
        place: "general".into(),
        id: id.into(),
        author: author.into(),
        kind: "message".into(),
        created,
        seq: 0,
        parent: None,
        deleted: false,
        mentions_me: false,
        unread: false,
        message: json!({ "id": id, "content": { "mime": "text/plain", "text": "hi" } }),
        reactions: vec![],
    }
}

fn item(m: SocialMessage) -> SocialItem {
    SocialItem {
        message: m,
        posted: true,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    }
}

fn shown(m: SocialMessage) -> Shown {
    Shown {
        item: item(m),
        html: "<p>hi</p>".into(),
        place: None,
        media: Vec::new(),
        answering: None,
    }
}

fn conts(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            Row::Day { label, .. } => format!("[{label}]"),
            Row::Message { shown, cont } => {
                format!("{}{}", shown.message().id, if *cont { "+" } else { "" })
            }
        })
        .collect()
}

/// The keys of `rows`, in order.
fn keys(rows: &[Row]) -> Vec<String> {
    rows.iter().map(Row::key).collect()
}

#[test]
fn no_row_moves_when_midnight_passes() {
    // A message last night, shown under "Today"; this morning another
    // after it, and the first is under "Yesterday".
    let night = now().checked_add(jiff::Span::new().hours(11)).unwrap();
    let morning = night.checked_add(jiff::Span::new().hours(10)).unwrap();
    let first = shown(message("a", "seth@far.example", at(&night, 5)));
    let second = shown(message("b", "ada@groups.example", at(&morning, 1)));
    let before = keys(&rows(std::slice::from_ref(&first), &night));
    let after = keys(&rows(&[first, second], &morning));
    // What both show, they show in the same order: a keyed list then has
    // nothing to move, only rows to put in and take out.
    let kept: Vec<&String> = before.iter().filter(|k| after.contains(k)).collect();
    let still: Vec<&String> = after.iter().filter(|k| before.contains(k)).collect();
    assert_eq!(kept, still);
    assert!(
        !after.contains(&before[0]),
        "last night's heading is drawn again: {before:?} {after:?}"
    );
}

#[test]
fn a_run_of_one_authors_messages_shows_one_name_and_each_day_its_heading() {
    let now = now();
    let list = [
        shown(message("a", "mira@forumall.app", at(&now, 26 * 60))),
        shown(message("b", "mira@forumall.app", at(&now, 26 * 60 - 2))),
        shown(message("c", "tomas@sonic.example", at(&now, 26 * 60 - 3))),
        shown(message("d", "Mira@Forumall.app", at(&now, 30))),
        shown(message("e", "mira@forumall.app", at(&now, 29))),
        // Ten minutes on: a new run.
        shown(message("f", "mira@forumall.app", at(&now, 19))),
    ];
    let rows = rows(&list, &now);
    assert_eq!(
        conts(&rows),
        ["[Yesterday]", "a", "b+", "c", "[Today]", "d", "e+", "f"]
    );
}

#[test]
fn a_deleted_message_or_another_place_breaks_a_run() {
    let now = now();
    let mut gone = message("b", "mira@forumall.app", at(&now, 9));
    gone.deleted = true;
    let mut elsewhere = message("d", "mira@forumall.app", at(&now, 7));
    elsewhere.place = "ofscp".into();
    let list = [
        shown(message("a", "mira@forumall.app", at(&now, 10))),
        shown(gone),
        shown(message("c", "mira@forumall.app", at(&now, 8))),
        shown(elsewhere),
    ];
    assert_eq!(conts(&rows(&list, &now)), ["[Today]", "a", "b", "c", "d"]);
}

#[test]
fn a_reply_listed_apart_shows_by_itself() {
    let now = now();
    let apart = |id: &str, ago: i64| {
        let mut s = shown(message(id, "mira@forumall.app", at(&now, ago)));
        s.item.apart = true;
        s
    };
    let list = [
        shown(message("a", "mira@forumall.app", at(&now, 10))),
        apart("b", 9),
        apart("c", 8),
        shown(message("d", "mira@forumall.app", at(&now, 7))),
    ];
    assert_eq!(conts(&rows(&list, &now)), ["[Today]", "a", "b", "c", "d"]);
}

#[test]
fn days_and_times_read_as_the_mockup_has_them() {
    let now = now();
    assert_eq!(day_heading(now.date(), &now), "Today");
    assert_eq!(
        day_heading(now.date().yesterday().unwrap(), &now),
        "Yesterday"
    );
    assert_eq!(
        day_heading("2026-11-02".parse().unwrap(), &now),
        "Monday 2 November"
    );
    assert_eq!(
        day_heading("2025-12-31".parse().unwrap(), &now),
        "Wednesday 31 December 2025"
    );
    assert_eq!(time_of(at(&now, 30), now.time_zone()), "11:30");
    assert_eq!(when_of(at(&now, 30), &now), "11:30");
    assert_eq!(when_of(at(&now, 20 * 60), &now), "Yesterday 16:00");
    assert_eq!(when_of(at(&now, 3 * 24 * 60), &now), "Tue 12:00");
    assert_eq!(when_of(at(&now, 30 * 24 * 60), &now), "28 Oct 12:00");
}

#[test]
fn an_author_is_named_by_handle_and_whole_address() {
    assert_eq!(
        author_names("mira@forumall.app"),
        ("mira".to_owned(), "@mira@forumall.app".to_owned())
    );
    assert_eq!(author_names("@ada@ofscp.org").1, "@ada@ofscp.org");
    assert_eq!(initial("tomas@sonic.example"), "T");
    assert_eq!(initial("_x@a.example"), "X");
    assert_eq!(face_color("Ada@ofscp.org"), face_color("ada@ofscp.org"));
}

#[test]
fn replies_say_how_many() {
    assert_eq!(replies_line(0), None);
    assert_eq!(replies_line(1).as_deref(), Some("1 reply"));
    assert_eq!(replies_line(4).as_deref(), Some("4 replies"));
}

#[test]
fn only_ones_own_sent_message_or_post_is_edited_and_only_until_edit_until() {
    let now_ms = at(&now(), 0);
    let mine = item(message("a", "Sam@forumall.example", now_ms));
    assert!(may_ever_edit(&mine));
    assert_eq!(edit_until(&mine.message), None);
    assert!(!may_ever_edit(&item(message(
        "b",
        "mira@forumall.app",
        now_ms
    ))));
    // One's own article and memo are edited too; a reaction never is.
    for (kind, edited) in [("article", true), ("memo", true), ("reaction", false)] {
        let mut post = mine.clone();
        post.message.kind = kind.into();
        assert_eq!(may_ever_edit(&post), edited, "{kind}");
    }
    let mut sending = mine.clone();
    sending.posted = false;
    assert!(!may_ever_edit(&sending));
    let mut gone = mine.clone();
    gone.message.deleted = true;
    assert!(!may_ever_edit(&gone));
    let mut until = mine;
    until.message.message["permissions"] = json!({ "editUntil": "2026-11-27T11:00:00Z" });
    assert_eq!(
        edit_until(&until.message),
        Some(
            "2026-11-27T11:00:00Z"
                .parse::<jiff::Timestamp>()
                .unwrap()
                .as_millisecond()
        )
    );
}

#[test]
fn showing_marks_read_the_newest_unread_of_each_place() {
    let now = now();
    let unread = |id: &str, place: &str, ago: i64| {
        let mut m = message(id, "mira@forumall.app", at(&now, ago));
        m.place = place.into();
        m.unread = true;
        item(m)
    };
    let mut sending = unread("z", "general", 0);
    sending.posted = false;
    let read = item(message("r", "mira@forumall.app", at(&now, 1)));
    let items = [
        unread("a", "general", 10),
        unread("b", "general", 5),
        unread("c", "ofscp", 3),
        read,
        sending,
    ];
    assert_eq!(
        to_mark(&items, &[]),
        [
            ("sam@forumall.example".into(), "general".into(), "b".into()),
            ("sam@forumall.example".into(), "ofscp".into(), "c".into()),
        ]
    );
    // A message marked unread keeps its place from being marked read
    // again by showing it.
    let kept = [crate::social_stream::MessageAt::of(&items[0])];
    assert_eq!(
        to_mark(&items, &kept),
        [("sam@forumall.example".into(), "ofscp".into(), "c".into())]
    );
}

#[test]
fn showing_a_message_marks_read_the_newest_unread_reply_under_it() {
    use postrinch_commands::SocialReplyAt;
    let now = now();
    let with_reply = |id: &str, ago: i64, unread: bool, reply: &str, reply_ago: i64| {
        let mut m = message(id, "mira@forumall.app", at(&now, ago));
        m.unread = unread;
        let mut item = item(m);
        item.replies = 2;
        item.newest_unread_reply = Some(SocialReplyAt {
            id: reply.into(),
            created: at(&now, reply_ago),
            seq: 0,
        });
        item
    };
    let general = |id: &str| {
        (
            "sam@forumall.example".to_owned(),
            "general".to_owned(),
            id.to_owned(),
        )
    };
    // Read itself, a newer reply under it unread.
    assert_eq!(
        to_mark(&[with_reply("a", 10, false, "r", 2)], &[]),
        [general("r")]
    );
    // A newer message shown takes the older reply with it.
    let newer = {
        let mut m = message("b", "mira@forumall.app", at(&now, 1));
        m.unread = true;
        item(m)
    };
    assert_eq!(
        to_mark(&[with_reply("a", 10, true, "r", 5), newer], &[]),
        [general("b")]
    );
}

#[test]
fn a_message_on_its_way_says_so_and_a_refused_one_says_why() {
    let mut sending = item(message("c1", "sam@forumall.example", 0));
    sending.posted = false;
    sending.pending = Some(SocialPending {
        client_id: "c1".into(),
        attempts: 0,
        error: None,
        refused: false,
        content: None,
    });
    assert_eq!(pending_line(&sending).as_deref(), Some("Sending…"));
    sending.pending.as_mut().unwrap().attempts = 2;
    assert_eq!(
        pending_line(&sending).as_deref(),
        Some("Sending… (trying again)")
    );
    let pending = sending.pending.as_mut().unwrap();
    pending.refused = true;
    pending.error = Some("groups.example does not allow this.".into());
    assert_eq!(
        pending_line(&sending).as_deref(),
        Some("Not sent. groups.example does not allow this.")
    );
    // Words an older version kept: a fragment, read as a sentence.
    let pending = sending.pending.as_mut().unwrap();
    pending.error = Some("its place is no longer kept".into());
    assert_eq!(
        pending_line(&sending).as_deref(),
        Some("Not sent. Its place is no longer kept.")
    );
    assert_eq!(pending_line(&item(message("a", "x@y.z", 0))), None);
}

#[test]
fn the_key_changes_with_what_shows() {
    let a = shown(message("a", "mira@forumall.app", 0));
    let mut reacted = a.clone();
    reacted.item.message.reactions.push(ReactionSum {
        key: "🔥".into(),
        count: 1,
        mine: true,
    });
    let mut replied = a.clone();
    replied.item.replies = 1;
    let mut edited = a.clone();
    edited.html = "<p>hello</p>".into();
    for changed in [&reacted, &replied, &edited] {
        assert_ne!(a.key(), changed.key());
    }
    assert_eq!(a.key(), a.clone().key());
    assert_eq!(reaction_text(&reacted.item.message.reactions[0]), "🔥 1");
    assert_eq!(written_text(a.message()), "hi");
    assert!(!edited_flag(&a));
}

fn edited_flag(s: &Shown) -> bool {
    edited(s.message())
}

#[test]
fn edited_follows_the_last_words() {
    let note = "<span class=\"smsg-edited\">(edited)</span>";
    assert_eq!(
        with_edited("<p>a</p>\n<p>b</p>\n".into()),
        format!("<p>a</p>\n<p>b {note}</p>")
    );
    assert_eq!(
        with_edited("<div>a</div>".into()),
        format!("<div>a {note}</div>")
    );
    assert_eq!(
        with_edited("<ul><li>a</li></ul>".into()),
        format!("<ul><li>a</li></ul><p>{note}</p>")
    );
}

#[test]
fn a_row_is_drawn_again_when_its_text_or_files_change_and_not_once_read() {
    let m = message("m1", "bob@far.example", 0);
    let key = shown(m.clone()).key();
    let mut unread = m.clone();
    unread.unread = true;
    assert_eq!(shown(unread).key(), key);
    let mut files = m.clone();
    files.message["attachments"] = json!([{ "id": "a" }]);
    assert_ne!(shown(files).key(), key);
    let mut text = m.clone();
    text.message["content"]["text"] = json!("hi ");
    assert_ne!(shown(text).key(), key, "the same when shown");
    let mut place = shown(m);
    place.place = Some("# general".into());
    assert_ne!(place.key(), key);
}

#[test]
fn what_was_refused_can_be_given_up_and_a_refused_post_not_deleted() {
    let mine = "sam@forumall.example";
    let mut i = item(message("m1", mine, 0));
    assert_eq!(refused_change(&i), None);
    assert!(may_delete(&i, false));
    i.pending = Some(SocialPending {
        client_id: "c1".into(),
        attempts: 1,
        error: Some("too long".into()),
        content: None,
        refused: false,
    });
    assert_eq!(refused_change(&i), None, "on its way");
    i.posted = false;
    assert!(may_delete(&i, false), "taken back");
    i.pending.as_mut().unwrap().refused = true;
    assert_eq!(refused_change(&i), Some("c1"));
    assert!(!may_delete(&i, false));
    i.posted = true;
    assert!(may_delete(&i, false));
    i.message.deleted = true;
    assert!(!may_delete(&i, false));
    assert!(!may_delete(
        &item(message("m2", "bob@far.example", 0)),
        false
    ));
}

#[test]
fn a_moderator_is_offered_delete_on_others_messages_not_gone() {
    let mut bobs = item(message("m2", "bob@far.example", 0));
    assert!(!may_delete(&bobs, false), "not theirs to delete");
    assert!(may_delete(&bobs, true));
    bobs.message.deleted = true;
    assert!(!may_delete(&bobs, true), "gone already");
    // Their own is theirs, moderator or not.
    let mine = item(message("m1", "sam@forumall.example", 0));
    assert!(may_delete(&mine, false) && may_delete(&mine, true));
}

#[test]
fn a_message_is_the_same_before_and_after_its_provider_has_it() {
    let mut sent = message("c1", "sam@forumall.example", 0);
    sent.message["clientMessageId"] = json!("c1");
    let mut confirmed = message("m1", "sam@forumall.example", 0);
    confirmed.message["clientMessageId"] = json!("c1");
    assert_eq!(lasting(&item(sent)), lasting(&item(confirmed.clone())));
    confirmed.author = "bob@far.example".into();
    assert_eq!(lasting(&item(confirmed)).id, "m1", "not ours to know");
}

#[test]
fn the_edit_window_ends_by_the_providers_clock() {
    let w = crate::social_test_world::world();
    let place = crate::social_test_world::GENERAL;
    let mut m = message("a", "Sam@forumall.example", 0);
    m.account = crate::social_test_world::ADA.into();
    m.place = place.into();
    m.message["permissions"] = json!({ "editUntil": "2026-11-27T11:00:00Z" });
    let until = providers_edit_until(&m).unwrap();
    assert_eq!(edit_until(&m), Some(until), "no offset known");
    // The provider's clock is ten minutes behind this one: it takes edits
    // until ten minutes later here.
    let provider = postrinch_store::SocialProvider {
        domain: "groups.example".into(),
        discovery: serde_json::Value::Null,
        capabilities: serde_json::Value::Null,
        clock_offset_ms: -10 * MIN,
    };
    w.store.put_social_provider(&provider).unwrap();
    assert_eq!(edit_until(&m), Some(until + 10 * MIN));
}
