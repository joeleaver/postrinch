//! What each thing that happens to a side does to it.

use super::*;

fn mark(at: i64, id: &str) -> Mark {
    Mark { at, id: id.into() }
}

fn marks(of: &[(i64, &str)]) -> Vec<Mark> {
    of.iter().map(|(at, id)| mark(*at, id)).collect()
}

fn page(of: &[(i64, &str)], next: Option<&str>) -> NewestPage {
    NewestPage {
        marks: marks(of),
        resume: Some("resume".into()),
        next: next.map(str::to_owned),
    }
}

/// An event that follows on, if `follows` does, of `message`.
fn event(follows: Option<Stamp>, message: Option<(i64, &str, bool)>) -> SideEvent {
    SideEvent {
        follows,
        cursor: Some("event".into()),
        of: message.map_or(EventOf::Other, |(at, id, changed)| EventOf::Message {
            mark: mark(at, id),
            changed,
        }),
    }
}

/// `side`, as `does` leaves it.
fn but(side: &Side, does: impl FnOnce(&mut Side)) -> Side {
    let mut changed = side.clone();
    does(&mut changed);
    changed
}

/// Nothing known, as it was refused.
fn refused() -> Side {
    but(&Side::default(), |s| s.refused(Stamp::fresh()))
}

/// Begun from `newest`, asked for since it was refused.
fn begun_from(newest: NewestPage) -> Side {
    let asked = refused();
    but(&asked, |s| assert!(s.begin(&asked, newest, Stamp::fresh())))
}

/// Begun from a page of `b` and `a`, with more below.
fn begun() -> Side {
    begun_from(page(&[(20, "b"), (10, "a")], Some("next")))
}

/// The provider knew nothing of it, asked since it was refused.
fn not_there() -> Side {
    let asked = refused();
    but(&asked, |s| assert!(s.not_there(&asked, false)))
}

fn ends(side: &Side) -> (Mark, Mark) {
    let run = side.run().expect("it has a run");
    (run.bottom().clone(), run.top().clone())
}

#[test]
fn a_walk_meets_the_run_and_no_stray() {
    let side = begun();
    let run = side.run().unwrap();
    let kept = |id: &str| id != "gone";
    assert!(!run.meets(&marks(&[(30, "mine"), (20, "same second")]), kept));
    assert!(run.meets(&marks(&[(20, "x"), (20, "b")]), kept));
    // Its top is no longer there.
    assert!(!run.meets(&marks(&[(15, "gone")]), kept));
    assert!(run.meets(&marks(&[(10, "a")]), kept));
}

#[test]
fn a_newest_page_joins_the_run_or_changes_nothing() {
    let mut side = begun();
    side.lose_resume();
    let newest = |side: &mut Side, page: NewestPage, kept: fn(&str) -> bool| {
        let asked = side.clone();
        side.newest(&asked, page, Stamp::fresh(), kept)
    };
    let before = side.clone();
    let above = page(&[(40, "d"), (30, "c")], Some("n2"));
    assert!(!newest(&mut side, above, |id| id == "d"));
    assert_eq!(side, before, "above a gap");
    let joining = page(&[(40, "d"), (20, "b")], Some("n2"));
    assert!(newest(&mut side, joining, |_| true));
    assert_eq!(ends(&side), (mark(10, "a"), mark(40, "d")));
    assert_eq!(side.older(), Some("next"));
    assert_eq!(side.resume(), Some("resume"));
    // One read before that does not take the top down.
    let before = side.clone();
    let late = page(&[(30, "c"), (20, "b")], Some("n2"));
    assert!(newest(&mut side, late, |_| true));
    assert_eq!(side, before);
    // Read before the run began, below a gap.
    assert!(!newest(&mut side, page(&[(5, "y")], None), |_| true));
    assert!(!newest(&mut side, page(&[], None), |_| true));
    assert_eq!(side, before);
    // Its top is gone.
    let above = page(&[(50, "e"), (25, "c0")], Some("n2"));
    assert!(!newest(&mut side, above.clone(), |_| false));
    assert!(newest(&mut side, above, |id| id == "c0"));
    assert_eq!(ends(&side).1, mark(50, "e"));
    // The whole of it.
    let whole = page(&[(50, "e"), (5, "first")], None);
    assert!(newest(&mut side, whole, |_| false));
    assert!(side.is_complete() && side.older().is_none());
    assert_eq!(ends(&side).0, mark(5, "first"));
}

