//! Rules agents change and propose. An agent may change rules as the person
//! can, except in an account that has or would have a rule that forwards,
//! asks an agent or keeps mail from spam ([`postrinch_rules::guard`]). There
//! a saved rule may be proposed instead: it waits here, on this computer,
//! until the person saves or discards it in the rule editor.

use postrinch_model::EmailAddress;
use postrinch_rules::{Local, Proposed, Rule, RuleEdit, RuleSet, Settings, gmail, guard};
use serde::{Deserialize, Serialize};

use crate::{CommandError, CommandResult, Commands};

/// Why an agent's change to a label is not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelHeld {
    /// The account's rules guard it: only the person renames or deletes it.
    Guarded,
    /// The rule uses it, and would be left without it.
    UsedBy { rule: u32, name: String },
}

/// A proposed rule and its account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleProposal {
    pub account: EmailAddress,
    pub proposed: Proposed,
}

/// What became of a change an agent asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEdit {
    /// Made, to this rule.
    Done(u32),
    /// Not made: the person's to make, by saving this rule, which the rule
    /// editor can show them.
    Proposable(Rule),
    /// Not made: the person's to make, in Settings › Rules.
    Persons,
}

impl Commands {
    /// Make a change to the account's rules for an agent, unless it is the
    /// person's to make ([`guard::agent_may`]). Deciding and changing are
    /// one step, so no other change comes between. A saved rule stays on or
    /// off as it is.
    pub fn edit_rules_for_agent(
        &self,
        account: &EmailAddress,
        mut edit: RuleEdit,
    ) -> CommandResult<AgentEdit> {
        self.check(account)?;
        if let RuleEdit::Save(rule) = &edit {
            rule.check()
                .map_err(|e| CommandError::Invalid(e.to_string()))?;
        }
        self.store.update_rules(account, |settings, local| {
            let id = edit.rule();
            let current = settings.rules.get(id);
            if id != 0 && current.is_none() {
                return Err(CommandError::Invalid(format!("{account} has no rule {id}")));
            }
            let mut saves = None;
            if let RuleEdit::Save(rule) = &mut edit {
                closes_its_searches(rule, current)?;
                rule.enabled = current.is_none_or(|c| c.enabled);
                saves = Some(rule.clone());
            }
            let mut after = settings.clone();
            let changed = edit.clone().apply(&mut after);
            if guard::agent_may(settings, &after, &edit, local) {
                if let RuleEdit::Save(rule) = &edit {
                    stops_by_closed_searches(rule)?;
                }
                no_open_stop_reaches_further(&settings.rules, &after.rules)?;
                *settings = after;
                local.dirty = true;
                return Ok(AgentEdit::Done(changed));
            }
            Ok(saves
                .filter(Rule::editor_shows)
                .map_or(AgentEdit::Persons, AgentEdit::Proposable))
        })?
    }

    /// Make an agent's `change` to the label at the provider, renaming it
    /// or, when `deleting`, deleting it, unless that is the person's to do
    /// ([`guard::guards_label`]) or, deleting, a rule uses the label. Until
    /// the change returns, a change to the account's rules that would
    /// have it refused is itself refused
    /// ([`postrinch_store::Store::change_label`]).
    pub fn change_label_for_agent<T>(
        &self,
        account: &EmailAddress,
        label: &str,
        deleting: bool,
        change: impl FnOnce() -> T,
    ) -> CommandResult<Result<T, LabelHeld>> {
        self.check(account)?;
        let label = label.to_owned();
        let allowed = move |settings: &Settings, local: &Local| {
            if guard::guards_label(settings, local, &label) {
                return Err(LabelHeld::Guarded);
            }
            match settings.rules.rules.iter().find(|r| r.uses_label(&label)) {
                Some(rule) if deleting => Err(LabelHeld::UsedBy {
                    rule: rule.id,
                    name: rule.name.clone(),
                }),
                _ => Ok(()),
            }
        };
        Ok(self.store.change_label(account, allowed, change)?)
    }

