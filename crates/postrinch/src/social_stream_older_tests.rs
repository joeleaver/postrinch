use super::*;

fn place(id: &str) -> PlaceRef {
    PlaceRef {
        account: "Ada@groups.example".into(),
        id: id.into(),
    }
}

fn reach(id: &str, below: i64) -> Reach {
    Reach {
        place: place(id),
        below,
    }
}

fn loaded(older: &Older, ask: Option<&str>) -> Loaded {
    Loaded {
        view: "v".into(),
        tab: None,
        whole: true,
        messages: Vec::new(),
        older: false,
        ask: ask.map(place),
        limit: PAGE,
        at: older.wants().at,
        places: Vec::new(),
        thread: None,
        list: false,
        replies: Default::default(),
        kept: None,
    }
}

const PAGE_OF_REPLIES: Answer = Answer::Page {
    shown: 0,
    more: true,
};

#[test]
fn the_place_that_goes_back_the_least_far_is_asked_and_sets_the_floor() {
    let two = [reach("quiet", 10), reach("busy", 50), reach("old", 1)];
    assert_eq!(next(&two), Some(&place("busy")));
    assert_eq!(floor(&two), Some(50));
    assert_eq!((next(&[]), floor(&[])), (None, None));
}

#[test]
fn a_place_nothing_is_kept_of_is_asked_first_and_hides_nothing() {
    let reaches = [reach("busy", 50), reach("new", i64::MAX)];
    assert_eq!(next(&reaches), Some(&place("new")));
    assert_eq!(floor(&reaches), Some(50));
    assert_eq!(floor(&[reach("new", i64::MAX)]), None);
}

#[test]
fn the_store_runs_out_before_a_provider_is_asked() {
    let older = Older::default();
    let mut l = loaded(&older, Some("a"));
    l.older = true;
    assert_eq!(older.step(&l, PAGE, true), Step::ShowMore(2 * PAGE));
    assert_eq!(older.step(&l, PAGE, false), Step::Nothing);
    l.older = false;
    assert_eq!(older.step(&l, PAGE, true), Step::Ask(place("a")));
    assert_eq!(older.step(&l, PAGE, false), Step::Nothing);
    l.ask = None;
    assert_eq!(older.step(&l, PAGE, true), Step::Nothing);
}

#[test]
fn nothing_more_is_asked_for_until_what_was_is_in() {
    let mut older = Older::default();
    let before = loaded(&older, Some("a"));
    assert_eq!(older.step(&before, 2 * PAGE, true), Step::Nothing);
    let asked = older.ask(place("a")).unwrap();
    assert_eq!(older.step(&before, PAGE, true), Step::Nothing);
    assert_eq!(older.ask(place("b")), None, "one at a time");
    let page = Answer::Page {
        shown: 3,
        more: true,
    };
    assert!(older.answered(&asked, page));
    // The stream as it was before the answer says nothing of what is next.
    assert_eq!(older.step(&before, PAGE, true), Step::Nothing);
    let after = loaded(&older, Some("b"));
    assert_eq!(older.step(&after, PAGE, true), Step::Ask(place("b")));
}

#[test]
fn a_page_of_replies_is_followed_by_the_next_by_itself() {
    let mut older = Older::default();
    let asked = older.ask(place("a")).unwrap();
    older.answered(&asked, PAGE_OF_REPLIES);
    let l = loaded(&older, Some("a"));
    assert_eq!(older.step(&l, PAGE, false), Step::Ask(place("a")));
    // What the store has goes first.
    let more = Loaded {
        older: true,
        ..l.clone()
    };
    assert_eq!(older.step(&more, PAGE, false), Step::Nothing);
    let asked = older.ask(place("a")).unwrap();
    older.answered(
        &asked,
        Answer::Page {
            shown: 1,
            more: true,
        },
    );
    let l = loaded(&older, Some("a"));
    assert_eq!(older.step(&l, PAGE, false), Step::Nothing);
}

#[test]
fn at_the_beginning_nothing_is_asked_and_the_engine_says_where_that_is() {
    let mut older = Older::default();
    let before = loaded(&older, Some("a"));
    let asked = older.ask(place("a")).unwrap();
    let last = Answer::Page {
        shown: 0,
        more: false,
    };
    older.answered(&asked, last);
    assert_eq!(older.line(), None);
    // A stream read before the answer doesn't ask for it again, nor does
    // one read after, when the engine has nothing to ask.
    for near_top in [true, false] {
        assert_eq!(older.step(&before, PAGE, near_top), Step::Nothing);
        let after = loaded(&older, None);
        assert_eq!(older.step(&after, PAGE, near_top), Step::Nothing);
    }
    // The place left and joined again has its history to fetch.
    assert_eq!(older.wants().skip, []);
    let again = loaded(&older, Some("a"));
    assert_eq!(older.step(&again, PAGE, true), Step::Ask(place("a")));
}

#[test]
fn a_failure_is_not_asked_again_by_itself() {
    let mut older = Older::default();
    let asked = older.ask(place("a")).unwrap();
    assert_eq!(older.line(), Some(Line::Getting));
    older.answered(&asked, Answer::Failed { retry: true });
    assert_eq!(older.line(), Some(Line::Failed { retry: true }));
    let l = loaded(&older, Some("a"));
    assert_eq!(older.step(&l, PAGE, true), Step::Nothing);
    // Its floor stays: it is not skipped.
    assert!(older.wants().skip.is_empty());
    assert_eq!(older.retry(), Some(place("a")));
    older.ask(place("a")).unwrap();
    assert_eq!(older.line(), Some(Line::Getting));
}

