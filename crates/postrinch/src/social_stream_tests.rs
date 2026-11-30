use super::*;
use crate::social_test_world::{ADA, GENERAL, to, world};

#[test]
fn only_what_is_open_and_shown_whole_marks_read() {
    let general = to(GENERAL).place;
    let loaded = Loaded {
        view: "v".into(),
        tab: Some(general.clone()),
        whole: true,
        messages: Vec::new(),
        older: false,
        ask: None,
        limit: PAGE,
        at: Stamp::default(),
        places: Vec::new(),
        thread: None,
    };
    assert!(marks(&loaded, "v", Some(&general)));
    assert!(!marks(&loaded, "other", Some(&general)));
    assert!(!marks(&loaded, "v", None), "another tab opened since");
    let filtered = Loaded {
        whole: false,
        ..loaded
    };
    assert!(!marks(&filtered, "v", Some(&general)));
}

#[test]
fn the_accounts_something_was_marked_for_are_named_once() {
    let w = world();
    w.put("m1", "bob@far.example", 1);
    w.put("m2", "bob@far.example", 2);
    let up_to = |id: &str| (ADA.to_owned(), GENERAL.to_owned(), id.to_owned());
    let both = vec![up_to("m1"), up_to("m2")];
    assert_eq!(
        mark_read(&w.commands, both.clone()),
        (vec![ADA.to_owned()], None)
    );
    assert_eq!(mark_read(&w.commands, both), (vec![], None));
    w.put("m3", "bob@far.example", 3);
    let gone = (ADA.to_owned(), "nowhere".to_owned(), "x".to_owned());
    let (accounts, error) = mark_read(&w.commands, vec![up_to("m3"), gone]);
    assert_eq!(accounts, [ADA]);
    assert!(error.is_some());
}
