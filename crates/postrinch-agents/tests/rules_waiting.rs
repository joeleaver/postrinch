//! No change an agent makes to rules starts or widens forwarding, or asking
//! an agent: over a real loopback connection, each call an agent has. What
//! widens is tested where it is decided, in `postrinch_rules::exposure`.

use std::net::TcpListener;
use std::sync::Arc;

use postrinch_agents::client::Client;
use postrinch_agents::{Agents, Call, Changed, Reach};
use postrinch_commands::{Commands, ThreadAction};
use postrinch_model::{
    Account, EmailAddress, Flags, Label, LabelKind, Mailbox, Message, MessageHeaders, Provider,
    ProviderMessageId, ProviderThreadId, SystemLabel, Timestamp,
};
use postrinch_rules::{Action, Condition, Rule, Test};
use postrinch_store::Store;
use serde_json::{Value, json};

struct App {
    _dir: tempfile::TempDir,
    store: Store,
    commands: Commands,
    client: Client,
    me: EmailAddress,
}

impl App {
    /// The app, with the rules the person made.
    fn with(rules: Vec<Rule>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        let me = EmailAddress::parse("work@example.org").unwrap();
        store
            .put_account(&Account::new(me.clone(), Provider::Google))
            .unwrap();
        for (id, name, kind) in [
            ("INBOX", "INBOX", LabelKind::System(SystemLabel::Inbox)),
            ("Label_1", "Receipts", LabelKind::User),
            ("Label_S", "[Postrinch]/Settings", LabelKind::User),
        ] {
            store.put_label(&me, &Label::new(id, name, kind)).unwrap();
        }
        store
            .update_rules(&me, |settings, local| {
                local.forwarding = vec!["books@example.org".into()];
                for rule in rules {
                    settings.rules.put(rule);
                }
            })
            .unwrap();
        let path = dir.path().join("agents.json");
        let mut agents = Agents::load(&path).unwrap();
        let (_, key) = agents.create("Test agent", Reach::Every).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let commands = Commands::new(store.clone());
        postrinch_agents::serve::start_on(
            listener,
            commands.clone(),
            path,
            postrinch_agents::serve::Hooks {
                on_change: Arc::new(|_: &Changed| {}),
                remote: None,
            },
        )
        .unwrap();
        Self {
            _dir: dir,
            store,
            commands,
            client: Client::new(addr, Some(key)),
            me,
        }
    }

    fn rules(&self) -> Vec<Rule> {
        self.commands.rules_page(&self.me).unwrap().rules
    }

    /// The call, as JSON names it, in this account.
    fn call(&self, mut call: Value) -> Result<Value, String> {
        call["account"] = json!(self.me);
        let call: Call = serde_json::from_value(call).unwrap();
        self.client.call(&call)
    }

    /// The call is refused, changes nothing, and says whose it is to make.
    fn persons(&self, call: Value) {
        let before = self.store.rules(&self.me).unwrap();
        let refusal = self.call(call.clone()).expect_err(&call.to_string());
        assert!(refusal.contains("Settings › Rules"), "{refusal}");
        assert!(refusal.contains("Nothing was changed"), "{refusal}");
        assert_eq!(self.store.rules(&self.me).unwrap(), before, "{call}");
    }

    /// The call waits for the person, changing no rule.
    fn proposed(&self, call: Value) {
        let before = self.rules();
        assert_eq!(self.call(call.clone()).unwrap()["proposed"], true, "{call}");
        assert_eq!(self.rules(), before);
    }
}

fn set_on(id: u32, on: bool) -> Value {
    json!({ "call": "set_rule_on", "rule_id": id, "on": on })
}

fn moved(id: u32, to: usize) -> Value {
    json!({ "call": "move_rule", "rule_id": id, "to": to })
}

fn delete(id: u32) -> Value {
    json!({ "call": "delete_rule", "rule_id": id })
}

fn save(id: Option<u32>, rule: Value) -> Value {
    json!({ "call": "save_rule", "rule_id": id, "rule": rule, "reason": null })
}

fn from(address: &str) -> Condition {
    Condition::is(Test::FromAddress(address.into()))
}

fn forward(id: u32) -> Rule {
    Rule {
        conditions: vec![from("bank@example.com")],
        actions: vec![Action::Forward("books@example.org".into())],
        ..Rule::new(id, "Books")
    }
}

/// A rule that keeps the bank's mail from the rules after it.
fn stop(id: u32) -> Rule {
    Rule {
        conditions: vec![from("bank@example.com")],
        actions: vec![Action::Star],
        stop: true,
        ..Rule::new(id, "Private")
    }
}

fn asks(id: u32) -> Rule {
    Rule {
        actions: vec![Action::AskAgent {
            agent: "x".into(),
            prompt: "p".into(),
        }],
        ..forward(id)
    }
}

