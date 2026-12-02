//! Closing the compose dialog by its ×, Escape or its backdrop loses
//! nothing: only Discard throws a message, or an agent's proposal, away.

use postrinch_commands::Commands;
use postrinch_model::{Account, Draft, EmailAddress, Mailbox, Proposal, Provider};
use postrinch_store::{OutgoingKind, Store};
use rinch::testing::TestApp;

use super::*;
use crate::appearance::Settings;

fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

/// A window over a store of its own, with the compose dialog in it.
fn window() -> (tempfile::TempDir, Commands, State, TestApp) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store
        .put_account(&Account::new(me(), Provider::Google))
        .unwrap();
    let commands = Commands::new(store);
    crate::actions::init(std::rc::Rc::new(commands.clone()), None);
    let state = State::with(Settings::default());
    let app = TestApp::builder(move |__scope| {
        rsx! {
            div {
                style { {crate::ui::style::CSS} }
                style { {crate::ui::compose::CSS} }
                {crate::ui::compose::compose_dialog(__scope, state)}
            }
        }
    })
    .theme(rinch::ThemeProviderProps::default())
    .size(1000, 700)
    .mount();
    (dir, commands, state, app)
}

/// An agent's proposal, waiting in Outgoing, opened in the dialog.
fn open_proposal(commands: &Commands, state: State, app: &mut TestApp) {
    let mut draft = Draft::new(me());
    draft.to = vec![Mailbox::new(
        None,
        EmailAddress::parse("ada@example.org").unwrap(),
    )];
    draft.subject = "Thursday".into();
    draft.proposal = Some(Proposal {
        agent: "An agent".into(),
        reason: None,
    });
    commands.propose_draft(&draft).unwrap();
    let queued = commands.outgoing().unwrap().remove(0);
    state.open_proposal(&queued);
    app.settle();
}

fn open_new(state: State, app: &mut TestApp) {
    state.compose(Draft::new(me()), None, "New message".into());
    app.settle();
}

fn write_in_body(app: &mut TestApp, text: &str) {
    app.click_on(".compose textarea");
    app.type_text(text);
    app.settle();
}

fn kinds(commands: &Commands) -> Vec<OutgoingKind> {
    commands
        .outgoing()
        .unwrap()
        .iter()
        .map(|o| o.kind)
        .collect()
}

/// What the open form's text says, as written.
fn body(state: State) -> String {
    state
        .composer
        .form
        .get()
        .and_then(|f| f.current().ok())
        .map(|d| d.body)
        .unwrap_or_default()
}

fn asking(app: &TestApp) -> bool {
    app.query(".compose-question .dialog-title").is_some()
}

/// The question's buttons: Discard, Keep writing, Keep as draft.
fn answer(app: &mut TestApp, which: usize) {
    let buttons = app.query_all(".compose-question .dialog-actions button");
    assert_eq!(buttons.len(), 3);
    app.click_on(&buttons[which]);
    app.settle();
}

/// A click on the backdrop, outside the dialog: its top-left corner.
fn click_backdrop(app: &mut TestApp) {
    let all = app.query_all(".rinch-modal__overlay");
    let backdrop = app.bounds(&all[0]);
    app.click(backdrop.x + 4.0, backdrop.y + 4.0);
    app.settle();
}

#[test]
fn escape_with_something_written_asks_and_keep_writing_keeps_it() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    app.press_key("Escape");
    app.settle();
    assert!(state.composing.with(Option::is_some), "the message is open");
    assert!(asking(&app), "closing asks first");

    // Escape on the question answers it alone.
    app.press_key("Escape");
    app.settle();
    assert!(!asking(&app));
    assert!(state.composing.with(Option::is_some));

    click_backdrop(&mut app);
    assert!(asking(&app), "a click on the backdrop asks too");
    answer(&mut app, 1);
    assert!(!asking(&app));
    assert!(state.composing.with(Option::is_some));
    assert!(commands.outgoing().unwrap().is_empty(), "nothing kept yet");
}

#[test]
fn keep_as_draft_in_the_question_keeps_the_message() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    app.press_key("Escape");
    app.settle();
    answer(&mut app, 2);
    assert!(state.composing.with(Option::is_none));
    let kept = commands.outgoing().unwrap();
    assert_eq!(kinds(&commands), [OutgoingKind::Keep]);
    assert_eq!(kept[0].draft.body, "Half a thought");
}

