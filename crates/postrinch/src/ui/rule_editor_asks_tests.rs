//! Delete rule asks first, in the editor's place: Cancel brings the editor
//! back with the rule kept, and only Delete rule in the question deletes it.

use postrinch_commands::Commands;
use postrinch_model::{Account, EmailAddress, Provider};
use postrinch_store::Store;
use rinch::testing::TestApp;

use super::*;
use crate::appearance::Settings;

fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

/// A window over a store of its own holding one rule, open in the editor.
fn window() -> (tempfile::TempDir, Commands, State, TestApp) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store
        .put_account(&Account::new(me(), Provider::Google))
        .unwrap();
    let commands = Commands::new(store);
    crate::actions::init(std::rc::Rc::new(commands.clone()), None);
    let mut draft = Draft::new();
    draft.name = "Receipts".into();
    draft.looks[0].value = "shop@example.org".into();
    draft.does[0].what = "Star";
    let id = commands.save_rule(&me(), draft.rule()).unwrap();
    let state = State::with(Settings::default());
    let app = TestApp::builder(move |__scope| {
        rsx! {
            div {
                style { {crate::ui::style::CSS} }
                style { {crate::ui::rule_editor::CSS} }
                {crate::ui::rule_editor::rule_editor(__scope, state)}
            }
        }
    })
    .theme(rinch::ThemeProviderProps::default())
    .size(1200, 800)
    .mount();
    let saved = commands
        .rules_page(&me())
        .unwrap()
        .rules
        .into_iter()
        .find(|r| r.id == id)
        .unwrap();
    state.rules.edit(me(), Draft::of(&saved));
    (dir, commands, state, app)
}

fn rules(commands: &Commands) -> usize {
    commands.rules_page(&me()).unwrap().rules.len()
}

fn button(app: &TestApp, text: &str) -> NodeHandle {
    app.query_all("button")
        .into_iter()
        .find(|b| app.text(b) == text)
        .unwrap_or_else(|| panic!("no button {text}"))
}

#[test]
fn delete_rule_asks_and_cancel_keeps_it() {
    let (_dir, commands, state, mut app) = window();
    app.settle();
    let delete = button(&app, "Delete rule");
    app.click_on(&delete);
    app.settle();
    assert_eq!(
        app.text(".rule-question .dialog-title"),
        "Delete the rule \u{201c}Receipts\u{201d}?"
    );
    assert!(
        app.query(".rule-editor-modal.rinch-modal__root--hidden")
            .is_some(),
        "the editor steps aside"
    );
    let buttons = app.query_all(".rule-question .dialog-actions button");
    assert_eq!(buttons.len(), 2);
    assert!(
        app.bounds(&buttons[1]).x > app.bounds(&buttons[0]).x,
        "Delete rule is rightmost"
    );
    assert_eq!(rules(&commands), 1, "nothing deleted yet");

    app.click_on(&buttons[0]);
    app.settle();
    assert!(app.query(".rule-question .dialog").is_none());
    assert!(
        state.rules.draft.with(Option::is_some),
        "the editor is back"
    );
    assert!(
        app.query(".rule-editor-modal.rinch-modal__root--hidden")
            .is_none()
    );
    assert_eq!(rules(&commands), 1);

    let delete = button(&app, "Delete rule");
    app.click_on(&delete);
    app.settle();
    let buttons = app.query_all(".rule-question .dialog-actions button");
    app.click_on(&buttons[1]);
    app.settle();
    assert_eq!(rules(&commands), 0, "deleted once confirmed");
    assert!(
        state.rules.draft.with(Option::is_none),
        "and the editor closed"
    );
}

/// An agent's proposed rule: Discard asks, Cancel keeps it open, and the
/// question's Discard closes it.
#[test]
fn discarding_a_proposal_asks_first() {
    let (_dir, _commands, state, mut app) = window();
    let mut draft = Draft::new();
    draft.proposal = Some(crate::rule_draft::FromAgent {
        id: 7,
        agent: "An agent".into(),
        reason: None,
    });
    state.rules.edit(me(), draft);
    app.settle();
    let discard = button(&app, "Discard");
    app.click_on(&discard);
    app.settle();
    assert_eq!(
        app.text(".rule-question .dialog-title"),
        "Discard the agent\u{2019}s proposed rule?"
    );
    let buttons = app.query_all(".rule-question .dialog-actions button");
    app.click_on(&buttons[0]);
    app.settle();
    assert!(
        state
            .rules
            .draft
            .with(|d| d.as_ref().is_some_and(|d| d.proposal.is_some()))
    );

    let discard = button(&app, "Discard");
    app.click_on(&discard);
    app.settle();
    let buttons = app.query_all(".rule-question .dialog-actions button");
    app.click_on(&buttons[1]);
    app.settle();
    assert!(
        state.rules.draft.with(Option::is_none),
        "discarded once confirmed"
    );
}

#[test]
fn the_questions_name_what_goes() {
    let mut draft = Draft::new();
    assert_eq!(says(RuleAsk::Delete, &draft).0, "Delete this rule?");
    assert_eq!(
        says(RuleAsk::Discard, &draft).0,
        "Discard the agent\u{2019}s proposed rule?"
    );
    draft.id = 3;
    assert_eq!(
        says(RuleAsk::Discard, &draft).0,
        "Discard the agent\u{2019}s proposed change?"
    );
    assert_eq!(says(RuleAsk::Discard, &draft).2, "Discard");
}
