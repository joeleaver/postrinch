use postrinch_ofscp::{Options, Tls, Transport};
use postrinch_social::Keychain;
use postrinch_store::{NewestPage, Stamp};

use super::*;
use crate::social_stream_older::{Answer, Older as Asks};
use crate::social_test_world::{ADA, GENERAL, HELP, World, to, world};

fn reaches(w: &World, runtime: &tokio::runtime::Runtime) -> Reaches {
    let transport = Transport::new(Tls::platform().unwrap(), Options::default()).unwrap();
    let social = Social::new(w.store.clone(), transport, Arc::new(Keychain::OFSCP));
    Reaches::new(social, runtime.handle().clone(), Known::default())
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

fn read(w: &World, r: &Reaches, skip: &[PlaceRef]) -> Vec<(String, i64)> {
    let places = w.commands.social_view_places(&w.view()).unwrap();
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
    let (w, rt) = (world(), runtime());
    let r = reaches(&w, &rt);
    set_cursors(&w, GENERAL, Some("c1"), Some(7));
    let all = [(GENERAL.to_owned(), 7), (HELP.to_owned(), i64::MAX)];
    assert_eq!(read(&w, &r, &[]), all);
    assert_eq!(read(&w, &r, &[to(HELP).place]), all[..1]);
    // At its beginning a place asks for nothing, and the cursors say so.
    set_cursors(&w, GENERAL, None, Some(7));
    assert_eq!(read(&w, &r, &[]), all[1..]);
}

#[test]
fn what_is_known_holds_until_the_cursors_say_otherwise() {
    let (w, rt) = (world(), runtime());
    let r = reaches(&w, &rt);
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
    let (w, rt) = (world(), runtime());
    let r = reaches(&w, &rt);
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

#[test]
fn what_is_known_is_not_read_again_for_a_newer_message() {
    let (w, rt) = (world(), runtime());
    set_cursors(&w, GENERAL, Some("c1"), Some(7));
    let r = reaches(&w, &rt);
    read(&w, &r, &[]);
    // What no reading of the store gives, to tell what is kept from it.
    for (_, below) in r.known.lock().unwrap().values_mut() {
        *below = Some(5);
    }
    let mut place = w.store.social_place(ADA, GENERAL).unwrap().unwrap();
    let side = place.cursors.side_mut(false);
    let asked = side.clone();
    let newest = NewestPage {
        marks: vec![mark(12), mark(7)],
        resume: Some("l2".into()),
        next: Some("c2".into()),
    };
    assert!(side.newest(&asked, newest, Stamp::fresh(), |_| false));
    w.store.put_social_place(&place).unwrap();
    assert_eq!(read(&w, &r, &[])[0].1, 5);
}

#[test]
fn an_account_that_is_not_signed_in_is_not_asked() {
    let (w, rt) = (world(), runtime());
    let mut account = w.store.social_accounts().unwrap().remove(0);
    account.state = SocialAccountState::NeedsSignIn;
    w.store.put_social_account(&account).unwrap();
    assert!(read(&w, &reaches(&w, &rt), &[]).is_empty());
}