/// [`stop`] as an agent writes it, with its stop and address given.
fn stop_shape(stop: bool, address: &str) -> Value {
    json!({
        "name": "Private", "stop": stop,
        "conditions": [{ "test": "from", "value": address }],
        "actions": [{ "action": "star" }],
    })
}

#[test]
fn switching_on_a_rule_that_forwards_or_asks_is_the_persons() {
    for rule in [forward(1), asks(1)] {
        let app = App::with(vec![rule]);
        app.call(set_on(1, false)).unwrap();
        assert!(!app.rules()[0].enabled, "switching off is immediate");
        app.persons(set_on(1, true));
        app.call(delete(1)).unwrap();
        assert!(app.rules().is_empty(), "so is deleting");
    }
}

#[test]
fn a_stop_before_one_is_the_persons_to_lift() {
    for rule in [forward(2), asks(2)] {
        let app = App::with(vec![stop(1), rule]);
        app.persons(set_on(1, false));
        app.persons(moved(1, 1));
        app.persons(moved(2, 0));
        app.persons(delete(1));
        app.persons(save(Some(1), stop_shape(false, "bank@example.com")));
        app.persons(save(Some(1), stop_shape(true, "other@example.com")));
        assert!(
            app.commands.rule_proposals().unwrap().is_empty(),
            "the editor would not show what it does"
        );
        let mut renamed = stop_shape(true, "bank@example.com");
        renamed["name"] = json!("Renamed");
        app.call(save(Some(1), renamed)).unwrap();
        assert_eq!(app.rules()[0].name, "Renamed");
    }
}

#[test]
fn a_rule_that_keeps_mail_from_spam_is_the_persons_beside_one_that_forwards() {
    let shape = json!({
        "name": "Not spam",
        "conditions": [{ "test": "from_words", "value": "a" }],
        "actions": [{ "action": "never_spam" }],
    });
    let app = App::with(vec![forward(1)]);
    app.persons(save(None, shape.clone()));
    let app = App::with(vec![]);
    app.call(save(None, shape)).unwrap();
}

#[test]
fn a_changed_forwarding_rule_is_proposed_and_may_be_narrowed() {
    let shape = |conditions: Value| {
        json!({
            "name": "Books", "conditions": conditions,
            "actions": [{ "action": "forward", "value": "books@example.org" }],
        })
    };
    let bank = json!({ "test": "from", "value": "bank@example.com" });
    let app = App::with(vec![forward(1)]);
    app.proposed(save(None, shape(json!([bank]))));
    app.proposed(save(
        Some(1),
        shape(json!([{ "test": "words", "value": "a" }])),
    ));
    app.call(save(
        Some(1),
        shape(json!([bank, { "test": "subject_words", "value": "receipt" }])),
    ))
    .unwrap();
    assert_eq!(app.rules()[0].conditions.len(), 2);
    // One Gmail stopped taking is not tried again by renaming it.
    app.store
        .update_rules(&app.me, |s, _| s.refused.insert(1, "Not verified.".into()))
        .unwrap();
    app.proposed(save(
        Some(1),
        shape(json!([bank, { "test": "subject_words", "value": "receipt" }])),
    ));
    // Nor does one that also lifts another's stop wait as if that were all.
    let stopping = Rule {
        stop: true,
        ..forward(1)
    };
    let app = App::with(vec![stopping, forward(2)]);
    app.persons(save(
        Some(1),
        shape(json!([{ "test": "words", "value": "a" }])),
    ));
    app.persons(set_on(1, false));
}

#[test]
fn run_over_old_mail_a_rule_forwards_nothing_and_asks_nobody() {
    let sensitive = Rule {
        actions: vec![
            Action::Star,
            forward(1).actions.remove(0),
            asks(1).actions.remove(0),
        ],
        ..forward(1)
    };
    let app = App::with(vec![sensitive]);
    let id = ProviderMessageId("m1".into());
    let message = Message {
        account: app.me.clone(),
        id: id.clone(),
        thread: ProviderThreadId("t1".into()),
        headers: MessageHeaders {
            from: vec![Mailbox::new(
                None,
                EmailAddress::parse("bank@example.com").unwrap(),
            )],
            ..Default::default()
        },
        received: Timestamp::from_millis(1_500_000_000_000),
        labels: vec!["INBOX".into()],
        flags: Flags::default(),
        snippet: String::new(),
        body_text: String::new(),
        downloaded: true,
        attachments: Vec::new(),
        size: 0,
    };
    app.store.put_message(&message, None).unwrap();
    // It arrived, and was asked about as the person's rule says.
    let pass = |millis| {
        let now = Timestamp::from_millis(millis);
        app.commands.run_rules(&app.me, now).unwrap()
    };
    pass(1_400_000_000_000);
    assert_eq!(pass(1_600_000_000_000).asks.len(), 1);
    let thread = [(app.me.clone(), message.thread.clone())];
    app.commands.act(&thread, &ThreadAction::Unstar).unwrap();
    let before = app.store.rules(&app.me).unwrap();
    let ran = app
        .call(json!({ "call": "run_rule", "rule_id": 1, "all": true }))
        .unwrap();
    assert_eq!(ran["changed"], 1);
    let after = app.store.message(&app.me, &id).unwrap().unwrap();
    assert!(after.flags.starred);
    assert_eq!(after.labels, message.labels, "not marked for the agent");
    assert_eq!(app.store.rules(&app.me).unwrap(), before);
    assert!(app.store.outgoing().unwrap().is_empty(), "nothing is sent");
    // Nor does the next pass of the rules ask about it again.
    assert!(pass(1_700_000_000_000).asks.is_empty());
}

