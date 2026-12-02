use super::*;
use crate::appearance::Settings;

fn state() -> State {
    State::with(Settings::default())
}

#[test]
fn closing_quits_unless_the_tray_was_chosen_and_is_here() {
    assert_eq!(close(OnClose::Quit, false, false), Close::Quit);
    assert_eq!(close(OnClose::Quit, true, false), Close::Quit);
    assert_eq!(close(OnClose::Tray, false, false), Close::Quit);
    assert_eq!(close(OnClose::Tray, true, false), Close::Hide);
}

#[test]
fn what_is_unfinished_is_asked_about_unless_the_window_hides() {
    assert_eq!(close(OnClose::Tray, false, true), Close::Ask);
    assert_eq!(close(OnClose::Tray, true, true), Close::Hide);
    assert_eq!(close(OnClose::Quit, false, true), Close::Ask);
    assert_eq!(close(OnClose::Quit, true, true), Close::Ask);
}

/// Quitting is the choice, and a message is being written: the window's
/// × and the desktop's request to close ask about it rather than lose it.
#[test]
fn closing_the_window_to_quit_asks_before_losing_a_message() {
    let s = state();
    s.composing.set(Some(crate::writing::Compose {
        draft: postrinch_model::Draft::new(
            postrinch_model::EmailAddress::parse("ada@example.org").unwrap(),
        ),
        proposal: None,
        title: String::new(),
        opening: 1,
    }));
    assert!(!s.close_requested(), "it asks instead");
    assert_eq!(s.closing.asking.get(), Some(Unfinished::Message));
    assert!(
        s.composing.with(Option::is_some),
        "the message is still open"
    );
}

#[test]
fn closing_while_the_tray_is_away_asks_before_losing_a_message() {
    let s = state();
    s.closing.choice.set(OnClose::Tray);
    s.social.stream.composer.text.set("half".into());
    assert!(!s.close_requested(), "it asks instead");
    assert_eq!(s.closing.asking.get(), Some(Unfinished::Social));
    s.closing.asking.set(Some(Unfinished::Event));
    assert!(!s.close_requested());
    s.close_window();
    assert_eq!(
        s.closing.asking.get(),
        Some(Unfinished::Event),
        "the question that is up stays"
    );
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
    s.come_back_if_stranded(0);
    assert!(s.closing.hidden.get(), "the icon is there: it stays hidden");
    s.closing.tray_here.set(false);
    s.come_back_if_stranded(0);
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
    s.come_back_if_stranded(0);
    assert!(s.closing.hidden.get());
    assert!(!s.closing.came_back.get());
}

#[test]
fn nothing_unfinished_is_asked_about_when_nothing_is_open() {
    assert_eq!(state().unfinished(None), None);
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

#[test]
fn an_earlier_wait_does_not_end_a_later_outage() {
    let s = state();
    s.closing.choice.set(OnClose::Tray);
    s.closing.hidden.set(true);
    s.closing.outage.set(2);
    s.come_back_if_stranded(1);
    assert!(s.closing.hidden.get());
    s.come_back_if_stranded(2);
    assert!(!s.closing.hidden.get());
}

#[test]
fn losing_the_tray_behind_a_hidden_window_waits_and_then_brings_it_back() {
    let s = state();
    // The wait itself, a thread's, would end in another test's loop.
    let waits = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let begun = waits.clone();
    s.closing.choice.set(OnClose::Tray);
    s.closing.tray_here.set(true);
    s.watch_tray_with(move |outage| begun.borrow_mut().push(outage));
    s.closing.tray_here.set(false);
    assert!(waits.borrow().is_empty(), "the window is open");
    s.closing.tray_here.set(true);
    s.closing.hidden.set(true);
    assert!(waits.borrow().is_empty(), "the icon is there");
    s.closing.tray_here.set(false);
    s.closing.tray_here.set(true);
    s.closing.tray_here.set(false);
    assert_eq!(*waits.borrow(), [1, 2]);
    s.come_back_if_stranded(1);
    assert!(s.closing.hidden.get(), "the later outage has its own wait");
    s.come_back_if_stranded(2);
    assert!(!s.closing.hidden.get() && s.closing.came_back.get());
    s.closing.tray_here.set(true);
    assert!(
        !s.closing.came_back.get(),
        "the tray is back: no more to say"
    );
}

#[test]
fn text_written_in_social_is_unfinished_wherever_it_waits() {
    let s = state();
    let c = s.social.stream.thread_composer;
    c.text.set("half".into());
    assert_eq!(s.unfinished(None), Some(Unfinished::Social));
    c.text.set(String::new());
    assert_eq!(s.unfinished(None), None);
    let held = crate::social_compose_held::Held {
        text: "half".into(),
        ..Default::default()
    };
    c.elsewhere.update(|e| {
        e.insert("general".into(), held);
    });
    assert_eq!(s.unfinished(None), Some(Unfinished::Social));
}

#[test]
fn each_unfinished_thing_is_asked_about_in_turn() {
    let s = state();
    let account = postrinch_model::EmailAddress::parse("ada@example.org").unwrap();
    s.social.stream.composer.text.set("half".into());
    s.calendar.editing.set(Some(crate::calendar_edit::Form::new(
        account,
        "c".into(),
        jiff::civil::date(2026, 12, 1),
    )));
    s.quit_from_tray();
    assert_eq!(s.closing.asking.get(), Some(Unfinished::Social));
    s.ask_then_quit(Some(Unfinished::Social));
    assert_eq!(s.closing.asking.get(), Some(Unfinished::Event));
    assert_eq!(s.unfinished(Some(Unfinished::Event)), None);
}
