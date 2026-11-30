//! What the rule editor can show of a rule.

use unicode_properties::{GeneralCategory as Kind, UnicodeGeneralCategory};

use crate::{Action, Rule, Test};

impl Rule {
    /// Whether the rule editor can show it just as it is, so that what the
    /// person saves there is what was proposed. The editor has no words for
    /// the opposite of some tests, shows sizes to a hundredth of a MB, and
    /// shows everything typed on one line.
    pub fn editor_shows(&self) -> bool {
        let conditions = self.conditions.iter().all(|c| match &c.test {
            Test::FromAddress(v) | Test::SubjectWords(v) | Test::Words(v) => on_one_line(v),
            Test::FromDomain(v)
            | Test::FromWords(v)
            | Test::RecipientAddress(v)
            | Test::ToAddress(v)
            | Test::CcAddress(v)
            | Test::SubjectPhrase(v)
            | Test::Phrase(v)
            | Test::AttachmentType(v)
            | Test::AttachmentName(v)
            | Test::GmailSearch(v) => !c.negate && on_one_line(v),
            Test::HasAttachment | Test::Unread | Test::HasLabel(_) | Test::InCategory(_) => true,
            Test::LargerThan(bytes) | Test::SmallerThan(bytes) => {
                let mb = 1_048_576.0;
                let shown = format!("{:.2}", *bytes as f64 / mb).parse::<f64>();
                !c.negate && shown.is_ok_and(|n| (n * mb) as u64 == *bytes)
            }
            Test::Starred | Test::InInbox | Test::OlderThanDays(_) => !c.negate,
        });
        let actions = self.actions.iter().all(|a| match a {
            Action::Forward(address) => on_one_line(address),
            Action::AskAgent { prompt, .. } => on_one_line(prompt),
            _ => true,
        });
        conditions && actions && on_one_line(&self.name)
    }
}

/// Whether a field of one line shows every character of `value`. It drops
/// line breaks, and shows others as nothing or as a plain space.
fn on_one_line(value: &str) -> bool {
    !value.chars().any(|c| {
        matches!(
            c.general_category(),
            Kind::Control
                | Kind::Format
                | Kind::LineSeparator
                | Kind::ParagraphSeparator
                | Kind::PrivateUse
                | Kind::Unassigned
        ) || is_blank(c)
    })
}

/// The letters, marks and symbols Unicode gives nothing to show: the rest of
/// its Default_Ignorable_Code_Point, and the empty braille pattern.
fn is_blank(c: char) -> bool {
    matches!(c,
        '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{ffa0}' | '\u{e0100}'..='\u{e01ef}')
}
