//! Whether a change to an account's rules could start or widen forwarding,
//! or asking an agent: what only the person may do (docs/rules.md,
//! "Safety").
//!
//! [`widened`] compares the rules before a change with the rules after it,
//! so it holds whatever the change was: a rule saved, switched, moved or
//! deleted. It errs towards saying yes. A rule that is off is held to the
//! same as one that is on, so that nothing is readied for the moment the
//! person switches it on; switching it off widens nothing of its own.
//!
//! What reaches a rule depends on more than the rule:
//!
//! - the earlier rules that say "stop";
//! - whether Gmail or Postrinch runs it: only Gmail forwards, and only
//!   Gmail can run a `GmailSearch`;
//! - rules that keep mail out of spam, which is neither forwarded nor
//!   asked about;
//! - for asking an agent, rules that change what it looks at (labels, read,
//!   starred) or that take mail out of its sight (trash, skip the inbox).

use std::collections::BTreeSet;

use postrinch_model::SystemLabel;

use crate::gmail::{Filter, Plan, unpaired};
use crate::{Action, Category, Match, Rule, Settings, Test};

const UNREAD: &str = "UNREAD";
const STARRED: &str = "STARRED";

/// The rules that, after the change, could forward mail or ask an agent
/// about mail they did not before, by id. `others` is how many filters the
/// account has that are not Postrinch's.
pub fn widened(before: &Settings, after: &Settings, others: usize) -> BTreeSet<u32> {
    let before = View::new(before, others);
    let after = View::new(after, others);
    let sensitive: Vec<&Rule> = after.rules.iter().filter(|r| r.is_sensitive()).collect();
    if sensitive.is_empty() {
        return BTreeSet::new();
    }
    // Mail newly kept out of spam reaches every one of them.
    if after
        .rules
        .iter()
        .filter(|r| r.actions.contains(&Action::NeverSpam))
        .any(|r| reaches_more(&before, &after, r, |a| *a == Action::NeverSpam))
    {
        return sensitive.iter().map(|r| r.id).collect();
    }
    sensitive
        .into_iter()
        .filter(|r| {
            reaches_more(&before, &after, r, Action::is_sensitive)
                || (!just_switched_off(&before, r) && sees_differently(&before, &after, r))
        })
        .map(|r| r.id)
        .collect()
}

/// Whether the settings have a rule that forwards or asks an agent, and
/// any rule with a `GmailSearch` that may name labels. What such a search
/// finds changes with a label's name, and every rule may decide what the
/// first reaches: by stopping, by what it changes, by keeping from spam.
pub fn searches_by_label(settings: &Settings) -> bool {
    let rules = &settings.rules.rules;
    rules.iter().any(Rule::is_sensitive)
        && rules
            .iter()
            .flat_map(Rule::gmail_searches)
            .any(|q| contains_any(q, &["label", "l:", "in:", "category:"]))
}

/// An account's rules and where each runs, were Postrinch allowed to make
/// filters: what it would come to when it is.
struct View<'s> {
    rules: &'s [Rule],
    plan: Plan,
    /// The plan were the rules that forward or ask, and are off, on.
    readied: Plan,
}

impl<'s> View<'s> {
    fn new(settings: &'s Settings, others: usize) -> Self {
        Self {
            rules: &settings.rules.rules,
            plan: settings.plan(true, others),
            readied: readied(settings).plan(true, others),
        }
    }

    fn get(&self, id: u32) -> Option<&'s Rule> {
        self.rules.iter().find(|r| r.id == id)
    }

    /// The rules before `id` that keep mail from it.
    fn stops(&self, id: u32) -> Vec<&'s Rule> {
        let Some(at) = self.rules.iter().position(|r| r.id == id) else {
            return Vec::new();
        };
        let when = self.rules[at].when;
        self.rules[..at]
            .iter()
            .filter(|r| r.enabled && r.stop && r.when == when)
            .collect()
    }

    /// Every filter Gmail would have for the rule, as the rules are and were
    /// those that forward or ask on.
    fn filters(&self, id: u32) -> BTreeSet<&Filter> {
        self.plan
            .filters
            .iter()
            .chain(&self.readied.filters)
            .filter(|f| f.rule == id)
            .collect()
    }

    fn in_gmail(&self, id: u32) -> bool {
        self.plan.filters.iter().any(|f| f.rule == id)
    }

    fn would_be_in_gmail(&self, id: u32) -> bool {
        self.readied.filters.iter().any(|f| f.rule == id)
    }

    /// The Gmail searches that end up in the rule's query: its own, and
    /// those of the rules that stop before it.
    fn searches(&self, id: u32) -> BTreeSet<&'s str> {
        self.get(id)
            .into_iter()
            .chain(self.stops(id))
            .flat_map(Rule::gmail_searches)
            .collect()
    }

    /// The rules that are on, or that only the person switches on.
    fn live(&self) -> impl Iterator<Item = &'s Rule> {
        self.rules.iter().filter(|r| r.enabled || r.is_sensitive())
    }
}

