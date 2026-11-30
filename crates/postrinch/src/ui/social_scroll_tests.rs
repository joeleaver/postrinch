use super::*;

fn ends(of: &str, oldest: &str, newest: &str) -> Ends {
    let at = |id: &str| MessageAt {
        account: "sam@forumall.example".into(),
        place: "general".into(),
        id: id.into(),
    };
    Ends {
        of: of.into(),
        oldest: at(oldest),
        newest: at(newest),
    }
}

#[test]
fn a_list_knows_opening_from_a_new_message_and_from_older_ones() {
    let now = ends("rust", "b", "d");
    assert_eq!(moved(None, &now), Moved::Opened);
    assert_eq!(moved(Some(&now), &now), Moved::Same);
    assert_eq!(moved(Some(&now), &ends("rust", "a", "d")), Moved::Older);
    assert_eq!(moved(Some(&now), &ends("rust", "b", "e")), Moved::Arrived);
    // The newest page is kept to a length: both ends move.
    assert_eq!(moved(Some(&now), &ends("rust", "c", "e")), Moved::Arrived);
    // Another tab with the same newest message.
    assert_eq!(
        moved(Some(&now), &ends("rust|general", "a", "d")),
        Moved::Opened
    );
}
