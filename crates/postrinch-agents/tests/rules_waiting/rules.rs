//! The rules themselves: what an agent changes, proposes or leaves to the person.

use super::*;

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