#[test]
fn applied_to_existing_a_proposed_rule_does_nothing_yet() {
    let app = App::with(vec![]);
    let mut call = save(
        None,
        json!({
            "name": "Books",
            "conditions": [{ "test": "from", "value": "bank@example.com" }],
            "actions": [{ "action": "forward", "value": "books@example.org" }],
        }),
    );
    call["apply_to_existing"] = json!(true);
    let answer = app.call(call).unwrap();
    assert_eq!(answer["proposed"], true);
    assert!(answer.get("changed_now").is_none());
}

#[test]
fn postrinchs_own_labels_are_not_an_agents() {
    // Sync reads the account's rules from mail under one of them, and asks
    // agents about mail under others.
    let app = App::with(vec![]);
    let refused = |call: Value, why: &str| {
        let refusal = app.call(call.clone()).expect_err(&call.to_string());
        assert!(refusal.contains(why), "{refusal}");
    };
    for name in ["[Postrinch]/Settings", "[postrinch]/r5", "[Postrinch]"] {
        refused(
            json!({ "call": "create_label", "name": name }),
            "another name",
        );
        refused(
            json!({ "call": "rename_label", "label": "Receipts", "name": name }),
            "another name",
        );
    }
    for label in ["Label_S", "[Postrinch]/Settings"] {
        refused(
            json!({ "call": "rename_label", "label": label, "name": "Mine" }),
            "no label",
        );
        refused(
            json!({ "call": "delete_label", "label": label }),
            "no label",
        );
        let mark = json!({
            "call": "act",
            "threads": [[app.me, "t1"]],
            "actions": [{ "action": "add_label", "label": label }],
        });
        let refusal = app.call(mark).unwrap_err();
        assert!(refusal.contains("no label"), "{refusal}");
    }
}

#[test]
fn a_label_a_forwarding_rule_searches_by_keeps_its_name() {
    let searching = Rule {
        conditions: vec![
            from("bank@example.com"),
            Condition::not(Test::GmailSearch("label:receipts".into())),
        ],
        ..forward(1)
    };
    let app = App::with(vec![searching]);
    for call in [
        json!({ "call": "rename_label", "label": "Receipts", "name": "Other" }),
        json!({ "call": "delete_label", "label": "Receipts" }),
    ] {
        let refusal = app.call(call).unwrap_err();
        assert!(refusal.contains("by its labels' names"), "{refusal}");
    }
}

#[test]
fn an_agents_searches_close_what_they_open() {
    let pipes = |q: &str| Rule {
        conditions: vec![Condition::is(Test::GmailSearch(q.into()))],
        actions: vec![Action::Star],
        ..Rule::new(0, "Pipes")
    };
    let app = App::with(vec![]);
    // The person searches as Gmail lets them.
    for q in ["10\" pipe", "„Rechnung“", "”faktura”"] {
        app.commands.save_rule(&app.me, pipes(q)).unwrap();
    }
    let shape = |name: &str, q: &str| {
        json!({
            "name": name,
            "conditions": [{ "test": "gmail_search", "value": q }],
            "actions": [{ "action": "star" }],
        })
    };
    for (q, stray) in [("10\" pipe", "\""), ("„Rechnung“", "“"), ("”a”", "”")] {
        let before = app.rules();
        let refusal = app.call(save(None, shape("New", q))).unwrap_err();
        assert!(
            refusal.contains(&format!("{stray} has no other half")),
            "{refusal}"
        );
        assert_eq!(app.rules(), before);
    }
    // What the person wrote may stay; what an agent writes may not join it.
    let id = app.rules()[0].id;
    app.call(save(Some(id), shape("Renamed", "10\" pipe")))
        .unwrap();
    assert_eq!(app.rules()[0].name, "Renamed");
    let changed = app.call(save(Some(id), shape("Renamed", "12\" pipe")));
    assert!(changed.unwrap_err().contains("no other half"));
    let mut renamed = app.rules()[0].clone();
    renamed.name = "Mine".into();
    app.commands.save_rule(&app.me, renamed).unwrap();
}
