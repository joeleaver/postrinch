//! Gmail's filters Postrinch did not make, as the window shows them: in a
//! line, and as the rule importing one makes.

use std::collections::HashMap;

use postrinch_model::EmailAddress;

use crate::google::api::FilterResource;

/// A filter made elsewhere, in a line: its search, then what it does.
pub(super) fn describe(f: &FilterResource, names: &HashMap<&str, &str>) -> String {
    let c = &f.criteria;
    let mut what = Vec::new();
    for (op, value) in [("from", &c.from), ("to", &c.to), ("subject", &c.subject)] {
        if let Some(v) = value {
            what.push(format!("{op}:({v})"));
        }
    }
    if let Some(q) = &c.query {
        what.push(q.clone());
    }
    if let Some(q) = &c.negated_query {
        what.push(format!("-{{{q}}}"));
    }
    if c.has_attachment {
        what.push("has:attachment".into());
    }
    if let (Some(size), Some(cmp)) = (c.size, &c.size_comparison) {
        what.push(format!(
            "{}:{size}",
            if cmp == "larger" { "larger" } else { "smaller" }
        ));
    }
    let a = &f.action;
    let mut does = Vec::new();
    for id in &a.add_label_ids {
        does.push(match id.as_str() {
            "STARRED" => "star".to_owned(),
            "IMPORTANT" => "mark important".to_owned(),
            "TRASH" => "trash".to_owned(),
            other => format!("label {}", names.get(other).copied().unwrap_or(other)),
        });
    }
    for id in &a.remove_label_ids {
        does.push(match id.as_str() {
            "INBOX" => "skip the inbox".to_owned(),
            "UNREAD" => "mark read".to_owned(),
            "SPAM" => "never send to spam".to_owned(),
            "IMPORTANT" => "never important".to_owned(),
            other => format!("remove {}", names.get(other).copied().unwrap_or(other)),
        });
    }
    if let Some(to) = &a.forward {
        does.push(format!("forward to {to}"));
    }
    format!("{} \u{2192} {}", what.join(" "), does.join(", "))
}

/// A filter made in Gmail, as the rule importing it makes: what the
/// vocabulary says exactly where it can, the rest as Gmail search.
pub(super) fn as_rule(f: &FilterResource, names: &HashMap<&str, &str>) -> postrinch_rules::Rule {
    use postrinch_rules::{Action, Category, Condition, Rule, Test};
    let c = &f.criteria;
    let mut conditions = Vec::new();
    let exact = |a: &str| EmailAddress::parse(a).is_ok() && !a.contains(['*', '(', ')', ' ']);
    if let Some(from) = &c.from {
        conditions.push(Condition::is(if exact(from) {
            Test::FromAddress(from.trim().into())
        } else {
            Test::GmailSearch(format!("from:({from})"))
        }));
    }
    if let Some(to) = &c.to {
        conditions.push(Condition::is(if exact(to) {
            Test::RecipientAddress(to.trim().into())
        } else {
            Test::GmailSearch(format!("to:({to})"))
        }));
    }
    if let Some(subject) = &c.subject {
        let plain = postrinch_rules::words(subject).join(" ") == subject.trim().to_lowercase();
        conditions.push(Condition::is(if plain {
            Test::SubjectWords(subject.trim().into())
        } else {
            Test::GmailSearch(format!("subject:({subject})"))
        }));
    }
    if let Some(q) = &c.query {
        conditions.push(Condition::is(Test::GmailSearch(q.clone())));
    }
    if let Some(q) = &c.negated_query {
        conditions.push(Condition::not(Test::GmailSearch(q.clone())));
    }
    if c.has_attachment {
        conditions.push(Condition::is(Test::HasAttachment));
    }
    if let (Some(size), Some(cmp)) = (c.size, &c.size_comparison) {
        conditions.push(Condition::is(if cmp == "larger" {
            Test::LargerThan(size)
        } else {
            Test::SmallerThan(size)
        }));
    }
    let mut actions = Vec::new();
    let mut name = None;
    for id in &f.action.add_label_ids {
        actions.push(match id.as_str() {
            "STARRED" => Action::Star,
            "IMPORTANT" => Action::MarkImportant,
            "TRASH" => Action::Trash,
            other => match Category::ALL.iter().find(|c| c.label_id() == other) {
                Some(c) => Action::Category(*c),
                None => {
                    name = name.or_else(|| names.get(other).map(|n| (*n).to_owned()));
                    Action::AddLabel(other.to_owned())
                }
            },
        });
    }
    for id in &f.action.remove_label_ids {
        match id.as_str() {
            "INBOX" => actions.push(Action::SkipInbox),
            "UNREAD" => actions.push(Action::MarkRead),
            "SPAM" => actions.push(Action::NeverSpam),
            "IMPORTANT" => actions.push(Action::NeverImportant),
            _ => {}
        }
    }
    if let Some(to) = &f.action.forward {
        actions.push(Action::Forward(to.clone()));
    }
    Rule {
        conditions,
        actions,
        ..Rule::new(0, &name.unwrap_or_else(|| "Made in Gmail".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use postrinch_rules::{Action, Condition, Test};

    use super::*;
    use crate::google::api::Criteria;

    #[test]
    fn filters_made_elsewhere_read_as_a_line() {
        let mut f = FilterResource {
            id: "f".into(),
            criteria: Criteria {
                from: Some("notifications@github.com".into()),
                ..Criteria::default()
            },
            action: Default::default(),
        };
        f.action.add_label_ids = vec!["Label_5".into()];
        f.action.remove_label_ids = vec!["INBOX".into()];
        let names = HashMap::from([("Label_5", "GitHub")]);
        assert_eq!(
            describe(&f, &names),
            "from:(notifications@github.com) \u{2192} label GitHub, skip the inbox"
        );
        let rule = as_rule(&f, &names);
        assert_eq!(rule.name, "GitHub");
        assert_eq!(
            rule.conditions,
            [Condition::is(Test::FromAddress(
                "notifications@github.com".into()
            ))]
        );
        assert_eq!(
            rule.actions,
            [Action::AddLabel("Label_5".into()), Action::SkipInbox]
        );
        assert!(rule.check().is_ok());
    }
}