#[test]
fn a_newest_page_moves_where_events_resume_from_only_where_nothing_said() {
    let mut side = begun();
    let on = Some(side.stamp());
    side.event(event(on, Some((30, "c", false))), Stamp::fresh());
    let asked = side.clone();
    let joining = page(&[(30, "c")], Some("n2"));
    assert!(side.newest(&asked, joining, Stamp::fresh(), |_| true));
    assert_eq!(side.resume(), Some("event"));
}

#[test]
fn events_that_follow_on_raise_the_top() {
    let mut side = begun();
    let on = Some(side.stamp());
    let came = |side: &mut Side, at, id, changed| {
        side.event(event(on, Some((at, id, changed))), Stamp::fresh());
        ends(side).1
    };
    assert_eq!(came(&mut side, 20, "c", false), mark(20, "c"));
    assert_eq!(side.resume(), Some("event"));
    // Older ones, and one of the same second that may be.
    assert_eq!(came(&mut side, 20, "b", true), mark(20, "c"));
    assert_eq!(came(&mut side, 10, "a", false), mark(20, "c"));
    assert_eq!(came(&mut side, 30, "d", true), mark(30, "d"));
}

#[test]
fn within_a_second_a_run_goes_up_to_what_came_last() {
    // All in one second, and the page was kept before the events came.
    let mut side = begun_from(page(&[(20, "c")], Some("next")));
    let on = Some(side.stamp());
    for id in ["b", "c", "d"] {
        side.event(event(on, Some((20, id, false))), Stamp::fresh());
        assert_eq!(ends(&side), (mark(20, "c"), mark(20, id)));
        assert_eq!(side.resume(), Some("event"));
    }
}

#[test]
fn what_does_not_follow_on_is_a_stray() {
    let later = Some((30, "c", false));
    for before in [begun(), refused(), begun_from(page(&[], None))] {
        let stray = |e: SideEvent| but(&before, |s| s.event(e, Stamp::fresh()));
        assert_eq!(stray(event(None, later)), before);
        assert_eq!(stray(event(Some(Stamp::fresh()), later)), before);
        let uncounted = SideEvent {
            cursor: None,
            ..event(Some(before.stamp()), later)
        };
        assert_eq!(stray(uncounted), before);
    }
}

#[test]
fn an_empty_side_begins_with_what_comes_or_with_the_page_below_it() {
    let empty = begun_from(page(&[], None));
    assert!(empty.is_complete());
    let on = Some(empty.stamp());
    for changed in [false, true] {
        let side = but(&empty, |s| {
            s.event(event(on, Some((1, "a", changed))), Stamp::fresh());
        });
        assert_eq!(ends(&side), (mark(1, "a"), mark(1, "a")));
        assert!(side.is_complete());
        assert_eq!(side.resume(), Some("event"));
    }
    let empty = begun_from(page(&[], Some("c1")));
    assert!(!empty.is_complete());
    let further = but(&empty, |s| {
        assert!(s.paged(&empty, &[], Some("c2".into())));
    });
    assert_eq!(further.older(), Some("c2"));
    let on = Some(further.stamp());
    // An old one, edited: what is between is not here.
    let edited = but(&further, |s| {
        s.event(event(on, Some((1, "old", true))), Stamp::fresh());
    });
    assert_eq!(edited, further);
    let came = but(&further, |s| {
        s.event(event(on, Some((30, "c", false))), Stamp::fresh());
    });
    assert_eq!(ends(&came), (mark(30, "c"), mark(30, "c")));
    assert_eq!(came.older(), Some("c2"));
    let older = but(&further, |s| {
        let below = marks(&[(20, "b"), (10, "a")]);
        assert!(s.paged(&further, &below, Some("c3".into())));
    });
    assert_eq!(ends(&older), (mark(10, "a"), mark(20, "b")));
    assert_eq!(older.older(), Some("c3"));
    // It is no longer the empty one the page was below.
    let mut late = came.clone();
    assert!(!late.paged(&further, &marks(&[(20, "b")]), None));
    assert_eq!(late, came);
}

