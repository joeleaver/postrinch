use super::*;
use crate::appearance::Settings;

fn state() -> State {
    State::with(Settings::default())
}

#[test]
fn closing_quits_unless_the_tray_was_chosen_and_is_here() {
    assert_eq!(close(OnClose::Quit, false), Close::Quit);
    assert_eq!(close(OnClose::Quit, true), Close::Quit);
    assert_eq!(close(OnClose::Tray, false), Close::Quit);
    assert_eq!(close(OnClose::Tray, true), Close::Hide);
}

#[test]
fn settings_written_before_the_choice_quit() {
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.on_close, OnClose::Quit);
    let tray = serde_json::to_string(&Settings {
        on_close: OnClose::Tray,
        ..Settings::default()
    })
    .unwrap();
    let back: Settings = serde_json::from_str(&tray).unwrap();
    assert_eq!(back.on_close, OnClose::Tray);
}

#[test]
fn a_request_to_close_is_refused_only_when_the_window_hides() {
    let s = state();
    assert!(s.close_requested());
    assert!(!s.closing.hidden.get());
    s.closing.choice.set(OnClose::Tray);
    assert!(s.close_requested(), "no tray icon: it really closes");
    s.closing.tray_here.set(true);
    assert!(!s.close_requested());
    assert!(s.closing.hidden.get());
}

#[test]
fn a_window_hidden_behind_a_tray_that_went_comes_back_and_says_why() {
    let s = state();
    s.closing.choice.set(OnClose::Tray);
    s.closing.tray_here.set(true);
    s.close_window();
    s.come_back_if_stranded();
    assert!(s.closing.hidden.get(), "the icon is there: it stays hidden");
    s.closing.tray_here.set(false);
    s.come_back_if_stranded();
    assert!(!s.closing.hidden.get());
    assert!(s.closing.came_back.get());
    assert!(s.close_requested(), "closing it now quits");
}

#[test]
fn a_tray_that_came_back_in_time_leaves_the_window_hidden() {
    let s = state();
    s.closing.choice.set(OnClose::Tray);
    s.closing.tray_here.set(true);
    s.close_window();
    s.closing.tray_here.set(false);
    s.closing.tray_here.set(true);
    s.come_back_if_stranded();
    assert!(s.closing.hidden.get());
    assert!(!s.closing.came_back.get());
}

#[test]
fn nothing_unfinished_is_asked_about_when_nothing_is_open() {
    assert_eq!(state().unfinished(), None);
}

#[test]
fn the_trays_quit_asks_about_a_message_being_written() {
    let s = state();
    s.closing.hidden.set(true);
    s.composing.set(Some(crate::writing::Compose {
        draft: postrinch_model::Draft::new(
            postrinch_model::EmailAddress::parse("ada@example.org").unwrap(),
        ),
        proposal: None,
        title: String::new(),
        opening: 1,
    }));
    s.quit_from_tray();
    assert_eq!(s.closing.asking.get(), Some(Unfinished::Message));
    assert!(
        !s.closing.hidden.get(),
        "the window is back, to be asked in"
    );
}
