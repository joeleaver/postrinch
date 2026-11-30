//! The changes the Rules page and agents make to an account's rules, each
//! done in one place, so that what a change would do can be worked out
//! before it is made ([`crate::exposure`]).

use crate::{Rule, Settings};

/// One change to an account's rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleEdit {
    /// Put the rule in place of the one with its id, or at the end as a new
    /// one when its id is 0.
    Save(Rule),
    Delete(u32),
    SetOn(u32, bool),
    /// Move the rule to this place in the order rules run.
    Move(u32, usize),
}

impl RuleEdit {
    /// The rule it changes; 0 for a new one.
    pub fn rule(&self) -> u32 {
        match self {
            RuleEdit::Save(rule) => rule.id,
            RuleEdit::Delete(id) | RuleEdit::SetOn(id, _) | RuleEdit::Move(id, _) => *id,
        }
    }

    /// Make the change. Returns the changed rule's id, a new rule's
    /// included.
    pub fn apply(self, settings: &mut Settings) -> u32 {
        let mut changed = self.rule();
        match self {
            RuleEdit::Save(mut rule) => {
                if rule.id == 0 {
                    rule.id = settings.rules.take_id();
                }
                changed = rule.id;
                // Changed, it may be one Gmail takes.
                settings.refused.remove(&rule.id);
                settings.rules.put(rule);
            }
            RuleEdit::Delete(id) => {
                settings.rules.remove(id);
                settings.refused.remove(&id);
            }
            RuleEdit::SetOn(id, on) => {
                if let Some(rule) = settings.rules.rules.iter_mut().find(|r| r.id == id) {
                    rule.enabled = on;
                }
            }
            RuleEdit::Move(id, to) => settings.rules.reorder(id, to),
        }
        changed
    }
}
