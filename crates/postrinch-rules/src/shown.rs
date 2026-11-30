//! What the rule editor can show of a rule.

use crate::{Rule, Test};

impl Rule {
    /// Whether the rule editor can show it just as it is, so that what the
    /// person saves there is what was proposed. The editor has no words for
    /// the opposite of some tests, and shows sizes to a hundredth of a MB.
    pub fn editor_shows(&self) -> bool {
        self.conditions.iter().all(|c| match &c.test {
            Test::FromAddress(_)
            | Test::SubjectWords(_)
            | Test::Words(_)
            | Test::HasAttachment
            | Test::Unread
            | Test::HasLabel(_)
            | Test::InCategory(_) => true,
            Test::LargerThan(bytes) | Test::SmallerThan(bytes) => {
                let mb = 1_048_576.0;
                let shown = format!("{:.2}", *bytes as f64 / mb).parse::<f64>();
                !c.negate && shown.is_ok_and(|n| (n * mb) as u64 == *bytes)
            }
            _ => !c.negate,
        })
    }
}
