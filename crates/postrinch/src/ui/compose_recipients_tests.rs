//! People offered under To, Cc and Bcc: what is offered, and picking and
//! closing with the keys and the mouse, in the compose dialog itself.

use postrinch_commands::Commands;
use postrinch_model::{Account, Draft, EmailAddress, Mailbox, Provider};
use postrinch_store::Store;
use rinch::testing::TestApp;

use super::*;
use crate::appearance::Settings;

fn person(name: Option<&str>, address: &str) -> PersonEntry {
    PersonEntry {
        address: address.into(),
        name: name.map(Into::into),
    }
}

fn mailbox(name: Option<&str>, address: &str) -> Mailbox {
    Mailbox::new(name.map(Into::into), EmailAddress::parse(address).unwrap())
}

/// Who the store found for "ma", best first.
fn found() -> Vec<PersonEntry> {
    vec![
        person(Some("Mary Okafor"), "mary@harbor.example"),
        person(Some("Marcus Lindqvist"), "marcus@north.example"),
        person(None, "mailroom@print.example"),
    ]
}

/// A window with a new message open in the compose dialog.
fn window() -> (tempfile::TempDir, State, TestApp) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let me = EmailAddress::parse("me@example.org").unwrap();
    store
        .put_account(&Account::new(me.clone(), Provider::Google))
        .unwrap();
    crate::actions::init(std::rc::Rc::new(Commands::new(store)), None);
    let state = State::with(Settings::default());
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div {
                style { {crate::ui::style::CSS} }
                style { {crate::ui::compose::CSS} {CSS} }
                {crate::ui::compose::compose_dialog(__scope, state)}
            }
        }
    })
    .theme(rinch::ThemeProviderProps::default())
    .size(1000, 700)
    .mount();
    state.compose(Draft::new(me), None, "New message".into());
    app.settle();
    (dir, state, app)
}

/// Type `text` into the To line, the store having found `people` for
/// what is being typed.
fn type_to(app: &mut TestApp, state: State, text: &str, people: Vec<PersonEntry>) {
    app.click_on(".rcpt input");
    app.type_text(text);
    state.people.set((typing(text).to_owned(), people));
    app.settle();
}

fn offered_rows(app: &TestApp) -> Vec<String> {
    app.query_all(".rcpt-opt")
        .iter()
        .map(|row| row.text_content().unwrap_or_default())
        .collect()
}

fn lit(app: &TestApp) -> Option<String> {
    app.query(".rcpt-opt.on").and_then(|row| row.text_content())
}

fn draft(state: State) -> Draft {
    state.composer.form.get().unwrap().current().unwrap()
}

#[test]
fn typing_offers_people_and_enter_picks_the_first() {
    let (_dir, state, mut app) = window();
    type_to(&mut app, state, "ma", found());
    assert_eq!(
        offered_rows(&app),
        [
            "Mary Okaformary@harbor.example",
            "Marcus Lindqvistmarcus@north.example",
            "mailroom@print.example",
        ]
    );
    let find = state.people_find.get();
    assert_eq!(find.part, "ma", "people are found for it");
    assert!(find.except.is_empty());
    assert_eq!(lit(&app).as_deref(), Some("Mary Okaformary@harbor.example"));
    app.press_key("Enter");
    app.settle();
    assert!(offered_rows(&app).is_empty(), "the list closes");
    assert_eq!(
        draft(state).to,
        [mailbox(Some("Mary Okafor"), "mary@harbor.example")]
    );
    assert!(state.composing.with(Option::is_some), "Enter sent nothing");
}

#[test]
fn the_arrows_move_and_tab_picks() {
    let (_dir, state, mut app) = window();
    type_to(&mut app, state, "ma", found());
    app.press_key("ArrowDown");
    app.press_key("ArrowDown");
    app.press_key("ArrowDown");
    app.settle();
    assert_eq!(
        lit(&app).as_deref(),
        Some("mailroom@print.example"),
        "it stops at the end"
    );
    app.press_key("ArrowUp");
    app.settle();
    assert_eq!(
        lit(&app).as_deref(),
        Some("Marcus Lindqvistmarcus@north.example")
    );
    app.press_key("Tab");
    app.settle();
    assert_eq!(
        draft(state).to,
        [mailbox(Some("Marcus Lindqvist"), "marcus@north.example")]
    );
}

#[test]
fn escape_closes_the_list_and_keeps_the_text_and_typing_opens_it() {
    let (_dir, state, mut app) = window();
    type_to(&mut app, state, "ma", found());
    app.press_key("Escape");
    app.settle();
    assert!(offered_rows(&app).is_empty());
    assert!(state.composing.with(Option::is_some), "the dialog stays");
    assert!(
        app.query(".compose-question .dialog-title").is_none(),
        "nor asks to close"
    );
    let to = state.composer.form.get().unwrap();
    assert!(to.current().is_err(), "\"ma\" is still there, as typed");

    app.type_text("r");
    state.people.set(("mar".into(), found()[..2].to_vec()));
    app.settle();
    assert_eq!(offered_rows(&app).len(), 2, "typing opens it again");
}