/// The settings, with every rule that forwards or asks on. One that was off
/// still stops nothing.
fn readied(settings: &Settings) -> Settings {
    let mut settings = settings.clone();
    for rule in &mut settings.rules.rules {
        if rule.is_sensitive() && !rule.enabled {
            rule.enabled = true;
            rule.stop = false;
        }
    }
    settings
}

/// Whether a Gmail search is newly part of rule `id`'s query, or one that
/// leaves something open stands in a new query. What is written there is
/// Gmail's to read, so neither is taken to narrow anything.
fn newly_searches(before: &View<'_>, after: &View<'_>, id: u32) -> bool {
    let searches = after.searches(id);
    !searches.is_subset(&before.searches(id))
        || (searches.iter().any(|q| unpaired(q).is_some())
            && !after.filters(id).is_subset(&before.filters(id)))
}

/// Whether `rule`, as it is after the change, could do those of its actions
/// `which` picks to mail it did not do them to before.
fn reaches_more(
    before: &View<'_>,
    after: &View<'_>,
    rule: &Rule,
    which: impl Fn(&Action) -> bool,
) -> bool {
    let Some(old) = before.get(rule.id) else {
        return true;
    };
    let new_action = rule
        .actions
        .iter()
        .any(|a| which(a) && !old.actions.contains(a));
    new_action
        || (rule.enabled && !old.enabled)
        || !covers(old, rule)
        || less_stopped(before, after, rule.id)
        || newly_searches(before, after, rule.id)
        // Gmail alone forwards and keeps mail from spam, and it marks for an
        // agent mail that a rule run here leaves alone (spam, sent mail).
        || (after.in_gmail(rule.id) && !before.in_gmail(rule.id))
        || (after.would_be_in_gmail(rule.id) && !before.would_be_in_gmail(rule.id))
}

/// Whether some rule that kept mail from rule `id` no longer keeps it all.
fn less_stopped(before: &View<'_>, after: &View<'_>, id: u32) -> bool {
    let stops = after.stops(id);
    before
        .stops(id)
        .iter()
        .any(|old| !stops.iter().any(|new| covers(new, old)))
}

/// Whether `wide` surely matches everything `narrow` does.
fn covers(wide: &Rule, narrow: &Rule) -> bool {
    if wide.when != narrow.when {
        return false;
    }
    let within = |a: &Rule, b: &Rule| a.conditions.iter().all(|c| b.conditions.contains(c));
    let one = |r: &Rule| r.conditions.len() == 1;
    let all = |r: &Rule| r.matching == Match::All || one(r);
    let any = |r: &Rule| r.matching == Match::Any || one(r);
    // Every condition of `wide` is asked of mail `narrow` matches too; or
    // each way to match `narrow` is a way to match `wide`.
    (all(wide) && all(narrow) && within(wide, narrow))
        || (any(wide) && any(narrow) && within(narrow, wide))
}

/// Whether the change itself switched `rule` off, after which it looks at
/// nothing.
fn just_switched_off(before: &View<'_>, rule: &Rule) -> bool {
    !rule.enabled && before.get(rule.id).is_some_and(|old| old.enabled)
}

/// Whether other rules' doings could bring the sensitive `rule` mail, or
/// mail in another state, than before.
fn sees_differently(before: &View<'_>, after: &View<'_>, rule: &Rule) -> bool {
    // What decides about its mail: itself, and the rules that stop.
    let deciding: Vec<&Rule> = [before, after]
        .into_iter()
        .flat_map(|v| v.get(rule.id).into_iter().chain(v.stops(rule.id)))
        .collect();
    let asks = rule.actions.iter().any(Action::asks_agent);
    // Until Gmail has its filters a rule runs here, where a Gmail search
    // matches nothing (and its opposite everything).
    if asks
        && deciding.iter().any(|r| r.gmail_searches().next().is_some())
        && deciding
            .iter()
            .any(|r| before.filters(r.id) != after.filters(r.id))
    {
        return true;
    }
    let looked_at: Vec<State> = deciding.iter().flat_map(|r| states(r)).collect();
    if fed_differently(before, after, rule, &looked_at) {
        return true;
    }
    // Mail in the trash is never asked about, nor, for some rules, mail
    // out of the inbox.
    asks && before.rules.iter().any(|w| {
        withholds(w)
            && if w.enabled {
                withholds_less(before, after, w)
            } else {
                // Off, it withholds nothing but, once on, from itself.
                w.id == rule.id && withholdings(w).any(|a| !rule.actions.contains(a))
            }
    })
}

/// The rule's actions that take mail out of an agent's sight.
fn withholdings(rule: &Rule) -> impl Iterator<Item = &Action> {
    rule.actions
        .iter()
        .filter(|a| matches!(a, Action::SkipInbox | Action::Trash))
}

fn withholds(rule: &Rule) -> bool {
    withholdings(rule).next().is_some()
}

