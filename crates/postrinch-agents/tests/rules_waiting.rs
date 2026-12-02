//! Where any rule forwards, asks an agent or keeps mail from spam, only the
//! person changes rules: over a real loopback connection, each call an agent
//! has. The decision itself is tested in `postrinch_rules::guard`.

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

/// Every rule that guards its account, on and off.
fn guarding(id: u32) -> Vec<Rule> {
    let keeps = Rule {
        actions: vec![Action::NeverSpam],
        ..forward(id)
    };
    let mut all = vec![forward(id), asks(id), keeps];
    let off = all.clone().into_iter().map(|r| Rule {
        enabled: false,
        ..r
    });
    all.extend(off);
    all
}

#[test]
fn beside_a_rule_that_forwards_asks_or_keeps_from_spam_rules_are_the_persons() {
    let label = |id| Rule {
        stop: false,
        ..stop(id)
    };
    for rule in guarding(2) {
        let app = App::with(vec![stop(1), rule, label(3)]);
        for id in [1, 2, 3] {
            app.persons(set_on(id, true));
            app.persons(moved(id, 1));
        }
        for id in [1, 3] {
            app.persons(set_on(id, false));
            app.persons(delete(id));
        }
        for id in [None, Some(1), Some(2), Some(3)] {
            app.proposed(save(id, stop_shape(true, "bank@example.com")));
        }
        let waiting = app.commands.rule_proposals().unwrap();
        let ids: Vec<u32> = waiting.iter().map(|p| p.proposed.rule.id).collect();
        assert_eq!(ids, [0, 1, 2, 3]);
        assert_eq!(
            waiting[2].proposed.rule.enabled,
            app.rules()[1].enabled,
            "on or off as it is"
        );
    }
}

#[test]
fn a_filter_in_gmail_that_forwards_makes_rules_the_persons() {
    let app = App::with(vec![stop(1)]);
    app.store
        .update_rules(&app.me, |_, local| {
            local.elsewhere.push(postrinch_rules::Elsewhere {
                id: "f".into(),
                line: String::new(),
                rule: Some(forward(0)),
            });
        })
        .unwrap();
    app.persons(delete(1));
    app.proposed(save(Some(1), stop_shape(false, "a@example.com")));
}

#[test]
fn rules_that_forward_ask_or_keep_from_spam_are_the_persons_to_make() {
    let app = App::with(vec![stop(1)]);
    for action in [
        json!({ "action": "forward", "value": "books@example.org" }),
        json!({ "action": "never_spam" }),
    ] {
        let mut shape = stop_shape(false, "bank@example.com");
        shape["actions"] = json!([action]);
        app.proposed(save(None, shape.clone()));
        app.proposed(save(Some(1), shape));
    }
    // Elsewhere agents change rules as ever.
    app.call(save(Some(1), stop_shape(false, "bank@example.com")))
        .unwrap();
    app.call(save(None, stop_shape(true, "a@example.com")))
        .unwrap();
    app.call(moved(1, 1)).unwrap();
    app.call(set_on(1, false)).unwrap();
    app.call(set_on(1, true)).unwrap();
    app.call(delete(1)).unwrap();
}

#[test]
fn the_only_such_rule_may_be_switched_off_and_deleted() {
    for rule in guarding(2) {
        let app = App::with(vec![stop(1), rule.clone()]);
        app.call(set_on(2, false)).unwrap();
        assert!(!app.rules()[1].enabled);
        app.persons(set_on(2, true));
        app.persons(delete(1));
        app.call(delete(2)).unwrap();
        app.call(delete(1)).unwrap();
        for other in guarding(3) {
            let app = App::with(vec![rule.clone(), other]);
            app.persons(set_on(2, false));
            app.persons(delete(2));
        }
    }
}

#[test]
fn what_the_editor_cannot_show_is_not_proposed() {
    let app = App::with(vec![forward(1)]);
    let mut shape = stop_shape(false, "bank@example.com");
    for condition in [
        json!({ "test": "from_domain", "value": "example.com", "not": true }),
        json!({ "test": "gmail_search", "value": "x", "not": true }),
        json!({ "test": "larger_than_mb", "value": "0.001" }),
        json!({ "test": "gmail_search", "value": "invoice\n\nOR in:anywhere" }),
        json!({ "test": "subject_words", "value": "a\u{202e}b" }),
    ] {
        shape["conditions"] = json!([condition]);
        app.persons(save(None, shape.clone()));
        app.persons(save(Some(1), shape.clone()));
    }
    assert!(app.commands.rule_proposals().unwrap().is_empty());
}