#[test]
fn a_click_picks() {
    let (_dir, state, mut app) = window();
    type_to(&mut app, state, "ma", found());
    let rows = app.query_all(".rcpt-opt");
    app.click_on(&rows[2]);
    app.settle();
    assert_eq!(draft(state).to, [mailbox(None, "mailroom@print.example")]);
    assert!(offered_rows(&app).is_empty());
    // The keyboard stays in the field, so typing goes on after the pick.
    let field = app.query(".rcpt input").unwrap();
    assert_eq!(app.focused().map(|n| n.node_id()), Some(field.node_id()));
    app.type_text("x");
    app.settle();
    let line = app.query(".rcpt input").unwrap().get_attribute("value");
    assert_eq!(line.as_deref(), Some("mailroom@print.example, x"));
}

#[test]
fn people_already_on_the_message_are_not_offered() {
    let (_dir, state, mut app) = window();
    type_to(&mut app, state, "Mary <mary@harbor.example>, ma", found());
    assert_eq!(
        offered_rows(&app),
        [
            "Marcus Lindqvistmarcus@north.example",
            "mailroom@print.example"
        ]
    );
    // The store is told, so they never fill what it finds.
    let except = state.people_find.get().except;
    assert_eq!(except, ["mary@harbor.example"]);

    // Nor someone on Cc, though no comma follows them there.
    app.press_key("Escape");
    app.click_on(".compose-more");
    app.settle();
    let lines = app.query_all(".rcpt input");
    assert_eq!(lines.len(), 2, "Cc is open");
    app.click_on(&lines[1]);
    app.ime_commit("marcus@north.example");
    app.click_on(&lines[0]);
    app.type_text("i");
    app.press_key("Backspace");
    state.people.set(("ma".into(), found()));
    app.settle();
    assert_eq!(offered_rows(&app), ["mailroom@print.example"]);
    let except = state.people_find.get().except;
    assert_eq!(except, ["mary@harbor.example", "marcus@north.example"]);
}

#[test]
fn a_paste_is_tidied_and_opens_nothing() {
    let (_dir, state, mut app) = window();
    app.click_on(".rcpt input");
    app.ime_commit("ana@ruiz.example; alex@harbor.example priya@north.example");
    state.people.set(("priya@north.example".into(), found()));
    app.settle();
    assert!(offered_rows(&app).is_empty());
    let to: Vec<String> = draft(state).to.iter().map(|m| m.address.key()).collect();
    assert_eq!(
        to,
        [
            "ana@ruiz.example",
            "alex@harbor.example",
            "priya@north.example"
        ]
    );
}

#[test]
fn while_people_are_found_those_found_by_the_start_still_matching_stay() {
    let people = found();
    let taken = vec!["marcus@north.example".to_owned()];
    let names = |v: Vec<PersonEntry>| v.into_iter().map(|p| p.address).collect::<Vec<_>>();
    assert_eq!(
        names(offered("mar", "ma", &people, &[])),
        ["mary@harbor.example", "marcus@north.example"]
    );
    assert_eq!(
        names(offered("ma", "ma", &people, &taken)),
        ["mary@harbor.example", "mailroom@print.example"]
    );
    // Found for something else: nothing, until found for this.
    assert!(offered("ma", "jo", &people, &[]).is_empty());
    assert!(offered("m", "ma", &people, &[]).is_empty());
    assert!(offered("", "", &people, &[]).is_empty());
    // Any case.
    assert_eq!(
        names(offered("OKA", "oka", &people, &[])),
        ["mary@harbor.example"]
    );
}

#[test]
fn what_was_typed_is_marked_where_it_matched() {
    let parts = |t: &str, p: &str| split_at_match(t, p);
    assert_eq!(
        parts("Mary Okafor", "oka"),
        ("Mary ".into(), "Oka".into(), "for".into())
    );
    assert_eq!(
        parts("Mary", "zz"),
        ("Mary".into(), String::new(), String::new())
    );
    // Lowercasing İ lengthens it and ẞ shortens it: found on the text's
    // own characters, never cut inside one.
    assert_eq!(parts("İzmir", "zm"), ("İ".into(), "zm".into(), "ir".into()));
    assert_eq!(
        parts("aİẞb", "b"),
        ("aİẞ".into(), "b".into(), String::new())
    );
    assert_eq!(
        parts("Straẞe", "ße"),
        ("Stra".into(), "ẞe".into(), String::new())
    );
}
