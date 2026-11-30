//! Rules agents change and propose. An agent may change rules as the person
//! can, unless the change could start or widen forwarding or asking an
//! agent ([`postrinch_rules::exposure`]). A rule that forwards or asks may
//! be proposed instead: it waits here, on this computer, until the person
//! saves or discards it in the rule editor.

use postrinch_model::EmailAddress;
use postrinch_rules::{Proposed, Rule, RuleEdit, exposure, gmail};
use serde::{Deserialize, Serialize};

use crate::{CommandError, CommandResult, Commands};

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
    /// Not made: it saves this rule, which would forward mail or ask an
    /// agent as it did not before, and leaves other rules' reach alone. The
    /// rule editor shows all it would do, so it may be proposed.
    Proposable(Rule),
    /// Not made: these rules would forward mail or ask an agent about mail
    /// they don't now.
    Persons(Vec<Rule>),
}

impl Commands {
    /// Make a change to the account's rules for an agent, unless it could
    /// start or widen forwarding or asking an agent. Deciding and changing
    /// are one step, so no other change comes between. A saved rule stays
    /// on or off as it is.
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
            let changed = edit.apply(&mut after);
            let widened = exposure::widened(settings, &after, local.elsewhere.len());
            if widened.is_empty() {
                *settings = after;
                local.dirty = true;
                return Ok(AgentEdit::Done(changed));
            }
            if let Some(rule) = saves
                && widened.iter().eq([&changed])
            {
                return Ok(AgentEdit::Proposable(rule));
            }
            let mut rules = after.rules.rules;
            rules.retain(|r| widened.contains(&r.id));
            Ok(AgentEdit::Persons(rules))
        })?
    }

    /// Whether the account has rules whose reach depends on labels' names
    /// ([`exposure::searches_by_label`]).
    pub fn rules_search_by_label(&self, account: &EmailAddress) -> CommandResult<bool> {
        self.check(account)?;
        let (settings, _) = self.store.rules(account)?;
        Ok(exposure::searches_by_label(&settings))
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
    let written = |q: &str| !current.is_some_and(|c| c.gmail_searches().any(|old| old == q));
    let mut new = rule.gmail_searches().filter(|q| written(q));
    match new.find_map(gmail::unpaired) {
        Some(c) => Err(CommandError::Invalid(format!(
            "An agent's gmail_search closes each bracket and quote it opens, as \"…\", “…”, (…) or {{…}}: this one's {c} has no other half."
        ))),
        None => Ok(()),
    }
}
