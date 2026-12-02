//! Where any rule forwards, asks an agent or keeps mail from spam, only the
//! person changes rules: over a real loopback connection, each call an agent
//! has. The decision itself is tested in `postrinch_rules::guard`.

use std::net::TcpListener;
use std::sync::Arc;

use postrinch_agents::client::Client;
use postrinch_agents::{Agents, Call, Changed, Reach, Remote};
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
        Self::with_remote(rules, None)
    }

    /// [`App::with`], reaching the provider through `remote`.
    fn with_remote(rules: Vec<Rule>, remote: Option<Arc<dyn Remote>>) -> Self {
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
                remote,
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

mod labels;
mod rules;
