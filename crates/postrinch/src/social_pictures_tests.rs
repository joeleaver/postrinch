use std::collections::{BTreeSet, HashMap, HashSet};

use super::again::{came_back, said_after};
use super::*;

const KEY: &str = "acct|att_1|Single";

/// A loader following `connected`, with the picture `KEY` on its way.
fn on_its_way() -> (PicturesUi, Signal<HashMap<String, BTreeSet<String>>>, u64) {
    let pictures = PicturesUi::new();
    let connected = Signal::new(HashMap::new());
    pictures.follow(connected);
    let (id, _) = pictures.set_out(KEY);
    (pictures, connected, id)
}

fn connect(connected: Signal<HashMap<String, BTreeSet<String>>>, providers: &[&str]) {
    connected.set(HashMap::from([(
        "ada@home.example".to_owned(),
        providers.iter().map(|p| (*p).to_owned()).collect(),
    )]));
}

fn stands(pictures: PicturesUi) -> Option<Pic> {
    pictures.pics.with(|p| p.get(KEY).cloned())
}

#[test]
fn a_load_that_fails_after_its_provider_came_back_is_asked_for_again() {
    // Joe's report: the provider restarted while the picture was on its
    // way. The connection came back before the fetch gave up, so nothing
    // asked for it again and it said "Loads when you are online" for good.
    let (pictures, connected, id) = on_its_way();
    connect(connected, &["home.example"]);
    connect(connected, &[]);
    connect(connected, &["home.example"]);
    pictures.loaded(KEY.into(), id, Err(Trouble::Unreachable));
    assert_eq!(stands(pictures), None, "asked for again");
}

#[test]
fn unreachable_while_online_is_no_wait_for_being_online() {
    let pictures = PicturesUi::new();
    let connected = Signal::new(HashMap::new());
    pictures.follow(connected);
    connect(connected, &["home.example"]);
    let (id, _) = pictures.set_out(KEY);
    pictures.loaded(KEY.into(), id, Err(Trouble::Unreachable));
    assert_eq!(stands(pictures), Some(Pic::Not(Trouble::Failed)));
}

#[test]
fn unreachable_while_offline_loads_once_a_provider_answers() {
    let (pictures, connected, id) = on_its_way();
    pictures.loaded(KEY.into(), id, Err(Trouble::Unreachable));
    assert_eq!(stands(pictures), Some(Pic::Not(Trouble::Unreachable)));
    connect(connected, &["home.example"]);
    assert_eq!(stands(pictures), None, "asked for again");
}

#[test]
fn a_provider_in_place_of_another_is_one_come_back() {
    let pictures = PicturesUi::new();
    let connected = Signal::new(HashMap::new());
    pictures.follow(connected);
    connect(connected, &["a.example"]);
    let (id, _) = pictures.set_out(KEY);
    // As many connected as before, but not the same.
    connect(connected, &["b.example"]);
    pictures.loaded(KEY.into(), id, Err(Trouble::Unreachable));
    assert_eq!(stands(pictures), None, "asked for again");
}

#[test]
fn what_cannot_pass_is_kept_whatever_comes_back() {
    let (pictures, connected, id) = on_its_way();
    connect(connected, &["home.example"]);
    pictures.loaded(KEY.into(), id, Err(Trouble::Gone));
    assert_eq!(stands(pictures), Some(Pic::Not(Trouble::Gone)));
    connect(connected, &["home.example", "far.example"]);
    assert_eq!(stands(pictures), Some(Pic::Not(Trouble::Gone)));
}

#[test]
fn what_each_trouble_comes_to() {
    use Trouble::*;
    for (trouble, came, online, said) in [
        (Unreachable, true, true, None),
        (Unreachable, true, false, None),
        (Failed, true, true, None),
        (Unreachable, false, true, Some(Failed)),
        (Unreachable, false, false, Some(Unreachable)),
        (Failed, false, true, Some(Failed)),
        (Gone, true, true, Some(Gone)),
        (Bad, true, false, Some(Bad)),
        (TooLarge, false, true, Some(TooLarge)),
    ] {
        assert_eq!(
            said_after(trouble, came, online),
            said,
            "{trouble:?} came {came} online {online}"
        );
    }
}

#[test]
fn only_a_provider_not_there_before_has_come_back() {
    let set = |pairs: &[(&str, &str)]| -> HashSet<(String, String)> {
        pairs
            .iter()
            .map(|(a, p)| ((*a).to_owned(), (*p).to_owned()))
            .collect()
    };
    let one = set(&[("ada", "a")]);
    assert!(came_back(&set(&[]), &one));
    assert!(!came_back(&one, &one));
    assert!(!came_back(&one, &set(&[])));
    assert!(came_back(&one, &set(&[("ada", "b")])));
}