#[test]
fn a_page_of_replies_then_a_failure_waits_for_the_person() {
    let mut older = Older::default();
    let asked = older.ask(place("a")).unwrap();
    older.answered(&asked, PAGE_OF_REPLIES);
    let asked = older.ask(place("a")).unwrap();
    older.answered(&asked, Answer::Failed { retry: true });
    let l = loaded(&older, Some("a"));
    assert_eq!(older.step(&l, PAGE, true), Step::Nothing);
}

#[test]
fn a_place_that_failed_for_good_is_left_until_a_view_opens() {
    let mut older = Older::default();
    let asked = older.ask(place("a")).unwrap();
    older.answered(&asked, Answer::Failed { retry: false });
    assert_eq!(older.line(), Some(Line::Failed { retry: false }));
    assert_eq!(older.retry(), None);
    assert_eq!(older.wants().skip, [place("a")]);
    // The others are asked, and the line comes back after.
    let l = loaded(&older, Some("b"));
    assert_eq!(older.step(&l, PAGE, true), Step::Ask(place("b")));
    let asked = older.ask(place("b")).unwrap();
    assert_eq!(older.line(), Some(Line::Getting));
    older.answered(&asked, PAGE_OF_REPLIES);
    assert_eq!(older.line(), Some(Line::Failed { retry: false }));
    older.reset();
    assert_eq!((older.line(), older.wants().skip), (None, vec![]));
}

#[test]
fn an_answer_for_what_was_shown_before_changes_nothing() {
    let mut older = Older::default();
    let asked = older.ask(place("a")).unwrap();
    older.reset();
    assert_eq!(older.line(), None);
    let mine = older.ask(place("b")).unwrap();
    let before = older.clone();
    assert!(!older.answered(&asked, Answer::Failed { retry: true }));
    assert_eq!(older, before);
    assert!(!older.answered(
        &asked,
        Answer::Page {
            shown: 2,
            more: false
        }
    ));
    assert_eq!(older, before, "its own is still on its way");
    assert!(older.answered(&mine, PAGE_OF_REPLIES));
}

#[test]
fn a_stream_loaded_before_another_was_opened_asks_for_nothing() {
    let mut older = Older::default();
    let l = loaded(&older, Some("a"));
    older.reset();
    assert_eq!(older.step(&l, PAGE, true), Step::Nothing);
}

#[test]
fn a_page_shows_whole() {
    assert_eq!(with_page(PAGE, 50, 80), 130);
    // What other places' floor hid shows with it, a page of it.
    assert_eq!(with_page(PAGE, 50, 3), 100);
    assert_eq!(with_page(500, 50, 3), 500, "never less");
}

#[test]
fn what_the_line_says() {
    assert_eq!(Line::Getting.text(), "Getting older messages…");
    assert_eq!(
        Line::Failed { retry: true }.text(),
        "Couldn't get older messages."
    );
}

#[test]
fn places_are_told_by_account_whatever_its_case() {
    let other = PlaceRef {
        account: "ada@groups.example".into(),
        id: "a".into(),
    };
    assert!(holds(&[place("a")], &other));
    assert!(!holds(&[place("b")], &other));
}

#[test]
fn a_filtered_view_asks_only_when_the_person_says_to() {
    let mut older = Older::default();
    let mut l = loaded(&older, Some("a"));
    l.whole = false;
    // Scrolled to the top, or a page that showed nothing: no ask by itself.
    assert_eq!(older.step(&l, PAGE, true), Step::Nothing);
    assert_eq!(older.further(&l), Some(place("a")));
    // What the store holds shows first, as anywhere.
    l.older = true;
    assert_eq!(older.step(&l, PAGE, true), Step::ShowMore(2 * PAGE));
    assert_eq!(older.further(&l), None);
    l.older = false;

    let asked = older.ask(place("a")).unwrap();
    assert_eq!(older.further(&l), None, "one at a time");
    assert!(older.answered(&asked, PAGE_OF_REPLIES));
    assert_eq!(older.further(&l), None, "loaded before the answer");
    let after = loaded(&older, Some("a"));
    let after = Loaded {
        whole: false,
        ..after
    };
    assert_eq!(older.step(&after, PAGE, true), Step::Nothing);
    assert_eq!(older.further(&after), Some(place("a")));

    // Nothing more anywhere, or a failure to try again first.
    assert_eq!(
        older.further(&Loaded {
            ask: None,
            ..after.clone()
        }),
        None
    );
    let asked = older.ask(place("a")).unwrap();
    assert!(older.answered(&asked, Answer::Failed { retry: true }));
    let failed = Loaded {
        whole: false,
        ..loaded(&older, Some("a"))
    };
    assert_eq!(older.further(&failed), None);
    assert_eq!(older.retry(), Some(place("a")));
}

#[test]
fn a_view_shown_whole_is_never_offered_to_look_further() {
    let older = Older::default();
    assert_eq!(older.further(&loaded(&older, Some("a"))), None);
}