#[test]
fn closing_with_nothing_written_closes_and_the_proposal_waits() {
    let (_dir, commands, state, mut app) = window();
    open_proposal(&commands, state, &mut app);
    click_backdrop(&mut app);
    assert!(!asking(&app), "nothing would be lost");
    assert!(state.composing.with(Option::is_none), "it closed");
    assert_eq!(
        kinds(&commands),
        [OutgoingKind::Proposed],
        "the proposal is still in Outgoing"
    );

    // Opened again, Escape closes it the same way.
    let queued = commands.outgoing().unwrap().remove(0);
    state.open_proposal(&queued);
    app.settle();
    app.press_key("Escape");
    app.settle();
    assert!(state.composing.with(Option::is_none));
    assert_eq!(kinds(&commands), [OutgoingKind::Proposed]);
}

#[test]
fn a_changed_proposal_asks_and_only_discard_removes_it() {
    let (_dir, commands, state, mut app) = window();
    open_proposal(&commands, state, &mut app);
    write_in_body(&mut app, "Thanks, Ada.");
    app.press_key("Escape");
    app.settle();
    assert!(asking(&app));
    assert!(app.text(".compose-question .dialog-hint").contains("agent"));
    assert_eq!(kinds(&commands), [OutgoingKind::Proposed]);
    answer(&mut app, 0);
    assert!(state.composing.with(Option::is_none));
    assert!(kinds(&commands).is_empty(), "discarded, as was asked");
}

#[test]
fn the_question_names_the_message() {
    assert!(hint(" Plans ", false, true, false).starts_with("\u{201c}Plans\u{201d} has not"));
    assert!(hint("", false, true, false).starts_with("The message"));
    assert!(hint("Plans", true, true, false).contains("agent\u{2019}s message"));
    assert!(hint("Plans", true, false, false).contains("waiting for you"));
    assert!(!hint("Plans", false, true, false).contains("other message"));
    assert!(
        hint("Plans", true, true, true)
            .ends_with("The other message opens once this one is discarded or kept.")
    );
}

/// The question is up when another message opens in the dialog, as an
/// agent's notice can open one: it waits, and the question stays.
#[test]
fn a_message_opened_while_asking_waits_for_the_answer() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    app.press_key("Escape");
    app.settle();
    assert!(asking(&app));
    open_proposal(&commands, state, &mut app);
    assert!(asking(&app), "the question stays");
    assert_eq!(body(state), "Half a thought");
    answer(&mut app, 1);
    assert!(!asking(&app));
    assert_eq!(body(state), "Half a thought", "kept writing");
    assert_eq!(kinds(&commands), [OutgoingKind::Proposed]);
}

/// Keep as draft in the question keeps a changed proposal as the person's
/// draft, and settles the proposal.
#[test]
fn keep_as_draft_keeps_a_changed_proposal_and_settles_it() {
    let (_dir, commands, state, mut app) = window();
    open_proposal(&commands, state, &mut app);
    write_in_body(&mut app, "Thanks, Ada.");
    app.press_key("Escape");
    app.settle();
    answer(&mut app, 2);
    assert!(state.composing.with(Option::is_none));
    assert_eq!(kinds(&commands), [OutgoingKind::Keep]);
}

/// Something written, then an agent's message opened, as its notice does:
/// what was written stays, and the dialog asks.
#[test]
fn opening_another_message_over_one_written_asks_and_keeps_it() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    open_proposal(&commands, state, &mut app);
    assert!(asking(&app), "opening another asks first");
    assert_eq!(
        body(state),
        "Half a thought",
        "what was written is still open"
    );
    assert!(
        app.text(".compose-question .dialog-hint")
            .contains("The other message opens once")
    );

    // Keep writing: the agent's message does not open, and waits in
    // Outgoing as before.
    answer(&mut app, 1);
    assert!(!asking(&app));
    assert_eq!(body(state), "Half a thought");
    assert!(
        state
            .composing
            .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_none()))
    );
    assert_eq!(kinds(&commands), [OutgoingKind::Proposed]);
}

#[test]
fn discard_drops_what_was_written_and_opens_the_other() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    open_proposal(&commands, state, &mut app);
    answer(&mut app, 0);
    assert!(!asking(&app));
    assert!(
        state
            .composing
            .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_some()))
    );
    assert_eq!(body(state), "", "the agent's message, afresh");
    assert_eq!(kinds(&commands), [OutgoingKind::Proposed]);

    // The new form is the one closing asks about: nothing written in it,
    // it closes without a word.
    app.press_key("Escape");
    app.settle();
    assert!(!asking(&app));
    assert!(state.composing.with(Option::is_none));
}

