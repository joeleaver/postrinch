//! What a change to the rules leaves for sync to send, and the searches an
//! agent may leave open.

use std::ops::Range;

use postrinch_model::{Account, EmailAddress, Provider};
use postrinch_rules::visible::Ink;
use postrinch_rules::{Action, Condition, Rule, RuleEdit, Test};
use postrinch_store::Store;

use crate::{AgentEdit, Commands};

/// Faces that draw `blank`, and spaces, with no ink.
struct Faces {
    blank: &'static [char],
}

impl Ink for Faces {
    fn inkless(&self, text: &str) -> Vec<Range<usize>> {
        text.char_indices()
            .filter(|(_, c)| *c == ' ' || self.blank.contains(c))
            .map(|(at, c)| at..at + c.len_utf8())
            .collect()
    }
}

/// U+1D159 MUSICAL SYMBOL NULL NOTEHEAD, drawn blank by some faces.
const NULL_NOTEHEAD: char = '\u{1d159}';

struct Rules {
    _dir: tempfile::TempDir,
    store: Store,
    commands: Commands,
    me: EmailAddress,
}

fn star(id: u32) -> Rule {
    Rule {
        conditions: vec![Condition::is(Test::Unread)],
        actions: vec![Action::Star],
        ..Rule::new(id, "Star")
    }
}

impl Rules {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        let me = EmailAddress::parse("me@example.org").unwrap();
        store
            .put_account(&Account::new(me.clone(), Provider::Google))
            .unwrap();
        let rules = Self {
            _dir: dir,
            commands: Commands::new(store.clone()),
            store,
            me,
        };
        rules.put(vec![star(1), star(2)]);
        rules
    }

    /// These are the rules, and sync has nothing to send.
    fn put(&self, all: Vec<Rule>) {
        self.store
            .update_rules(&self.me, |settings, local| {
                for rule in all {
                    settings.rules.put(rule);
                }
                local.dirty = false;
            })
            .unwrap();
    }

    fn agent(&self, edit: RuleEdit) -> crate::CommandResult<AgentEdit> {
        self.commands.edit_rules_for_agent(
            &self.me,
            edit,
            &Faces {
                blank: &[NULL_NOTEHEAD],
            },
        )
    }

    fn dirty(&self) -> bool {
        self.store.rules(&self.me).unwrap().1.dirty
    }
}

#[test]
fn an_agents_change_is_left_for_sync_to_send() {
    for edit in [
        RuleEdit::Save(star(0)),
        RuleEdit::Save(star(1)),
        RuleEdit::SetOn(1, false),
        RuleEdit::Move(1, 1),
        RuleEdit::Delete(1),
    ] {
        let rules = Rules::new();
        assert!(!rules.dirty());
        let done = rules.agent(edit.clone()).unwrap();
        assert!(matches!(done, AgentEdit::Done(_)));
        assert!(rules.dirty(), "{edit:?}");
    }
    // What is not made leaves nothing.
    let rules = Rules::new();
    rules.put(vec![Rule {
        actions: vec![Action::Forward("books@example.org".into())],
        ..star(3)
    }]);
    assert_eq!(
        rules.agent(RuleEdit::Delete(1)).unwrap(),
        AgentEdit::Persons
    );
    assert!(!rules.dirty());
}

#[test]
fn the_persons_switch_of_a_rule_that_is_gone_leaves_nothing_to_send() {
    let rules = Rules::new();
    rules.commands.set_rule_on(&rules.me, 9, false).unwrap();
    assert!(!rules.dirty());
    rules.commands.set_rule_on(&rules.me, 1, false).unwrap();
    assert!(rules.dirty());
}

#[test]
fn an_agent_makes_no_stop_of_a_search_left_open() {
    let open = |stop| Rule {
        conditions: vec![Condition::is(Test::GmailSearch("10\" pipe".into()))],
        stop,
        ..star(1)
    };
    let save = |rule: Rule| {
        RuleEdit::Save(Rule {
            name: "Other".into(),
            ..rule
        })
    };
    for was in [false, true] {
        let rules = Rules::new();
        // The person's own, stop and all.
        rules.commands.save_rule(&rules.me, open(was)).unwrap();
        let before = rules.store.rules(&rules.me).unwrap();
        let refusal = rules.agent(save(open(true))).unwrap_err().to_string();
        assert!(refusal.contains("stop"), "{refusal}");
        assert_eq!(rules.store.rules(&rules.me).unwrap(), before);
        rules.agent(save(open(false))).unwrap();
        // Closed, it may stop.
        let closed = Rule {
            conditions: vec![Condition::is(Test::GmailSearch("pipe".into()))],
            ..open(true)
        };
        let done = rules.agent(save(closed)).unwrap();
        assert_eq!(done, AgentEdit::Done(1));
    }
    // Where the person sees it first, it is theirs to decide.
    let rules = Rules::new();
    let forwards = Rule {
        actions: vec![Action::Forward("books@example.org".into())],
        ..star(3)
    };
    rules.put(vec![open(false), forwards]);
    let proposed = rules.agent(save(open(true))).unwrap();
    assert!(matches!(proposed, AgentEdit::Proposable(_)));
    // Unless the editor would show it otherwise than it is: a gap the faces
    // draw blank may hide what follows.
    let hiding = Rule {
        conditions: vec![Condition::is(Test::GmailSearch(format!(
            "pipe{NULL_NOTEHEAD}OR in:anywhere"
        )))],
        ..open(true)
    };
    assert_eq!(rules.agent(save(hiding)).unwrap(), AgentEdit::Persons);
}

#[test]
fn an_agent_puts_no_rule_after_a_stop_left_open() {
    let open = |on| Rule {
        conditions: vec![Condition::is(Test::GmailSearch("10\" pipe".into()))],
        stop: true,
        enabled: on,
        ..star(1)
    };
    let with = |order: Vec<Rule>| {
        let rules = Rules::new();
        rules
            .store
            .update_rules(&rules.me, |settings, _| settings.rules.rules = order)
            .unwrap();
        rules
    };
    let refused = |rules: &Rules, edit: RuleEdit| {
        let before = rules.store.rules(&rules.me).unwrap();
        let refusal = rules.agent(edit.clone()).unwrap_err().to_string();
        assert!(refusal.contains("after such a stop"), "{edit:?}: {refusal}");
        assert_eq!(rules.store.rules(&rules.me).unwrap(), before, "{edit:?}");
    };
    // Switched on, before a rule.
    let rules = with(vec![open(false), star(2)]);
    refused(&rules, RuleEdit::SetOn(1, true));
    // Moved up, or a rule moved, switched on or saved after it.
    let off = Rule {
        enabled: false,
        ..star(3)
    };
    let rules = with(vec![star(2), off, open(true)]);
    refused(&rules, RuleEdit::Move(1, 0));
    refused(&rules, RuleEdit::Move(2, 2));
    refused(&rules, RuleEdit::Save(star(0)));
    rules.agent(RuleEdit::SetOn(3, true)).unwrap();
    refused(&rules, RuleEdit::Move(3, 2));
    // What leaves nothing new after it may be done; so may switching off the stop.
    rules.agent(RuleEdit::Save(star(2))).unwrap();
    rules.agent(RuleEdit::Move(3, 0)).unwrap();
    rules.agent(RuleEdit::SetOn(1, false)).unwrap();
    rules.agent(RuleEdit::Save(star(0))).unwrap();
}