#[test]
fn a_search_left_open_and_a_rule_readied_while_off_are_the_persons_to_change() {
    // Dropping the open search could let the rest of the query be read.
    let open = Rule {
        matching: postrinch_rules::Match::Any,
        conditions: vec![
            Condition::is(Test::GmailSearch("10\" pipe".into())),
            from("a@example.com"),
        ],
        ..forward(1)
    };
    let app = App::with(vec![open]);
    let mut shape = stop_shape(false, "a@example.com");
    shape["actions"] = json!([{ "action": "forward", "value": "books@example.org" }]);
    app.proposed(save(Some(1), shape));
    // Run here, switched off, then loosened for when it is on again.
    let keeps = Rule {
        conditions: vec![from("a@example.com"), Condition::is(Test::Unread)],
        actions: vec![Action::NeverSpam],
        ..Rule::new(2, "Keep")
    };
    let mut loose = stop_shape(false, "b@example.com");
    loose["actions"] = json!([{ "action": "never_spam" }]);
    let app = App::with(vec![forward(1), keeps.clone()]);
    app.persons(set_on(2, false));
    app.proposed(save(Some(2), loose.clone()));
    let app = App::with(vec![keeps]);
    app.call(set_on(2, false)).unwrap();
    app.proposed(save(Some(2), loose));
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
fn a_label_the_rules_use_keeps_its_name_beside_one_that_forwards() {
    let files = Rule {
        actions: vec![Action::AddLabel("Label_1".into())],
        ..stop(1)
    };
    let searches = Rule {
        conditions: vec![Condition::not(Test::GmailSearch("label:other".into()))],
        ..stop(1)
    };
    let call = |app: &App, call: &str| {
        // There is no server here: what is not refused gets as far as that.
        app.call(json!({ "call": call, "label": "Receipts", "name": "Other" }))
            .unwrap_err()
    };
    for rule in guarding(2) {
        for using in [files.clone(), searches.clone()] {
            let app = App::with(vec![using, rule.clone()]);
            for name in ["rename_label", "delete_label"] {
                assert!(call(&app, name).contains("Only the person"));
            }
            app.store
                .update_rules(&app.me, |s, _| s.rules.remove(2))
                .unwrap();
            assert!(call(&app, "rename_label").contains("sync is off"));
        }
        let app = App::with(vec![stop(1), rule]);
        for name in ["rename_label", "delete_label"] {
            assert!(call(&app, name).contains("sync is off"), "not used");
        }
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
    for (q, stray) in [
        ("10\" pipe", "\""),
        ("„Rechnung“", "„"),
        ("”a”", "”"),
        ("«facture»", "«"),
    ] {
        let before = app.rules();
        let refusal = app.call(save(None, shape("New", q))).unwrap_err();
        assert!(
            refusal.contains(&format!("{stray} is left open")),
            "{refusal}"
        );
        assert_eq!(app.rules(), before);
    }
    // What the person wrote may stay; what an agent writes may not join it.
    let id = app.rules()[0].id;
    app.call(save(Some(id), shape("Renamed", "10\" pipe")))
        .unwrap();
    assert_eq!(app.rules()[0].name, "Renamed");
    // Imported with spaces round it, it is the same search.
    let spaced = Rule {
        id,
        ..pipes(" 10\" pipe ")
    };
    app.commands.save_rule(&app.me, spaced).unwrap();
    app.call(save(Some(id), shape("Renamed", "10\" pipe")))
        .unwrap();
    let changed = app.call(save(Some(id), shape("Renamed", "12\" pipe")));
    assert!(changed.unwrap_err().contains("is left open"));
    let mut renamed = app.rules()[0].clone();
    renamed.name = "Mine".into();
    app.commands.save_rule(&app.me, renamed).unwrap();
}
