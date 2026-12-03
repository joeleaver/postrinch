use postrinch_model::{EmailAddress, ProviderMessageId, ProviderThreadId, Timestamp};

use super::*;

fn with(labels: &[&str]) -> ThreadSummary {
    ThreadSummary {
        account: EmailAddress::parse("me@example.org").unwrap(),
        id: ProviderThreadId("t".into()),
        subject: String::new(),
        participants: Vec::new(),
        latest: Timestamp::from_millis(0),
        snippet: String::new(),
        message_count: 1,
        unread_count: 0,
        starred: false,
        has_attachments: false,
        labels: labels.iter().map(|l| (*l).to_owned()).collect(),
        replied_last: None,
    }
}

#[test]
fn a_label_is_ticked_on_all_half_ticked_on_some() {
    let three = [with(&["L"]), with(&["L", "M"]), with(&[])];
    assert_eq!(tick(&three, "L"), Tick::Some);
    assert_eq!(tick(&three[..2], "L"), Tick::All);
    assert_eq!(tick(&three, "N"), Tick::None);
}

#[test]
fn a_click_gives_the_label_unless_all_have_it() {
    assert_eq!(
        label_action(Tick::None, "L"),
        ThreadAction::AddLabel("L".into())
    );
    assert_eq!(
        label_action(Tick::Some, "L"),
        ThreadAction::AddLabel("L".into())
    );
    assert_eq!(
        label_action(Tick::All, "L"),
        ThreadAction::RemoveLabel("L".into())
    );
}

#[test]
fn the_foot_says_what_the_labels_apply_to() {
    let me = EmailAddress::parse("me@example.org").unwrap();
    let thread = |id: &str| (me.clone(), ProviderThreadId(id.into()), None);
    let message = |id: &str| {
        (
            me.clone(),
            ProviderThreadId("t".into()),
            Some(ProviderMessageId(id.into())),
        )
    };
    assert_eq!(
        applies(&[thread("a")]),
        "Applies to the whole conversation."
    );
    assert_eq!(
        applies(&[thread("a"), thread("b")]),
        "Applies to all 2 conversations."
    );
    assert_eq!(applies(&[message("m")]), "Applies to this message.");
}
