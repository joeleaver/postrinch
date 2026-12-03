//! What the rule editor can show of a rule.

use crate::visible::{Ink, on_one_line};
use crate::{Action, Rule, Test};

impl Rule {
    /// Whether the rule editor can show it just as it is, so that what the
    /// person saves there is what was proposed. The editor has no words for
    /// the opposite of some tests, shows sizes to a hundredth of a MB, and
    /// shows everything typed on one line, so not what a line can't show
    /// ([`crate::visible`]), as `ink` says the field's fonts draw it.
    pub fn editor_shows(&self, ink: &dyn Ink) -> bool {
        let shows = |v: &str| on_one_line(v, ink);
        let conditions = self.conditions.iter().all(|c| match &c.test {
            Test::FromAddress(v) | Test::SubjectWords(v) | Test::Words(v) => shows(v),
            Test::FromDomain(v)
            | Test::FromWords(v)
            | Test::RecipientAddress(v)
            | Test::ToAddress(v)
            | Test::CcAddress(v)
            | Test::SubjectPhrase(v)
            | Test::Phrase(v)
            | Test::AttachmentType(v)
            | Test::AttachmentName(v)
            | Test::GmailSearch(v) => !c.negate && shows(v),
            Test::HasAttachment | Test::Unread | Test::HasLabel(_) | Test::InCategory(_) => true,
            Test::LargerThan(bytes) | Test::SmallerThan(bytes) => {
                let mb = 1_048_576.0;
                let shown = format!("{:.2}", *bytes as f64 / mb).parse::<f64>();
                !c.negate && shown.is_ok_and(|n| (n * mb) as u64 == *bytes)
            }
            Test::Starred | Test::InInbox | Test::OlderThanDays(_) => !c.negate,
        });
        let actions = self.actions.iter().all(|a| match a {
            Action::Forward(address) => shows(address),
            Action::AskAgent { prompt, .. } => shows(prompt),
            _ => true,
        });
        conditions && actions && shows(&self.name)
    }
}
