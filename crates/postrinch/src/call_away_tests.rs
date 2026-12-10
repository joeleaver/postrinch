use super::*;
use crate::call_test_views::{Person, call};

fn seen(people: &[Person]) -> Seen {
    Seen::of(&call(people)).0
}

fn on(people: &[Person], last_spoke: Option<&str>) -> Option<String> {
    let seen = seen(people);
    on_card(&seen, last_spoke).map(|o| o.session.clone())
}

#[test]
fn the_card_shows_the_camera_of_who_speaks_else_who_spoke_last() {
    let (mira, tomas, ada) = (
        Person::new("mira@forumall.example"),
        Person::new("tomas@sonic.example"),
        Person::new("ada@ofscp.example"),
    );
    assert_eq!(
        on(&[mira.clone(), tomas.clone()], None),
        None,
        "no camera on"
    );
    let filming = [mira.clone().camera(), tomas.clone().camera(), ada.clone()];
    assert_eq!(on(&filming, None).as_deref(), Some("mira"), "the first");
    assert_eq!(
        on(&filming, Some("tomas")).as_deref(),
        Some("tomas"),
        "who spoke last"
    );
    let talking = [
        mira.clone().camera(),
        tomas.camera().speaking(),
        ada.clone(),
    ];
    assert_eq!(
        on(&talking, Some("mira")).as_deref(),
        Some("tomas"),
        "who speaks now"
    );
    // Speaking with no camera: the camera on shows.
    let dark = [mira.camera(), ada.speaking()];
    assert_eq!(on(&dark, None).as_deref(), Some("mira"));
}

#[test]
fn the_card_says_who_speaks() {
    let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(speaking(&[]), None);
    assert_eq!(
        speaking(&names(&["Mira"])).as_deref(),
        Some("Mira speaking")
    );
    assert_eq!(
        speaking(&names(&["Mira", "Tomás"])).as_deref(),
        Some("Mira and Tomás speaking")
    );
    assert_eq!(
        speaking(&names(&["Mira", "Tomás", "Ada"])).as_deref(),
        Some("Mira and 2 others speaking")
    );
}

#[test]
fn the_card_line_says_what_is_known() {
    assert_eq!(
        line(Some("Rust Audio"), Some("16:02"), Some("Mira speaking")),
        "Rust Audio \u{b7} 16:02 \u{b7} Mira speaking"
    );
    assert_eq!(line(None, Some("0:04"), None), "0:04");
    assert_eq!(
        line(Some("Rust Audio"), None, None),
        "Rust Audio \u{b7} Joining\u{2026}"
    );
}