    /// Keep `rule` for the person to check. Returns the proposal's id.
    pub fn propose_rule(
        &self,
        account: &EmailAddress,
        rule: Rule,
        agent: &str,
        reason: Option<String>,
    ) -> CommandResult<u32> {
        self.check(account)?;
        rule.check()
            .map_err(|e| CommandError::Invalid(e.to_string()))?;
        Ok(self.store.update_rules(account, |_, local| {
            let id = local.proposed.iter().map(|p| p.id + 1).max().unwrap_or(1);
            local.proposed.push(Proposed {
                id,
                rule,
                agent: agent.to_owned(),
                reason,
            });
            id
        })?)
    }

    /// Every proposal waiting, account by account, oldest first.
    pub fn rule_proposals(&self) -> CommandResult<Vec<RuleProposal>> {
        let mut all = Vec::new();
        for account in self.visible_accounts()? {
            let (_, local) = self.store.rules(&account.address)?;
            all.extend(local.proposed.into_iter().map(|proposed| RuleProposal {
                account: account.address.clone(),
                proposed,
            }));
        }
        Ok(all)
    }

    /// The proposal is saved or discarded: it goes.
    pub fn settle_rule_proposal(&self, account: &EmailAddress, id: u32) -> CommandResult<()> {
        self.check(account)?;
        self.store
            .update_rules(account, |_, local| local.proposed.retain(|p| p.id != id))?;
        Ok(())
    }
}

/// Refuse a Gmail search an agent writes that doesn't close what it opens,
/// which could reach out of its place in a filter's query. The person may
/// write one, and what they wrote may stay.
fn closes_its_searches(rule: &Rule, current: Option<&Rule>) -> CommandResult<()> {
    let written =
        |q: &str| !current.is_some_and(|c| c.gmail_searches().any(|old| old.trim() == q.trim()));
    let mut new = rule.gmail_searches().filter(|q| written(q));
    match new.find_map(gmail::unpaired) {
        Some(c) => Err(CommandError::Invalid(format!(
            "An agent's gmail_search closes each bracket and quote it opens, as \"…\", “…”, (…) or {{…}}, and writes no quote Gmail may not pair (« » „ ‟ ‹ ›): this one's {c} is left open."
        ))),
        None => Ok(()),
    }
}

/// Refuse a stop an agent saves with a Gmail search left open, even one the
/// person wrote: a stop stands in the filters of the rules after it, which
/// the search could reach into.
fn stops_by_closed_searches(rule: &Rule) -> CommandResult<()> {
    let open = rule
        .stop
        .then(|| rule.gmail_searches().find_map(gmail::unpaired));
    match open.flatten() {
        Some(c) => Err(CommandError::Invalid(format!(
            "Nothing was changed: an agent doesn't save a rule with `stop` while one of its gmail_searches has a bracket or quote left open, here {c}. Save it without `stop`, or with the search closed, or ask the person to do it in Settings › Rules."
        ))),
        None => Ok(()),
    }
}

/// Refuse a change that puts a rule after a stop whose Gmail search is left
/// open, where it wasn't before: switching either on, moving either, or
/// saving a new rule after the stop. The search stands in the later rule's
/// filter, and could reach out of its place there. The person's own stop
/// may stay as it is.
fn no_open_stop_reaches_further(before: &RuleSet, after: &RuleSet) -> CommandResult<()> {
    let reach = |set: &RuleSet| -> Vec<(u32, u32)> {
        let on: Vec<&Rule> = set.rules.iter().filter(|r| r.enabled).collect();
        let open = |r: &Rule| r.stop && r.gmail_searches().any(|q| gmail::unpaired(q).is_some());
        let mut pairs = Vec::new();
        for (i, stop) in on.iter().enumerate().filter(|(_, r)| open(r)) {
            pairs.extend(on[i + 1..].iter().map(|later| (stop.id, later.id)));
        }
        pairs
    };
    let was = reach(before);
    match reach(after).into_iter().find(|pair| !was.contains(pair)) {
        Some((stop, later)) => Err(CommandError::Invalid(format!(
            "Nothing was changed: rule {stop} stops, and one of its gmail_searches has a bracket or quote left open, which would stand in the Gmail filter of rule {later} after it. An agent doesn't put a rule after such a stop; ask the person to close the search in Settings › Rules."
        ))),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "rules_proposed_tests.rs"]
mod tests;