#[test]
fn keep_as_draft_keeps_what_was_written_and_opens_the_other() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    open_proposal(&commands, state, &mut app);
    answer(&mut app, 2);
    assert!(!asking(&app));
    let kept = commands.outgoing().unwrap();
    let draft = kept.iter().find(|q| q.kind == OutgoingKind::Keep).unwrap();
    assert_eq!(draft.draft.body, "Half a thought");
    assert!(
        state
            .composing
            .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_some()))
    );
}

/// A message left as it opened is simply replaced, as before.
#[test]
fn a_message_unchanged_is_replaced_without_asking() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    open_proposal(&commands, state, &mut app);
    assert!(!asking(&app));
    assert!(
        state
            .composing
            .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_some()))
    );

    // An agent's message, unchanged, gives way to the next as well.
    open_new(state, &mut app);
    assert!(!asking(&app));
    assert!(
        state
            .composing
            .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_none()))
    );
    assert_eq!(
        kinds(&commands),
        [OutgoingKind::Proposed],
        "and waits in Outgoing"
    );
}

/// The quit question's Keep as draft keeps the message while another
/// waits, and quitting stops for something else unfinished: the close
/// question does not come back over a message no longer open, and the
/// other message does not open on its own.
#[test]
fn a_message_kept_by_the_quit_question_drops_the_one_waiting() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    open_proposal(&commands, state, &mut app);
    assert!(asking(&app));

    // What the quit question's Keep as draft does.
    let written = state.composer.form.get().unwrap().current().unwrap();
    state.keep_composed(written);
    app.settle();
    assert!(state.composing.with(Option::is_none));
    assert!(!asking(&app), "nothing open to ask about");
    assert!(state.composer.waiting.with(Option::is_none));
    assert!(
        state.composer.form.with(Option::is_none),
        "its fields went with it"
    );
    assert_eq!(
        kinds(&commands),
        [OutgoingKind::Proposed, OutgoingKind::Keep],
        "kept, and the agent's message still waits in Outgoing"
    );
}

/// Escape on the question, with another message waiting, is Keep writing.
#[test]
fn escape_on_the_question_keeps_writing_and_drops_the_other() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    open_proposal(&commands, state, &mut app);
    app.press_key("Escape");
    app.settle();
    assert!(!asking(&app));
    assert_eq!(body(state), "Half a thought");
    assert!(state.composer.waiting.with(Option::is_none));
    assert_eq!(kinds(&commands), [OutgoingKind::Proposed]);
}

/// The footer's Discard, found by its words (the question has one too).
fn footer_discard(app: &mut TestApp) {
    let discard = app
        .query_all(".compose-footer button")
        .into_iter()
        .find(|b| app.text(b) == "Discard")
        .expect("the footer's Discard");
    app.click_on(&discard);
    app.settle();
}

#[test]
fn discard_with_something_written_asks_and_keep_writing_keeps_it() {
    let (_dir, commands, state, mut app) = window();
    open_new(state, &mut app);
    write_in_body(&mut app, "Half a thought");
    footer_discard(&mut app);
    assert!(asking(&app), "Discard asks before throwing it away");
    assert!(state.composing.with(Option::is_some));
    answer(&mut app, 1);
    assert!(!asking(&app));
    assert!(state.composing.with(Option::is_some), "still writing");
    assert!(commands.outgoing().unwrap().is_empty());

    footer_discard(&mut app);
    answer(&mut app, 0);
    assert!(
        state.composing.with(Option::is_none),
        "discarded once confirmed"
    );
    assert!(commands.outgoing().unwrap().is_empty());
}

#[test]
fn discard_with_nothing_written_closes_without_asking() {
    let (_dir, _commands, state, mut app) = window();
    open_new(state, &mut app);
    footer_discard(&mut app);
    assert!(!asking(&app), "nothing would be lost");
    assert!(state.composing.with(Option::is_none));
}

/// An unchanged proposal goes with Discard, so it asks even then.
#[test]
fn discard_of_an_unchanged_proposal_asks() {
    let (_dir, commands, state, mut app) = window();
    open_proposal(&commands, state, &mut app);
    footer_discard(&mut app);
    assert!(asking(&app));
    assert!(
        app.text(".compose-question .dialog-hint")
            .contains("waiting for you")
    );
    assert_eq!(kinds(&commands), [OutgoingKind::Proposed]);
    answer(&mut app, 0);
    assert!(kinds(&commands).is_empty(), "discarded, as was asked");
}
