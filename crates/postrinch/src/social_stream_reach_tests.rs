use postrinch_ofscp::{Options, Tls, Transport};
use postrinch_social::Keychain;

use super::*;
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

fn set_cursors(w: &World, id: &str, older: Option<&str>, complete: bool) {
    let mut place = w.store.social_place(ADA, id).unwrap().unwrap();
    place.cursors.older = older.map(str::to_owned);
    place.cursors.complete = complete;
    w.store.put_social_place(&place).unwrap();
}

#[test]
fn each_place_says_how_far_back_it_goes() {
    let (w, rt) = (world(), runtime());
    w.put("m1", "bob@far.example", 7);
    let r = reaches(&w, &rt);
    set_cursors(&w, GENERAL, Some("c1"), false);
    let all = [(GENERAL.to_owned(), 7), (HELP.to_owned(), i64::MAX)];
    assert_eq!(read(&w, &r, &[]), all);
    assert_eq!(read(&w, &r, &[to(HELP).place]), all[..1]);
    // At its beginning a place asks for nothing, and the cursors say so.
    set_cursors(&w, GENERAL, None, true);
    assert_eq!(read(&w, &r, &[]), all[1..]);
}

#[test]
fn what_is_known_holds_until_a_page_moves_the_cursor() {
    let (w, rt) = (world(), runtime());
    w.put("m2", "bob@far.example", 7);
    set_cursors(&w, GENERAL, Some("c1"), false);
    let r = reaches(&w, &rt);
    assert_eq!(read(&w, &r, &[])[0].1, 7);
    // Read again only with a cursor that moved; a page moves both.
    w.put("m1", "bob@far.example", 3);
    assert_eq!(read(&w, &r, &[])[0].1, 7);
    set_cursors(&w, GENERAL, Some("c0"), false);
    assert_eq!(read(&w, &r, &[])[0].1, 3);
}

#[test]
fn a_place_with_no_page_kept_is_read_each_time() {
    let (w, rt) = (world(), runtime());
    let r = reaches(&w, &rt);
    assert_eq!(read(&w, &r, &[])[0].1, i64::MAX);
    w.put("m2", "bob@far.example", 7);
    assert_eq!(read(&w, &r, &[])[0].1, 7);
    w.put("m1", "bob@far.example", 3);
    assert_eq!(read(&w, &r, &[])[0].1, 3);
}

#[test]
fn an_account_that_is_not_signed_in_is_not_asked() {
    let (w, rt) = (world(), runtime());
    let mut account = w.store.social_accounts().unwrap().remove(0);
    account.state = SocialAccountState::NeedsSignIn;
    w.store.put_social_account(&account).unwrap();
    assert!(read(&w, &reaches(&w, &rt), &[]).is_empty());
}