#[test]
fn an_older_page_takes_the_bottom_down_where_it_still_is() {
    let begun = begun();
    let below = marks(&[(9, "y"), (5, "z")]);
    let mut side = begun.clone();
    assert!(side.paged(&begun, &below, Some("more".into())));
    assert_eq!(ends(&side), (mark(5, "z"), mark(20, "b")));
    assert_eq!(side.older(), Some("more"));
    assert!(!side.is_complete());
    // The same page, asked for twice.
    let once = side.clone();
    assert!(!side.paged(&begun, &below, Some("more".into())));
    assert_eq!(side, once);
    assert!(side.paged(&once, &[], None));
    assert!(side.is_complete());
    assert_eq!(ends(&side).0, mark(5, "z"));
    // Its messages are gone meanwhile.
    side.forgotten(Stamp::fresh());
    assert!(!side.paged(&begun, &below, None));
    assert!(!side.is_known());
}

#[test]
fn a_walk_to_the_first_message_leaves_nothing_below() {
    let mut side = begun();
    let asked = side.clone();
    let walk = page(&[(50, "x"), (40, "w"), (20, "b")], Some("n3"));
    assert!(side.walked(&asked, walk, Stamp::fresh(), |_| false));
    assert!(!side.is_complete());
    assert_eq!(side.older(), Some("next"));
    // Nor is any of the run there any more.
    let asked = side.clone();
    let walk = page(&[(60, "y"), (55, "first")], None);
    assert!(side.walked(&asked, walk, Stamp::fresh(), |_| false));
    assert!(side.is_complete() && side.older().is_none());
    assert_eq!(ends(&side), (mark(55, "first"), mark(60, "y")));
}

#[test]
fn a_walk_is_of_the_run_it_walked_to_or_of_one_it_joins() {
    let asked = begun();
    let walk = page(&[(50, "x"), (40, "w"), (20, "b")], None);
    let walked = |side: &mut Side, kept: fn(&str) -> bool| {
        side.walked(&asked, walk.clone(), Stamp::fresh(), kept)
    };
    // Joined again meanwhile, and read from another page.
    let mut side = begun_from(page(&[(90, "z"), (80, "y")], Some("again")));
    let before = side.clone();
    assert!(!walked(&mut side, |_| true));
    assert_eq!(side, before, "there is a gap between the two");
    let mut side = begun_from(page(&[(90, "z"), (40, "w")], Some("again")));
    assert!(walked(&mut side, |_| false));
    assert!(side.is_complete());
    assert_eq!(
        ends(&side),
        (mark(20, "b"), mark(90, "z")),
        "the top is not taken down"
    );
    // Joined again, and nothing read; or known to be empty, or not there.
    for before in [refused(), begun_from(page(&[], None)), not_there()] {
        let mut side = before.clone();
        assert!(!walked(&mut side, |_| true));
        assert_eq!(side, before);
    }
}

#[test]
fn only_a_page_asked_for_since_begins_a_run() {
    let asked = Side::default();
    let newest = || page(&[(20, "b")], None);
    let begin = |mut side: Side| side.begin(&asked, newest(), Stamp::fresh());
    assert!(begin(asked.clone()));
    assert!(!begin(refused()));
    assert!(!begin(but(&asked, |s| s.forgotten(Stamp::fresh()))));
    // With a run to tell a gap by, the asking does not matter.
    let run = begun();
    assert_eq!(but(&run, |s| s.refused(Stamp::fresh())), run);
    assert!(!begin(run));
}

