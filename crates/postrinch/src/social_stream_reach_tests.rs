use postrinch_store::{Mark, NewestPage, Stamp};

use super::*;
use crate::social_stream_older::{Answer, Older as Asks};
use crate::social_test_world::{ADA, GENERAL, HELP, World, to, world};

fn reaches(w: &World) -> Reaches {
    Reaches::new(w.store.clone())
}

fn read(w: &World, r: &Reaches, skip: &[PlaceRef]) -> Vec<(String, i64)> {
    of(r, &w.commands.social_view_places(&w.view()).unwrap(), skip)
}

/// What `r` says of `places` as they were read.
fn of(r: &Reaches, places: &[SocialPlaceInfo], skip: &[PlaceRef]) -> Vec<(String, i64)> {
    let mut found: Vec<_> = r
        .of(&places.iter().collect::<Vec<_>>(), skip)
        .into_iter()
        .map(|r| (r.place.id, r.below))
        .collect();
    found.sort();
    found
}

fn mark(at: i64) -> Mark {
    Mark {
        at,
        id: format!("m{at}"),
    }
}

/// The place's newest page, with `older` below it, was read down to
/// `bottom`; or none was.
fn set_cursors(w: &World, id: &str, older: Option<&str>, bottom: Option<i64>) {
    let mut place = w.store.social_place(ADA, id).unwrap().unwrap();
    let side = place.cursors.side_mut(false);
    side.forgotten(Stamp::fresh());
    if let Some(bottom) = bottom {
        let asked = side.clone();
        let page = NewestPage {
            marks: vec![mark(bottom)],
            resume: None,
            next: older.map(str::to_owned),
        };
        assert!(side.begin(&asked, page, Stamp::fresh()));
    }
    w.store.put_social_place(&place).unwrap();
}

#[test]
fn each_place_says_how_far_back_it_goes() {
    let w = world();
    let r = reaches(&w);
    set_cursors(&w, GENERAL, Some("c1"), Some(7));
    let all = [(GENERAL.to_owned(), 7), (HELP.to_owned(), i64::MAX)];
    assert_eq!(read(&w, &r, &[]), all);
    assert_eq!(read(&w, &r, &[to(HELP).place]), all[..1]);
    // At its beginning a place asks for nothing, and the cursors say so.
    set_cursors(&w, GENERAL, None, Some(7));
    assert_eq!(read(&w, &r, &[]), all[1..]);
}

#[test]
fn what_is_said_follows_the_cursors() {
    let w = world();
    let r = reaches(&w);
    let below = || read(&w, &r, &[])[0].1;
    // With no run, or one above a gap, nothing is known to be whole.
    assert_eq!(below(), i64::MAX);
    set_cursors(&w, GENERAL, Some("c1"), Some(7));
    assert_eq!(below(), 7);
    set_cursors(&w, GENERAL, Some("c0"), Some(3));
    assert_eq!(below(), 3);
    // A run begun again asks from a cursor it may have had before.
    set_cursors(&w, GENERAL, Some("c0"), Some(9));
    assert_eq!(below(), 9);
    set_cursors(&w, GENERAL, Some("c0"), None);
    assert_eq!(below(), i64::MAX);
}

#[test]
fn a_place_at_its_beginning_is_asked_again_once_its_history_is_gone() {
    let w = world();
    let r = reaches(&w);
    set_cursors(&w, GENERAL, None, Some(7));
    set_cursors(&w, HELP, None, Some(7));
    let mut older = Asks::default();
    let asked = older.ask(to(GENERAL).place).unwrap();
    let last = Answer::Page {
        shown: 2,
        more: false,
    };
    older.answered(&asked, last);
    assert_eq!(read(&w, &r, &older.wants().skip), []);
    // Left and joined again, or its account removed and added.
    set_cursors(&w, GENERAL, None, None);
    let found = read(&w, &r, &older.wants().skip);
    assert_eq!(found, [(GENERAL.to_owned(), i64::MAX)]);
}

/// A page kept between reading the places and asking of them: what is
/// said is of the cursors the places were read with, as their messages are,
/// and never what was said of other cursors before.
#[test]
fn what_is_said_is_of_the_cursors_the_places_were_read_with() {
    let w = world();
    let r = reaches(&w);
    set_cursors(&w, GENERAL, Some("c1"), Some(7));
    let first = w.commands.social_view_places(&w.view()).unwrap();
    set_cursors(&w, GENERAL, Some("c0"), Some(3));
    let then = w.commands.social_view_places(&w.view()).unwrap();
    let general = |found: Vec<(String, i64)>| found[0].clone();
    assert_eq!(general(of(&r, &first, &[])), (GENERAL.to_owned(), 7));
    assert_eq!(general(of(&r, &then, &[])), (GENERAL.to_owned(), 3));
    // The cursors back where they were, with no read between.
    assert_eq!(general(of(&r, &first, &[])), (GENERAL.to_owned(), 7));
}

#[test]
fn an_account_that_is_not_signed_in_is_not_asked() {
    let w = world();
    let mut account = w.store.social_accounts().unwrap().remove(0);
    account.state = SocialAccountState::NeedsSignIn;
    w.store.put_social_account(&account).unwrap();
    assert!(read(&w, &reaches(&w), &[]).is_empty());
}