/// Whether the withholding rule `old`, which was on, takes less mail out of
/// sight after the change.
fn withholds_less(before: &View<'_>, after: &View<'_>, old: &Rule) -> bool {
    let Some(new) = after.get(old.id).filter(|r| r.enabled) else {
        return true;
    };
    withholdings(old).any(|a| !new.actions.contains(a))
        || !covers(new, old)
        // Stopped more often than it was.
        || less_stopped(after, before, old.id)
        // Gmail withholds mail before rules here look at it, and until it
        // has a changed rule's filters it doesn't.
        || (before.in_gmail(old.id) && before.filters(old.id) != after.filters(old.id))
}

/// Something about a message that other rules can change: a label's id, or
/// any, where a Gmail search may look at it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Label(String),
    Any,
}

/// The states the rule's conditions look at.
fn states(rule: &Rule) -> Vec<State> {
    rule.conditions
        .iter()
        .filter_map(|c| {
            let id = match &c.test {
                Test::Unread => UNREAD,
                Test::Starred => STARRED,
                Test::HasLabel(l) => l,
                Test::InCategory(category) => category.label_id(),
                Test::InInbox => SystemLabel::Inbox.provider_id(),
                Test::GmailSearch(q) => return search_looks_at_state(q).then_some(State::Any),
                _ => return None,
            };
            Some(State::Label(id.to_owned()))
        })
        .collect()
}

/// Whether a Gmail search may ask about labels, places or flags. Broader
/// than Gmail's own reading: a word that merely holds one counts.
fn search_looks_at_state(query: &str) -> bool {
    contains_any(query, &["label", "in:", "is:", "category:", "has:", "l:"])
}

fn contains_any(query: &str, operators: &[&str]) -> bool {
    let query = query.to_lowercase();
    operators.iter().any(|op| query.contains(op))
}

/// The labels (and flags, as labels) an action adds or removes.
fn touches(action: &Action) -> Vec<&str> {
    let important = SystemLabel::Important.provider_id();
    match action {
        Action::AddLabel(id) => vec![id],
        Action::SkipInbox => vec![SystemLabel::Inbox.provider_id()],
        Action::MarkRead => vec![UNREAD],
        Action::Star => vec![STARRED],
        Action::MarkImportant | Action::NeverImportant => vec![important],
        Action::Category(_) => Category::ALL.iter().map(|c| c.label_id()).collect(),
        Action::NeverSpam => vec![
            SystemLabel::Spam.provider_id(),
            SystemLabel::Inbox.provider_id(),
        ],
        Action::Trash => vec![SystemLabel::Trash.provider_id()],
        Action::Forward(_) | Action::AskAgent { .. } => Vec::new(),
    }
}

/// A rule that changes what another looks at, with all that decides which
/// mail it changes; names aside.
#[derive(PartialEq)]
struct Feeder {
    rule: Rule,
    stops: Vec<Rule>,
    filters: BTreeSet<Filter>,
}

/// Whether the rules that change one of `looked_at` change it on other mail
/// after the change than before, as `rule` could come to see. One that is
/// off, and stays so, feeds nothing: it may go, or be narrowed.
fn fed_differently(before: &View<'_>, after: &View<'_>, rule: &Rule, looked_at: &[State]) -> bool {
    let fed = |action: &Action| {
        touches(action).into_iter().any(|id| {
            looked_at.iter().any(|s| match s {
                State::Any => true,
                State::Label(l) => l == id,
            })
        })
    };
    let feeds = |r: &Rule| r.actions.iter().any(fed);
    let unnamed = |r: &Rule| Rule {
        name: String::new(),
        ..r.clone()
    };
    // One that was off and, if it is still there to switch on, feeds no
    // more. The rule itself also goes on changing what it looks at: that
    // may be what keeps it from asking again.
    let reduced = |old: &Rule, new: Option<&Rule>| {
        !old.enabled
            && new.is_none_or(|new| {
                !reaches_more(before, after, new, fed)
                    && (new.id != rule.id
                        || old
                            .actions
                            .iter()
                            .all(|a| !fed(a) || new.actions.contains(a)))
            })
    };
    // Each in order, with all that decides which mail it changes: nothing
    // where that is only reduced.
    let feeders = |view: &View<'_>| -> Vec<(u32, Option<Feeder>)> {
        view.live()
            .filter(|r| feeds(r))
            .filter_map(|r| {
                let new = after.live().find(|n| n.id == r.id);
                if before.get(r.id).is_some_and(|old| reduced(old, new)) {
                    return new.filter(|n| feeds(n)).map(|n| (n.id, None));
                }
                let stops = view.stops(r.id).into_iter().map(unnamed).collect();
                let filters = view.filters(r.id).into_iter().cloned().collect();
                let rule = unnamed(r);
                let feeder = Feeder {
                    rule,
                    stops,
                    filters,
                };
                Some((r.id, Some(feeder)))
            })
            .collect()
    };
    feeders(before) != feeders(after)
}

#[cfg(test)]
mod tests;
