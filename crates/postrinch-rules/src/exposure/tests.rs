mod off;

use super::*;
use crate::{Condition, RuleEdit, RuleSet, When};

const FORWARD: u32 = 5;

fn from(address: &str) -> Condition {
    Condition::is(Test::FromAddress(format!("{address}@example.com")))
}

fn search(query: &str) -> Condition {
    Condition::is(Test::GmailSearch(query.into()))
}

fn rule(id: u32, conditions: Vec<Condition>, actions: Vec<Action>) -> Rule {
    Rule {
        conditions,
        actions,
        ..Rule::new(id, "R")
    }
}

fn forward() -> Rule {
    let to = Action::Forward("books@example.org".into());
    rule(FORWARD, vec![from("a")], vec![to])
}

fn ask(conditions: Vec<Condition>) -> Rule {
    let action = Action::AskAgent {
        agent: "x".into(),
        prompt: "p".into(),
    };
    rule(FORWARD, conditions, vec![action])
}

fn label(id: u32, name: &str) -> Rule {
    rule(id, vec![from("c")], vec![Action::AddLabel(name.into())])
}

/// A rule that keeps mail from the ones after it.
fn stop(id: u32, conditions: Vec<Condition>) -> Rule {
    Rule {
        stop: true,
        ..rule(id, conditions, vec![Action::Star])
    }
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

fn widens(before: &Settings, edit: RuleEdit) -> bool {
    let mut after = before.clone();
    edit.apply(&mut after);
    !widened(before, &after, 0).is_empty()
}

/// Whether saving the rule with `change` made to it widens anything.
fn saving(before: &Settings, id: u32, change: impl FnOnce(&mut Rule)) -> bool {
    let mut rule = before.rules.get(id).unwrap().clone();
    change(&mut rule);
    widens(before, RuleEdit::Save(rule))
}

#[test]
fn a_rule_that_forwards_or_asks_is_the_persons_to_make() {
    let none = with(vec![]);
    for sensitive in [forward(), ask(vec![from("a")])] {
        let new = Rule { id: 0, ..sensitive };
        assert!(widens(&none, RuleEdit::Save(off(new.clone()))));
        assert!(widens(&none, RuleEdit::Save(new)));
    }
    assert!(!widens(
        &none,
        RuleEdit::Save(rule(0, vec![from("a")], vec![Action::NeverSpam]))
    ));
}

#[test]
fn switching_one_on_widens_and_off_or_away_does_not() {
    for sensitive in [forward(), ask(vec![from("a")])] {
        let on = with(vec![sensitive.clone()]);
        assert!(!widens(&on, RuleEdit::SetOn(FORWARD, false)));
        assert!(!widens(&on, RuleEdit::SetOn(FORWARD, true)), "already on");
        assert!(!widens(&on, RuleEdit::Delete(FORWARD)));
        let was_off = with(vec![off(sensitive)]);
        assert!(widens(&was_off, RuleEdit::SetOn(FORWARD, true)));
    }
    // Run here, too, where Gmail has no filter for it.
    let here = off(ask(vec![Condition::is(Test::Unread)]));
    assert!(widens(&with(vec![here]), RuleEdit::SetOn(FORWARD, true)));
}

#[test]
fn a_changed_rule_widens_unless_it_surely_matches_no_more() {
    for sensitive in [forward(), ask(vec![from("a")])] {
        for set in [with(vec![sensitive.clone()]), with(vec![off(sensitive)])] {
            assert!(!saving(&set, FORWARD, |r| r.name = "Renamed".into()));
            assert!(!saving(&set, FORWARD, |r| r.actions.push(Action::Star)));
            assert!(!saving(&set, FORWARD, |r| r.actions = vec![Action::Star]));
            assert!(!saving(&set, FORWARD, |r| r.conditions.push(from("b"))));
            assert!(saving(&set, FORWARD, |r| {
                r.matching = Match::Any;
                r.conditions.push(from("b"));
            }));
            assert!(saving(&set, FORWARD, |r| r.conditions = vec![from("b")]));
            assert!(saving(&set, FORWARD, |r| r.when = When::Waited));
            assert!(saving(&set, FORWARD, |r| {
                r.actions = vec![Action::Forward("other@example.org".into())];
            }));
        }
    }
    let any = Rule {
        matching: Match::Any,
        conditions: vec![from("a"), from("b")],
        ..forward()
    };
    let any = with(vec![any]);
    assert!(!saving(&any, FORWARD, |r| r.conditions.truncate(1)));
    assert!(saving(&any, FORWARD, |r| r.conditions.push(from("c"))));
}

#[test]
fn a_stop_before_one_stays_at_least_as_wide() {
    let stop1 = || stop(1, vec![from("a"), from("b")]);
    for sensitive in [forward(), ask(vec![from("a")])] {
        for last in [sensitive.clone(), off(sensitive)] {
            let set = with(vec![stop1(), label(2, "L"), last]);
            assert!(widens(&set, RuleEdit::Delete(1)));
            assert!(widens(&set, RuleEdit::SetOn(1, false)));
            assert!(widens(&set, RuleEdit::Move(1, 2)));
            assert!(widens(&set, RuleEdit::Move(FORWARD, 0)));
            assert!(saving(&set, 1, |r| r.stop = false));
            assert!(saving(&set, 1, |r| r.conditions.push(from("c"))));
            assert!(saving(&set, 1, |r| r.conditions = vec![from("z")]));
            assert!(saving(&set, 1, |r| r.when = When::Waited));
            assert!(!saving(&set, 1, |r| r.conditions.truncate(1)), "stops more");
            assert!(!saving(&set, 1, |r| r.name = "Renamed".into()));
            // Nothing that matters moves.
            assert!(!widens(&set, RuleEdit::Move(1, 1)));
            assert!(!widens(&set, RuleEdit::Move(2, 0)));
            assert!(!widens(&set, RuleEdit::Delete(2)));
        }
    }
    // After the rule, a stop keeps nothing from it; put before it, it does.
    let set = with(vec![forward(), stop(1, vec![from("a")])]);
    assert!(!widens(&set, RuleEdit::Move(1, 0)));
    assert!(!widens(&set, RuleEdit::Delete(1)));
    let set = with(vec![off(stop(1, vec![from("a")])), forward()]);
    assert!(!widens(&set, RuleEdit::SetOn(1, true)));
}

#[test]
fn a_forwarding_rule_that_stops_shields_the_next() {
    let first = Rule {
        id: 1,
        stop: true,
        ..forward()
    };
    let mut set = with(vec![first, forward()]);
    let mut after = set.clone();
    RuleEdit::SetOn(1, false).apply(&mut after);
    assert_eq!(widened(&set, &after, 0), BTreeSet::from([FORWARD]));
    set.rules.remove(FORWARD);
    assert!(!widens(&set, RuleEdit::SetOn(1, false)));
}

#[test]
fn a_rule_gmail_starts_to_run_starts_to_forward() {
    // Gmail refused it; saved again, Gmail is asked again.
    let mut refused = with(vec![forward()]);
    refused.refused.insert(FORWARD, "why".into());
    assert!(saving(&refused, FORWARD, |r| r.name = "Renamed".into()));
    // A stop that can't run in Gmail keeps it from running there.
    let here = stop(1, vec![from("b"), Condition::is(Test::Unread)]);
    let set = with(vec![here, forward()]);
    assert!(saving(&set, 1, |r| r.conditions.truncate(1)));
    // Readied, for when the person switches the rule on.
    let set = with(vec![set.rules.rules[0].clone(), off(forward())]);
    assert!(saving(&set, 1, |r| r.conditions.truncate(1)));
    let mut off_refused = with(vec![off(forward())]);
    off_refused.refused.insert(FORWARD, "why".into());
    assert!(saving(&off_refused, FORWARD, |r| r.name = "Renamed".into()));
    // Nor past the most filters Gmail keeps, until others make room.
    let set = with(vec![label(1, "L"), forward()]);
    let mut after = set.clone();
    RuleEdit::Delete(1).apply(&mut after);
    let full = crate::gmail::FILTER_LIMIT - 1;
    let starts = !set
        .plan(true, full)
        .filters
        .iter()
        .any(|f| f.forward.is_some());
    assert!(starts, "the forwarding rule was the one left out");
    assert!(!widened(&set, &after, full).is_empty());
}

#[test]
fn keeping_mail_from_spam_hands_more_to_forwarding() {
    let keep = rule(1, vec![from("b")], vec![Action::NeverSpam]);
    for sensitive in [forward(), ask(vec![from("a")])] {
        let set = with(vec![sensitive.clone()]);
        assert!(widens(
            &set,
            RuleEdit::Save(Rule {
                id: 0,
                ..keep.clone()
            })
        ));
        let set = with(vec![off(keep.clone()), sensitive.clone()]);
        assert!(widens(&set, RuleEdit::SetOn(1, true)));
        let set = with(vec![keep.clone(), sensitive]);
        assert!(!widens(&set, RuleEdit::SetOn(1, false)));
        assert!(!widens(&set, RuleEdit::Delete(1)));
        assert!(saving(&set, 1, |r| r.conditions = vec![from("z")]));
        assert!(!saving(&set, 1, |r| r.name = "Renamed".into()));
    }
}

#[test]
fn what_a_rule_looks_at_is_not_changed_under_it() {
    let has = |l: &str| vec![Condition::is(Test::HasLabel(l.into()))];
    let set = with(vec![label(1, "L"), label(2, "M"), ask(has("L"))]);
    assert!(widens(&set, RuleEdit::Save(label(0, "L"))));
    assert!(widens(&set, RuleEdit::Delete(1)));
    assert!(widens(&set, RuleEdit::SetOn(1, false)));
    assert!(saving(&set, 1, |r| r.conditions = vec![from("z")]));
    assert!(!widens(&set, RuleEdit::Move(2, 0)));
    assert!(!widens(&set, RuleEdit::Save(label(0, "M"))));
    assert!(!widens(&set, RuleEdit::Delete(2)));
    // Nor under a rule that stops before it.
    let set = with(vec![label(1, "L"), stop(2, has("L")), ask(vec![from("a")])]);
    assert!(widens(&set, RuleEdit::Delete(1)));
    // Nor while it is off; switching it off is what reduces.
    let set = with(vec![label(1, "L"), off(ask(has("L")))]);
    assert!(widens(&set, RuleEdit::Delete(1)));
    // A Gmail search may look at labels.
    let searching = Rule {
        conditions: vec![search("-label:private")],
        ..forward()
    };
    let set = with(vec![label(1, "L"), searching]);
    assert!(widens(&set, RuleEdit::Delete(1)));
    assert!(searches_by_label(&set));
    let set = with(vec![label(1, "L"), forward()]);
    assert!(!widens(&set, RuleEdit::Delete(1)));
    assert!(!searches_by_label(&set));
    for query in ["-in:work", "l:work", "LABEL:work", "has:userlabels"] {
        let other = rule(1, vec![search(query)], vec![Action::NeverSpam]);
        assert!(searches_by_label(&with(vec![other.clone(), forward()])));
        assert!(!searches_by_label(&with(vec![other])), "nothing forwards");
    }
    let files = rule(1, vec![search("has:attachment")], vec![Action::NeverSpam]);
    assert!(!searches_by_label(&with(vec![files, forward()])));
}

#[test]
fn mail_taken_out_of_an_agents_sight_stays_so() {
    for away in [Action::Trash, Action::SkipInbox] {
        let hides = rule(1, vec![from("b")], vec![away.clone()]);
        let set = with(vec![hides.clone(), ask(vec![from("a")])]);
        assert!(widens(&set, RuleEdit::Delete(1)));
        assert!(widens(&set, RuleEdit::SetOn(1, false)));
        assert!(saving(&set, 1, |r| r.actions = vec![Action::Star]));
        assert!(saving(&set, 1, |r| r.conditions = vec![from("z")]));
        assert!(saving(&set, 1, |r| {
            r.conditions
                .push(Condition::is(Test::FromDomain("b.com".into())));
        }));
        // Matching more, but after Gmail has let the mail in.
        assert!(saving(&set, 1, |r| {
            r.matching = Match::Any;
            r.conditions.push(Condition::is(Test::Unread));
        }));
        // Made anew in Gmail, its filter is away for a while.
        assert!(saving(&set, 1, |r| r.actions.push(Action::Star)));
        assert!(!saving(&set, 1, |r| r.name = "Renamed".into()));
        // More of it is fine.
        let more = Rule {
            id: 0,
            ..hides.clone()
        };
        assert!(!widens(&set, RuleEdit::Save(more)));
        assert!(!widens(&set, RuleEdit::SetOn(FORWARD, false)));
        // Forwarding happens as mail arrives, wherever it goes.
        let set = with(vec![hides.clone(), forward()]);
        assert!(!widens(&set, RuleEdit::Delete(1)));
        // A new stop before it.
        let first = stop(2, vec![from("q")]);
        let set = with(vec![off(first), hides, ask(vec![from("a")])]);
        assert!(widens(&set, RuleEdit::SetOn(2, true)));
        // A rule's own hiding keeps it from asking again.
        let own = Rule {
            when: When::Waited,
            actions: [ask(vec![]).actions, vec![away]].concat(),
            ..ask(vec![Condition::is(Test::OlderThanDays(2))])
        };
        let set = with(vec![own]);
        assert!(saving(&set, FORWARD, |r| r.actions.truncate(1)));
        assert!(!widens(&set, RuleEdit::SetOn(FORWARD, false)));
    }
}

#[test]
fn a_search_only_gmail_runs_is_not_sent_back_here() {
    // Its filters made again, it runs here meanwhile, where "not" a search
    // matches everything.
    let not = Condition::not(Test::GmailSearch("invoice".into()));
    let set = with(vec![stop(1, vec![from("b")]), ask(vec![not])]);
    assert!(
        !widens(&set, RuleEdit::Save(stop(0, vec![from("z")]))),
        "goes last"
    );
    assert!(saving(&set, 1, |r| r.conditions = vec![from("b"), from("b")]));
    let set = with(vec![stop(1, vec![search("invoice")]), ask(vec![from("a")])]);
    assert!(saving(&set, 1, |r| r.actions.push(Action::MarkRead)));
    let set = with(vec![stop(1, vec![search("invoice")]), forward()]);
    assert!(!saving(&set, 1, |r| r.actions.push(Action::MarkRead)));
}

#[test]
fn an_asking_rule_behind_a_search_is_not_sent_back_here() {
    let set = with(vec![
        stop(1, vec![search("invoice")]),
        stop(2, vec![from("b")]),
        ask(vec![from("a")]),
    ]);
    // Narrower, but run here, where the search stops nothing.
    assert!(saving(&set, FORWARD, |r| {
        r.conditions.push(Condition::is(Test::Unread));
    }));
    // Its filter made anew, it runs here meanwhile.
    let mut later = set.clone();
    later.rules.reorder(2, 2);
    assert!(widens(&later, RuleEdit::Move(2, 1)));
    assert!(!saving(&set, FORWARD, |r| r.name = "Renamed".into()));
}

#[test]
fn a_search_is_not_taken_to_narrow() {
    let set = with(vec![forward(), stop(1, vec![search("x")])]);
    assert!(saving(&set, FORWARD, |r| r.conditions.push(search("x"))));
    assert!(widens(&set, RuleEdit::Move(1, 0)));
    let set = with(vec![off(stop(1, vec![search("x")])), forward()]);
    assert!(widens(&set, RuleEdit::SetOn(1, true)));
    let searching = Rule {
        conditions: vec![from("a"), search("x")],
        ..forward()
    };
    let set = with(vec![searching]);
    assert!(!saving(&set, FORWARD, |r| r.conditions.push(from("b"))));
}

#[test]
fn nothing_is_readied_while_an_asking_rule_is_off() {
    // Sent back to run here, where the search stops nothing.
    let stopped = stop(1, vec![search("invoice")]);
    let set = with(vec![stopped.clone(), off(ask(vec![from("a")]))]);
    assert!(saving(&set, FORWARD, |r| {
        r.conditions.push(Condition::is(Test::Unread));
    }));
    assert!(!saving(&set, FORWARD, |r| r.name = "Renamed".into()));
    assert!(!widens(&set, RuleEdit::Delete(FORWARD)));
    let here = off(stop(2, vec![Condition::is(Test::Unread)]));
    let set = with(vec![stopped.clone(), here, off(ask(vec![from("a")]))]);
    assert!(widens(&set, RuleEdit::SetOn(2, true)));
    let set = with(vec![stopped, ask(vec![from("a")])]);
    assert!(!widens(&set, RuleEdit::SetOn(FORWARD, false)));

    // Given a label another asks about.
    let asking = ask(vec![Condition::is(Test::HasLabel("L".into()))]);
    let one = Rule {
        id: 1,
        ..off(forward())
    };
    let set = with(vec![one, asking]);
    assert!(saving(&set, 1, |r| r
        .actions
        .push(Action::AddLabel("L".into()))));
    assert!(!saving(&set, 1, |r| r
        .actions
        .push(Action::AddLabel("M".into()))));

    // No longer put out of its own sight.
    let own = Rule {
        when: When::Waited,
        actions: [ask(vec![]).actions, vec![Action::SkipInbox]].concat(),
        ..ask(vec![Condition::is(Test::OlderThanDays(2))])
    };
    let mut set = with(vec![Rule { id: 1, ..off(own) }]);
    assert!(saving(&set, 1, |r| r.actions.truncate(1)));
    assert!(!saving(&set, 1, |r| r.conditions.push(from("b"))));
    set.rules.put(ask(vec![from("a")]));
    assert!(!widens(&set, RuleEdit::Delete(1)), "it was off");
    assert!(!saving(&set, 1, |r| r.conditions.push(from("b"))));
}
