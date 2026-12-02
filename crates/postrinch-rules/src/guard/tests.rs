use super::*;
use crate::{Action, Condition, Elsewhere, Made, RuleSet};

fn rule(id: u32, action: Action) -> Rule {
    Rule {
        conditions: vec![Condition::is(Test::FromAddress("a@example.com".into()))],
        actions: vec![action],
        ..Rule::new(id, "R")
    }
}

fn plain(id: u32) -> Rule {
    Rule {
        stop: true,
        ..rule(id, Action::AddLabel("L".into()))
    }
}

/// One of each rule that guards its account.
fn guarding(id: u32) -> [Rule; 3] {
    [
        rule(id, Action::Forward("books@example.org".into())),
        rule(
            id,
            Action::AskAgent {
                agent: "x".into(),
                prompt: "p".into(),
            },
        ),
        rule(id, Action::NeverSpam),
    ]
}

fn off(rule: Rule) -> Rule {
    Rule {
        enabled: false,
        ..rule
    }
}

fn with(rules: Vec<Rule>) -> Settings {
    Settings {
        rules: RuleSet { rules, next_id: 50 },
        ..Settings::default()
    }
}

/// A filter made in Gmail itself.
fn filter(rule: Option<Rule>) -> Local {
    Local {
        elsewhere: vec![Elsewhere {
            id: "f".into(),
            line: String::new(),
            rule,
        }],
        ..Local::default()
    }
}

fn may(before: &Settings, local: &Local, edit: RuleEdit) -> bool {
    let mut after = before.clone();
    edit.clone().apply(&mut after);
    agent_may(before, &after, &edit, local)
}

fn every_edit() -> [RuleEdit; 6] {
    [
        RuleEdit::Save(plain(0)),
        RuleEdit::Save(plain(1)),
        RuleEdit::SetOn(1, true),
        RuleEdit::SetOn(1, false),
        RuleEdit::Move(1, 0),
        RuleEdit::Delete(1),
    ]
}

#[test]
fn an_account_without_such_rules_is_an_agents_to_change() {
    let set = with(vec![plain(1), off(plain(2))]);
    let keeps = filter(Some(rule(0, Action::NeverSpam)));
    for local in [Local::default(), filter(Some(plain(0))), keeps] {
        for edit in every_edit() {
            assert!(may(&set, &local, edit.clone()), "{edit:?}");
        }
        // But not to make one.
        for new in guarding(0).into_iter().chain(guarding(1)) {
            for new in [off(new.clone()), new] {
                assert!(!may(&set, &local, RuleEdit::Save(new)));
            }
        }
    }
}

#[test]
fn with_one_no_rule_is_an_agents_to_change() {
    let local = Local::default();
    for guarding in guarding(2) {
        for guarding in [off(guarding.clone()), guarding] {
            let set = with(vec![plain(1), guarding.clone()]);
            let mut refused = set.clone();
            refused.refused.insert(2, "why".into());
            for set in [set, refused] {
                for edit in every_edit() {
                    assert!(!may(&set, &local, edit.clone()), "{edit:?}");
                }
                let plainer = Rule {
                    actions: plain(2).actions,
                    ..guarding.clone()
                };
                let mut narrower = guarding.clone();
                narrower.conditions.push(Condition::is(Test::Unread));
                for edit in [
                    RuleEdit::Save(guarding.clone()),
                    RuleEdit::Save(plainer),
                    RuleEdit::Save(narrower),
                    RuleEdit::Save(off(guarding.clone())),
                    RuleEdit::SetOn(2, true),
                    RuleEdit::Move(2, 0),
                ] {
                    assert!(!may(&set, &local, edit.clone()), "{edit:?}");
                }
            }
        }
    }
}

#[test]
fn gmails_filters_that_forward_count() {
    let set = with(vec![plain(1)]);
    let [forward, ask, spam] = guarding(0);
    for local in [filter(Some(forward)), filter(None)] {
        for edit in every_edit() {
            assert!(!may(&set, &local, edit.clone()), "{edit:?}");
        }
        let one = with(vec![plain(1), guarding(2)[0].clone()]);
        assert!(!may(&one, &local, RuleEdit::SetOn(2, false)));
        assert!(!may(&one, &local, RuleEdit::Delete(2)));
    }
    // Those made for rules too, until they are gone from Gmail.
    for gone in [guarding(2)[0].clone(), ask, spam] {
        let gone = Rule { id: 2, ..gone };
        let filters = with(vec![gone]).plan(true, 0).filters;
        let mut set = set.clone();
        set.made = filters
            .into_iter()
            .map(|filter| Made {
                id: "m".into(),
                filter,
                since: postrinch_model::Timestamp::from_millis(0),
            })
            .collect();
        assert_eq!(set.made.len(), 1);
        assert!(!may(&set, &Local::default(), RuleEdit::Save(plain(0))));
        // Its own do not keep it from being ended.
        for rule in guarding(2) {
            set.rules.put(rule);
            assert!(may(&set, &Local::default(), RuleEdit::Delete(2)));
        }
        assert!(!may(&set, &Local::default(), RuleEdit::Delete(1)));
    }
}

#[test]
fn the_only_one_may_be_switched_off_or_deleted() {
    let local = Local::default();
    for only in guarding(2) {
        for only in [off(only.clone()), only] {
            let mut set = with(vec![plain(1), only, plain(3)]);
            for edit in [RuleEdit::SetOn(2, false), RuleEdit::Delete(2)] {
                assert!(may(&set, &local, edit.clone()));
                for second in guarding(4) {
                    for second in [off(second.clone()), second] {
                        let mut two = set.clone();
                        two.rules.put(second);
                        assert!(!may(&two, &local, edit.clone()));
                    }
                }
            }
            // The filter it was imported from may do the same.
            set.retire.push((2, "f".into()));
            assert!(!may(&set, &local, RuleEdit::SetOn(2, false)));
            assert!(!may(&set, &local, RuleEdit::Delete(2)));
        }
    }
}

#[test]
fn labels_its_rules_use_are_guarded_with_them() {
    let local = Local::default();
    let looks = |test: Test| Rule {
        conditions: vec![Condition::not(test)],
        ..rule(1, Action::Star)
    };
    for guarding in guarding(2) {
        for guarding in [off(guarding.clone()), guarding] {
            let guards = |rule: Rule, label: &str| {
                guards_label(&with(vec![rule, guarding.clone()]), &local, label)
            };
            assert!(guards(plain(1), "L"));
            assert!(guards(off(plain(1)), "L"));
            assert!(guards(looks(Test::HasLabel("L".into())), "L"));
            assert!(!guards(plain(1), "M"));
            for search in ["label:x", "l:x", "-IN:x", "category:x", "has:userlabels"] {
                assert!(guards(looks(Test::GmailSearch(search.into())), "M"));
            }
            for search in ["has:attachment", "invoice"] {
                assert!(!guards(looks(Test::GmailSearch(search.into())), "M"));
            }
        }
    }
    // With no such rule, none is.
    assert!(!guards_label(&with(vec![plain(1)]), &local, "L"));
    // A filter made in Gmail guards what it names; one unread, all.
    let mut named = guarding(0)[0].clone();
    named.actions.push(Action::AddLabel("L".into()));
    assert!(guards_label(&with(vec![]), &filter(Some(named)), "L"));
    assert!(!guards_label(
        &with(vec![]),
        &filter(Some(guarding(0)[0].clone())),
        "L"
    ));
    assert!(guards_label(&with(vec![]), &filter(None), "L"));
}
