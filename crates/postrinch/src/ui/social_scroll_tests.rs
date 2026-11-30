use super::*;

fn seen(of: &str, ids: &str) -> Seen {
    let at = |id: char| MessageAt {
        account: "sam@forumall.example".into(),
        place: "general".into(),
        id: id.into(),
    };
    Seen {
        of: of.into(),
        shown: ids.chars().map(at).collect(),
    }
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
