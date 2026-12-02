//! What only the person may change about an account's rules (docs/rules.md,
//! "Safety").
//!
//! Where any rule forwards mail, asks an agent or keeps mail from spam, an
//! agent changes no rule, and no label the rules use. Nothing here works
//! out what a change would reach: the rules act on one another in too many
//! ways for that to be sure.

use crate::gmail::Filter;
use crate::{Local, Rule, RuleEdit, Settings, Test};

/// Whether the account has something that forwards, asks an agent or keeps
/// mail from spam: a rule, on or off, whether or not Gmail took it; a filter
/// made for one that may still be in Gmail; or a filter made in Gmail itself
/// that forwards.
pub fn is_guarded(settings: &Settings, local: &Local) -> bool {
    settings.rules.rules.iter().any(Rule::is_sensitive)
        || settings.made.iter().any(|m| is_sensitive(&m.filter))
        || local
            .elsewhere
            .iter()
            .any(|e| e.rule.as_ref().is_none_or(Rule::sends_mail))
}

fn is_sensitive(filter: &Filter) -> bool {
    let spam = postrinch_model::SystemLabel::Spam.provider_id();
    filter.forward.is_some() || filter.marker || filter.remove.iter().any(|l| l == spam)
}

/// Whether an agent may itself make `edit`, which turns `before` into
/// `after`.
pub fn agent_may(before: &Settings, after: &Settings, edit: &RuleEdit, local: &Local) -> bool {
    (!is_guarded(before, local) && !is_guarded(after, local))
        || ends_the_only_one(before, edit, local)
}

/// Whether the edit switches off or deletes the one rule that guards the
/// account. Nothing is left on that another rule could hand mail to. Not
/// while a filter it was imported from may still be in Gmail, doing the
/// same.
fn ends_the_only_one(before: &Settings, edit: &RuleEdit, local: &Local) -> bool {
    let (RuleEdit::SetOn(id, false) | RuleEdit::Delete(id)) = *edit else {
        return false;
    };
    let mut rest = before.clone();
    rest.rules.remove(id);
    rest.made.retain(|m| m.filter.rule != id);
    let imported = before.retire.iter().any(|(rule, _)| *rule == id);
    !imported && !is_guarded(&rest, local)
}

/// Whether the label is not an agent's to rename or delete: in a guarded
/// account, one that any rule or filter made in Gmail names, and every one
/// when any of them may name labels in a Gmail search.
pub fn guards_label(settings: &Settings, local: &Local, label: &str) -> bool {
    let mut rules = settings
        .rules
        .rules
        .iter()
        .map(Some)
        .chain(local.elsewhere.iter().map(|e| e.rule.as_ref()));
    is_guarded(settings, local)
        && rules
            .any(|rule| rule.is_none_or(|r| r.uses_label(label) || r.conditions.iter().any(names)))
}

/// Whether the condition is a Gmail search that may name labels. Broader
/// than Gmail's own reading: a word that merely holds an operator counts.
fn names(condition: &crate::Condition) -> bool {
    let Test::GmailSearch(query) = &condition.test else {
        return false;
    };
    let query = query.to_lowercase();
    ["label", "l:", "in:", "category:"]
        .iter()
        .any(|operator| query.contains(operator))
}

#[cfg(test)]
mod tests;
