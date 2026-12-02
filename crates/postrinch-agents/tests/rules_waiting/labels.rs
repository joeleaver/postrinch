//! Labels the rules use, and the Gmail searches that name them.

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use super::*;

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

/// A provider whose label renames and deletes tell when they start, and
/// end when told.
struct Held {
    started: Mutex<Sender<()>>,
    finish: Mutex<Receiver<()>>,
}

impl Held {
    fn hold(&self) -> Result<(), String> {
        self.started.lock().unwrap().send(()).unwrap();
        self.finish.lock().unwrap().recv().unwrap();
        Ok(())
    }
}

impl Remote for Held {
    fn create_label(&self, _: &EmailAddress, _: &str) -> Result<String, String> {
        Err("not here".into())
    }

    fn rename_label(&self, _: &EmailAddress, _: &str, _: &str) -> Result<(), String> {
        self.hold()
    }

    fn delete_label(&self, _: &EmailAddress, _: &str) -> Result<(), String> {
        self.hold()
    }

    fn save_event(
        &self,
        _: &EmailAddress,
        _: Option<&str>,
        _: &postrinch_model::EventDraft,
    ) -> Result<String, String> {
        Err("not here".into())
    }

    fn delete_event(&self, _: &EmailAddress, _: &str, _: &str, _: bool) -> Result<(), String> {
        Err("not here".into())
    }

    fn calendar_shares(
        &self,
        _: &EmailAddress,
        _: &str,
    ) -> Result<Vec<postrinch_model::CalendarShare>, String> {
        Err("not here".into())
    }

    fn add_calendar(
        &self,
        _: &EmailAddress,
        _: &str,
    ) -> Result<postrinch_model::CalendarInfo, String> {
        Err("not here".into())
    }
}

/// A rule that files the bank's mail under the label.
fn files(id: u32) -> Rule {
    Rule {
        conditions: vec![from("bank@example.com")],
        actions: vec![Action::AddLabel("Label_1".into())],
        ..Rule::new(id, "Bank")
    }
}

/// The agent's `call` on Receipts, made while the person saves `rule`:
/// whether the save went in, and what the agent heard.
fn saved_during(call: Value, rule: Rule) -> (bool, Result<Value, String>, Arc<App>) {
    let (started, start) = mpsc::channel();
    let (finish, finished) = mpsc::channel();
    let remote = Held {
        started: Mutex::new(started),
        finish: Mutex::new(finished),
    };
    let app = Arc::new(App::with_remote(vec![], Some(Arc::new(remote))));
    let calling = {
        let app = app.clone();
        thread::spawn(move || app.call(call))
    };
    start.recv().unwrap();
    // The window's save is answered at once, while the call runs.
    let saved = match app.commands.save_rule(&app.me, rule.clone()) {
        Ok(_) => true,
        Err(e) => {
            assert!(e.to_string().contains("try again"), "{e}");
            false
        }
    };
    finish.send(()).unwrap();
    let answer = calling.join().unwrap();
    // Once the call is done, the save goes in.
    if !saved {
        app.commands.save_rule(&app.me, rule).unwrap();
    }
    (saved, answer, app)
}

#[test]
fn no_rule_comes_between_a_label_change_and_what_allowed_it() {
    let rename = json!({ "call": "rename_label", "label": "Receipts", "name": "Paid" });
    let delete = json!({ "call": "delete_label", "label": "Receipts" });
    // A rule that forwards the label's mail guards it from a rename.
    let books = Rule {
        conditions: vec![Condition::is(Test::HasLabel("Label_1".into()))],
        ..forward(1)
    };
    let (saved, answer, app) = saved_during(rename.clone(), books);
    assert!(!saved, "the rule came between the check and the rename");
    answer.unwrap();
    let refusal = app.call(rename.clone()).unwrap_err();
    assert!(refusal.contains("Only the person"), "{refusal}");
    // A rule filing mail under it keeps it from being deleted.
    let (saved, answer, app) = saved_during(delete.clone(), files(1));
    assert!(!saved, "the rule came between the check and the delete");
    answer.unwrap();
    let refusal = app.call(delete).unwrap_err();
    assert!(refusal.contains("uses the label"), "{refusal}");
    // A rule that breaks nothing goes in at once.
    let (saved, answer, _) = saved_during(rename, files(1));
    assert!(saved);
    answer.unwrap();
}