#[test]
fn a_place_kept_again_is_not_taken_for_the_one_it_was() {
    // Both begin from what nothing happened to.
    let begin = |newest| {
        let asked = Side::default();
        but(&asked, |s| assert!(s.begin(&asked, newest, Stamp::fresh())))
    };
    let once = begin(page(&[(20, "b")], None));
    let again = begin(page(&[(90, "z")], None));
    let on = Some(once.stamp());
    let stray = but(&again, |s| {
        s.event(event(on, Some((95, "y", false))), Stamp::fresh());
    });
    assert_eq!(stray, again);
    let walk = page(&[(80, "x"), (20, "b")], None);
    let walked = but(&again, |s| {
        assert!(!s.walked(&once, walk, Stamp::fresh(), |_| true));
    });
    assert_eq!(walked, again);
}

#[test]
fn what_the_provider_knows_nothing_of_begins_with_what_comes() {
    let side = not_there();
    assert!(side.is_complete() && side.is_known() && side.resume().is_none());
    let on = Some(side.stamp());
    let came = but(&side, |s| {
        s.event(event(on, Some((1, "a", false))), Stamp::fresh());
    });
    assert_eq!(ends(&came), (mark(1, "a"), mark(1, "a")));
    assert!(!came.is_complete(), "it may have been out of reach");
    assert_eq!(came.older(), None);
    // An event of no message of its own says nothing of it.
    let other = but(&side, |s| s.event(event(on, None), Stamp::fresh()));
    assert_eq!(other, side);
}

#[test]
fn it_is_not_there_only_with_no_message_of_it_here() {
    let asked = refused();
    let mut side = asked.clone();
    assert!(!side.not_there(&asked, true));
    assert_eq!(side, asked);
    let mut run = begun();
    let asked = run.clone();
    assert!(!run.not_there(&asked, false));
    let empty = begun_from(page(&[], None));
    let mut read = empty.clone();
    assert!(!read.not_there(&empty, false), "it was there");
    assert_eq!(run, asked);
}

#[test]
fn what_was_not_there_is_unknown_once_a_message_of_it_is_missed() {
    let side = not_there();
    for (follows, changed) in [
        (Some(side.stamp()), true),
        (None, false),
        (Some(Stamp::fresh()), true),
    ] {
        let mut side = side.clone();
        side.event(event(follows, Some((1, "a", changed))), Stamp::fresh());
        assert!(!side.is_known() && !side.is_complete());
        assert!(!side.not_there(&not_there(), false), "asked before that");
    }
}

#[test]
fn a_page_of_all_there_is_does_not_turn_a_run_over() {
    // All in one second, and the provider no longer has the top.
    let mut side = begun_from(page(&[(20, "b"), (20, "a")], Some("next")));
    let asked = side.clone();
    let whole = page(&[(20, "c"), (20, "a")], None);
    assert!(side.newest(&asked, whole, Stamp::fresh(), |_| true));
    assert_eq!(ends(&side), (mark(20, "a"), mark(20, "b")));
    assert!(side.is_complete());
    let later = but(&asked, |s| {
        let whole = page(&[(30, "c"), (20, "a")], None);
        assert!(s.newest(&asked, whole, Stamp::fresh(), |_| true));
    });
    assert_eq!(ends(&later), (mark(20, "a"), mark(30, "c")));
}

#[test]
fn a_message_that_is_not_kept_is_part_of_no_run() {
    let missing = |side: &Side| SideEvent {
        of: EventOf::Missing,
        ..event(Some(side.stamp()), None)
    };
    let before = begun();
    let side = but(&before, |s| s.event(missing(&before), Stamp::fresh()));
    assert_eq!(ends(&side), ends(&before));
    assert_eq!(side.resume(), Some("event"));
    for before in [begun_from(page(&[], None)), refused()] {
        let side = but(&before, |s| s.event(missing(&before), Stamp::fresh()));
        assert_eq!(side, before);
    }
    let mut side = not_there();
    side.event(missing(&side), Stamp::fresh());
    assert!(!side.is_known());
}

