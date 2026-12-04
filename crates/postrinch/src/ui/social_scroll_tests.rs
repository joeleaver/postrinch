use postrinch_commands::SocialItem;
use postrinch_store::SocialMessage;
use serde_json::json;

use super::*;

const ME: &str = "sam@forumall.example";
const ANN: &str = "ann@forumall.example";

/// Message `id` of `place`, by `author`; sent, or still in the outbox.
fn message(place: &str, id: char, author: &str, posted: bool) -> Shown {
    let message = SocialMessage {
        account: ME.into(),
        place: place.into(),
        id: id.into(),
        author: author.into(),
        kind: "message".into(),
        created: 0,
        seq: 0,
        parent: None,
        deleted: false,
        mentions_me: false,
        unread: false,
        message: json!({ "id": id.to_string() }),
        reactions: vec![],
    };
    Shown {
        item: SocialItem {
            message,
            posted,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        },
        html: String::new(),
        place: None,
        media: Vec::new(),
        answering: None,
    }
}

/// Someone else's messages `ids` of "general".
fn theirs(ids: &str) -> Vec<Shown> {
    ids.chars()
        .map(|id| message("general", id, ANN, true))
        .collect()
}

fn seen(of: &str, ids: &str) -> Seen {
    Seen::of(of.into(), &theirs(ids)).unwrap()
}

#[test]
fn a_list_knows_opening_from_a_new_message_and_from_older_ones() {
    let was = seen("rust", "bcd");
    let to = |ids| moved(Some(&was), &seen("rust", ids));
    assert_eq!(moved(None, &was), Moved::Opened);
    assert_eq!(to("bcd"), Moved::Same);
    assert_eq!(to("abcd"), Moved::Older);
    assert_eq!(to("bcde"), Moved::Arrived);
    // The newest page is kept to a length: both ends move.
    assert_eq!(to("cde"), Moved::Arrived);
    // Another tab with the same newest message.
    assert_eq!(
        moved(Some(&was), &seen("rust|general", "abcd")),
        Moved::Opened
    );
}

#[test]
fn a_newest_that_was_shown_already_did_not_arrive() {
    let was = seen("rust", "bcd");
    let to = |ids| moved(Some(&was), &seen("rust", ids));
    assert_eq!(to("bc"), Moved::Same);
    assert_eq!(to("abc"), Moved::Older);
    // One gone and another come.
    assert_eq!(to("bce"), Moved::Arrived);
}

/// Loads of one list, each after the last, and how each moved.
fn loads(of: &str, each: &[&str]) -> Vec<Moved> {
    let mut last: Option<Seen> = None;
    each.iter()
        .map(|ids| {
            let now = seen(of, ids);
            let moved = moved(last.as_ref(), &now);
            last = Some(now.after(last.take()));
            moved
        })
        .collect()
}

#[test]
fn a_newest_shown_before_any_load_since_did_not_arrive() {
    // "d" leaves the list and comes back two loads on.
    let found = loads("rust", &["bcd", "bc", "bcd"]);
    assert_eq!(found, [Moved::Opened, Moved::Same, Moved::Same]);
    let found = loads("rust", &["bcd", "bc", "abc", "bcd"]);
    assert_eq!(found[3], Moved::Older);
    // Still, one never shown arrives.
    assert_eq!(loads("rust", &["bcd", "bc", "bce"])[2], Moved::Arrived);
}

#[test]
fn another_list_shown_before_is_forgotten() {
    let general = seen("rust|general", "bcd");
    let help = seen("rust|help", "x").after(Some(general));
    let back = seen("rust|general", "bcd");
    assert_eq!(moved(Some(&help), &back), Moved::Opened);
    // And what it showed counts for nothing there.
    let after = seen("rust|general", "bcd").after(Some(help.clone()));
    assert_eq!(after, seen("rust|general", "bcd"));
}

/// Where a stream showing `before`, then `now` of the same list, goes.
fn goes(before: &[Shown], now: &[Shown]) -> Go {
    let before = Seen::of("rust".into(), before).unwrap();
    let seen = Seen::of("rust".into(), now).unwrap();
    stream_goes(Some(&before), &seen, now.last().unwrap())
}

fn with(mut shown: Vec<Shown>, more: Shown) -> Vec<Shown> {
    shown.push(more);
    shown
}

#[test]
fn ones_own_new_message_goes_to_the_end() {
    let was = with(theirs("bc"), message("general", 'd', ME, true));
    // Sent from here: in the outbox, then as its provider gave it back.
    let sending = with(was.clone(), message("general", 'e', ME, false));
    assert_eq!(goes(&was, &sending), Go::End);
    let sent = with(was.clone(), message("general", 'e', ME, true));
    assert_eq!(goes(&was, &sent), Go::End);
    // An account is one whatever its case.
    let mut shouted = message("general", 'e', ME, true);
    shouted.item.message.account = ME.to_uppercase();
    shouted.item.message.author = ME.to_uppercase();
    assert_eq!(goes(&was, &with(was.clone(), shouted)), Go::End);
}

#[test]
fn others_new_messages_leave_the_stream_where_it_is() {
    let was = theirs("bcd");
    assert_eq!(goes(&was, &theirs("bcde")), Go::Stay);
    assert_eq!(goes(&was, &theirs("abcd")), Go::Hold);
    assert_eq!(goes(&was, &theirs("bcd")), Go::Stay);
    let opened = seen("rust", "bcd");
    assert_eq!(stream_goes(None, &opened, &theirs("d")[0]), Go::End);
}

#[test]
fn ones_own_message_a_page_brought_stays_where_it_is() {
    // In "All": a page of "help", of which nothing showed, brings one of
    // the person's own, written some other time.
    let was = theirs("bcd");
    let page = with(was.clone(), message("help", 'e', ME, true));
    assert_eq!(goes(&was, &page), Go::Stay);
    // Being sent from here, to it, it goes to the end all the same.
    let sending = with(was.clone(), message("help", 'e', ME, false));
    assert_eq!(goes(&was, &sending), Go::End);
    // Its own, shown before, back after it went: shown already.
    let mine = with(theirs("bc"), message("general", 'd', ME, true));
    let gone = theirs("bc");
    let before = Seen::of("rust".into(), &mine).unwrap();
    let between = Seen::of("rust".into(), &gone).unwrap().after(Some(before));
    let back = Seen::of("rust".into(), &mine).unwrap();
    let newest = mine.last().unwrap();
    assert_eq!(stream_goes(Some(&between), &back, newest), Go::Stay);
}
