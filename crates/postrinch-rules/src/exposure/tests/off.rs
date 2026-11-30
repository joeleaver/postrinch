//! Rules that are off, and the plan of what Gmail would run were they on.

use super::*;
use crate::gmail::FILTER_LIMIT;

fn has(label: &str) -> Condition {
    Condition::is(Test::HasLabel(label.into()))
}

/// An asking rule, off, that does `action` too.
fn off_also(id: u32, action: Action) -> Rule {
    let mut rule = off(ask(vec![from("a")]));
    rule.actions.push(action);
    Rule { id, ..rule }
}

fn widened_by(before: &Settings, edit: RuleEdit) -> BTreeSet<u32> {
    let mut after = before.clone();
    edit.apply(&mut after);
    widened(before, &after, 0)
}

#[test]
fn an_off_rule_feeds_nothing_so_may_go_or_be_narrowed() {
    let add = |l: &str| Action::AddLabel(l.into());
    let set = with(vec![off_also(1, add("L")), ask(vec![has("L")])]);
    assert!(!widens(&set, RuleEdit::Delete(1)));
    assert!(!saving(&set, 1, |r| r.conditions.push(from("b"))));
    assert!(!saving(&set, 1, |r| r.actions.truncate(1)), "labels none");
    assert!(!saving(&set, 1, |r| drop(r.actions.remove(0))), "asks none");
    // Switching it on starts both it and the one it feeds; widened, it
    // would feed that more when it is.
    let both = BTreeSet::from([1, FORWARD]);
    assert_eq!(widened_by(&set, RuleEdit::SetOn(1, true)), both);
    let mut wider = set.rules.rules[0].clone();
    wider.conditions = vec![from("z")];
    assert_eq!(widened_by(&set, RuleEdit::Save(wider)), both);
    let mut other = set.rules.rules[0].clone();
    other.conditions.push(from("b"));
    other.enabled = true;
    assert_eq!(widened_by(&set, RuleEdit::Save(other)), both);
    // No longer its own to guard, it is still not an agent's to switch on.
    let mut plain = set.clone();
    plain.rules.rules[0].actions.remove(0);
    assert!(widens(&plain, RuleEdit::SetOn(1, true)));

    // Narrowed so that Gmail would run it, it would feed spam too.
    let mut here = off_also(1, add("L"));
    here.matching = Match::Any;
    here.conditions.push(Condition::is(Test::Unread));
    let set = with(vec![here, ask(vec![has("L")])]);
    let mut gmails = set.rules.rules[0].clone();
    gmails.conditions.truncate(1);
    assert_eq!(widened_by(&set, RuleEdit::Save(gmails)), both);

    // The order of those off decides which category mail ends in.
    let category = |id, c| off_also(id, Action::Category(c));
    let social = Condition::is(Test::InCategory(Category::Social));
    let set = with(vec![
        category(1, Category::Social),
        category(2, Category::Updates),
        ask(vec![social]),
    ]);
    assert!(widens(&set, RuleEdit::Move(1, 1)));
    assert!(!widens(&set, RuleEdit::Delete(1)));

    // One that is on does feed it.
    let on = Rule {
        enabled: true,
        ..off_also(1, add("L"))
    };
    let set = with(vec![on, ask(vec![has("L")])]);
    assert!(widens(&set, RuleEdit::Delete(1)));
    assert!(saving(&set, 1, |r| r.conditions.push(from("b"))));
}

#[test]
fn an_off_rule_that_changes_what_it_looks_at_may_be_narrowed() {
    let mut own = off_also(1, Action::MarkRead);
    own.when = When::Waited;
    own.conditions = vec![
        Condition::is(Test::OlderThanDays(2)),
        Condition::is(Test::Unread),
    ];
    let set = with(vec![own]);
    assert!(!saving(&set, 1, |r| r.conditions.push(from("b"))));
    // Marking it read is what keeps it from asking again.
    assert!(saving(&set, 1, |r| r.actions.truncate(1)));
}

#[test]
fn an_off_rule_hides_nothing_from_others() {
    for away in [Action::Trash, Action::SkipInbox] {
        let set = with(vec![off_also(1, away), ask(vec![from("a")])]);
        assert!(!saving(&set, 1, |r| r.conditions.push(from("b"))));
        assert!(!widens(&set, RuleEdit::Delete(1)));
    }
}