#[test]
fn nothing_follows_on_from_its_not_being_there_once_a_page_has_some() {
    // The page was asked for, then one it lacks was posted; and that it is
    // out of reach was taken for its not being there.
    let asked = refused();
    let mut side = asked.clone();
    assert!(side.not_there(&asked, false));
    let on = Some(side.stamp());
    let held = page(&[(10, "a")], None);
    assert!(side.begin(&asked, held, Stamp::fresh()));
    let before = side.clone();
    side.event(event(on, Some((30, "c", false))), Stamp::fresh());
    assert_eq!(side, before);
    assert_eq!(side.resume(), Some("resume"));
}

#[test]
fn only_below_an_incomplete_run_is_scrolling_back_to_come() {
    let mut side = begun();
    assert!(side.is_below(9) && !side.is_below(10));
    assert!(!refused().is_below(9));
    let asked = side.clone();
    assert!(side.paged(&asked, &marks(&[(5, "z")]), None));
    assert!(!side.is_below(4));
    side.forgotten(Stamp::fresh());
    assert!(!side.is_known());
}

/// The first of the losses this is for: a side known empty is out of reach
/// when its session connects, and what was posted meanwhile is missed: the
/// read that was to close the gap says nothing. Then only an event that begins no run comes: an edit, or one of another side.
#[test]
fn nothing_resumes_past_what_was_missed_below_a_refused_read() {
    for known in [not_there(), begun_from(page(&[], None))] {
        for message in [Some((20, "missed", true)), None] {
            let mut side = known.clone();
            side.refused(Stamp::fresh());
            // Nothing follows on from before.
            let on = Some(known.stamp());
            side.event(event(on, message), Stamp::fresh());
            side.event(event(None, message), Stamp::fresh());
            assert_ne!(side.resume(), Some("event"));
            assert!(side.run().is_none());
            // What is read next begins at the newest page.
            let asked = side.clone();
            let newest = page(&[(30, "after"), (20, "missed")], None);
            assert!(side.walked(&asked, newest, Stamp::fresh(), |_| true));
            assert_eq!(ends(&side), (mark(20, "missed"), mark(30, "after")));
        }
    }
}

/// The second: a page a scroll or a sync asked for is held, a message is
/// posted, and the session that connects has its own read refused. The held
/// page is not what later events follow on from.
#[test]
fn a_page_from_before_a_refused_read_begins_no_run() {
    let asked = Side::default();
    let held = page(&[(10, "a")], None);
    let mut side = asked.clone();
    side.refused(Stamp::fresh());
    let before = side.clone();
    assert!(!side.begin(&asked, held.clone(), Stamp::fresh()));
    assert!(!side.newest(&asked, held, Stamp::fresh(), |_| true));
    assert_eq!(side, before);
    side.event(event(None, Some((30, "c", false))), Stamp::fresh());
    assert_eq!(side, before);
}

#[test]
fn it_is_kept_and_read_back_as_it_is() {
    let complete = begun_from(page(&[(1, "a")], None));
    let empty = begun_from(page(&[], Some("c")));
    let mut lost = begun();
    lost.set_older(None);
    for side in [Side::default(), not_there(), begun(), complete, empty, lost] {
        let kept = serde_json::to_value(&side).unwrap();
        assert_eq!(serde_json::from_value::<Side>(kept).unwrap(), side);
    }
}

#[test]
fn an_older_page_is_of_what_it_was_asked_below() {
    let below = marks(&[(5, "z")]);
    for asked in [
        begun_from(page(&[(10, "a")], Some("next"))),
        begun_from(page(&[], Some("next"))),
    ] {
        let mut side = asked.clone();
        assert!(side.paged(&asked, &below, Some("further".into())));
        // Or it was found elsewhere meanwhile.
        let mut moved = asked.clone();
        assert!(moved.paged(&asked, &[], Some("further".into())));
        let before = moved.clone();
        assert!(!moved.paged(&asked, &below, None));
        assert_eq!(moved, before);
        let mut again = begun_from(page(&[], Some("next")));
        assert!(!again.paged(&asked, &below, None), "another's");
    }
}