#[test]
fn a_waited_rule_that_hides_mail_is_not_switched_off() {
    for away in [Action::Trash, Action::SkipInbox] {
        // Run here, so that no filter of it changes.
        let hides = Rule {
            when: When::Waited,
            ..rule(1, vec![Condition::is(Test::OlderThanDays(2))], vec![away])
        };
        let set = with(vec![hides, ask(vec![from("a")])]);
        assert!(widens(&set, RuleEdit::SetOn(1, false)));
        assert!(widens(&set, RuleEdit::Delete(1)));
        assert!(saving(&set, 1, |r| r.conditions.push(from("b"))));
        // Nor stopped more often.
        let mut stop = off(stop(2, vec![Condition::is(Test::OlderThanDays(9))]));
        stop.when = When::Waited;
        let mut stopped = with(vec![stop]);
        stopped.rules.rules.extend(set.rules.rules);
        assert!(widens(&stopped, RuleEdit::SetOn(2, true)));
    }
}

#[test]
fn a_rule_off_does_not_hide_what_gmail_runs_now() {
    // On, the first would take the last one's place among Gmail's filters,
    // but it is off.
    let first = Rule {
        id: 1,
        ..off(forward())
    };
    let stop = stop(2, vec![search("invoice")]);
    let before = with(vec![first, stop, ask(vec![from("a")])]);
    let mut after = before.clone();
    let mut last = after.rules.get(FORWARD).unwrap().clone();
    last.conditions.push(Condition::is(Test::Unread));
    RuleEdit::Save(last).apply(&mut after);
    let room = FILTER_LIMIT - 2;
    let in_gmail = |p: Plan| p.filters.iter().any(|f| f.rule == FORWARD);
    assert!(in_gmail(before.plan(true, room)));
    assert!(!in_gmail(readied(&before).plan(true, room)));
    assert!(widened(&before, &after, room).contains(&FORWARD));
}

#[test]
fn a_stop_that_is_off_does_not_hide_what_gmail_would_run() {
    let unread = || Condition::is(Test::Unread);
    let first = Rule {
        id: 1,
        stop: true,
        conditions: vec![unread()],
        ..off(forward())
    };
    let here = stop(2, vec![from("b"), unread()]);
    let set = with(vec![here, first, off(forward())]);
    let mut now = set.rules.get(2).unwrap().clone();
    now.conditions.truncate(1);
    assert!(widened_by(&set, RuleEdit::Save(now)).contains(&FORWARD));
}

#[test]
fn a_search_by_category_sees_what_rules_put_there() {
    let social = rule(1, vec![from("c")], vec![Action::Category(Category::Social)]);
    let set = with(vec![social, ask(vec![search("category:social")])]);
    assert!(!widened_by(&set, RuleEdit::Delete(1)).is_empty());
    // By what it feeds, and not by its filters alone.
    let mut searching = set.clone();
    searching.rules.rules[1].actions = forward().actions;
    assert!(widens(&searching, RuleEdit::Delete(1)));
    assert!(searches_by_label(&searching));
}

#[test]
fn an_open_search_is_not_taken_to_narrow() {
    let pipes = |r: Rule| Rule {
        conditions: vec![search("10\" pipe")],
        ..r
    };
    let set = with(vec![pipes(forward())]);
    // What is put beside it, its quote may take in.
    assert!(saving(&set, FORWARD, |r| r.conditions.push(from("b"))));
    assert!(!saving(&set, FORWARD, |r| r.name = "Renamed".into()));
    assert!(!widens(&set, RuleEdit::SetOn(FORWARD, false)));
    // Nor in a stop before it.
    let set = with(vec![pipes(stop(1, vec![])), forward()]);
    assert!(saving(&set, FORWARD, |r| r.conditions.push(from("b"))));
    assert!(!saving(&set, 1, |r| r.name = "Renamed".into()));
    // Less of it is less.
    let keep = pipes(rule(1, vec![], vec![Action::NeverSpam]));
    let set = with(vec![keep, forward()]);
    assert!(!widens(&set, RuleEdit::SetOn(1, false)));
}
