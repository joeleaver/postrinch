use postrinch_model::{EmailAddress, ProviderThreadId, Timestamp};

use super::*;

fn row(id: &str) -> RowId {
    let me = EmailAddress::parse("me@example.org").unwrap();
    (me, ProviderThreadId(id.into()), None)
}

/// How a row looked before an action.
fn was(id: &str, unread: bool, starred: bool, labels: &[&str]) -> (RowId, ThreadSummary) {
    let (account, thread, _) = row(id);
    let summary = ThreadSummary {
        account,
        id: thread,
        subject: String::new(),
        participants: Vec::new(),
        latest: Timestamp::from_millis(0),
        snippet: String::new(),
        message_count: 1,
        unread_count: usize::from(unread),
        starred,
        has_attachments: false,
        labels: labels.iter().map(|l| (*l).to_owned()).collect(),
        replied_last: None,
    };
    (row(id), summary)
}

#[test]
fn marking_read_shows_taken_back_only_on_the_rows_that_were_unread() {
    let before: HashMap<RowId, ThreadSummary> = [
        was("a", true, false, &[]),
        was("b", false, false, &[]),
        was("c", true, false, &[]),
    ]
    .into_iter()
    .collect();
    let back = way_back(
        &ThreadAction::MarkRead,
        &[row("a"), row("b"), row("c")],
        &before,
    );
    assert_eq!(
        back,
        vec![(vec![row("a"), row("c")], ThreadAction::MarkUnread)]
    );
}

#[test]
fn a_label_is_taken_back_only_where_it_was_given() {
    let before: HashMap<RowId, ThreadSummary> =
        [was("a", false, false, &["L"]), was("b", false, false, &[])]
            .into_iter()
            .collect();
    let back = way_back(
        &ThreadAction::AddLabel("L".into()),
        &[row("a"), row("b")],
        &before,
    );
    assert_eq!(
        back,
        vec![(vec![row("b")], ThreadAction::RemoveLabel("L".into()))]
    );
}

#[test]
fn starring_groups_the_rows_by_how_each_goes_back() {
    let before: HashMap<RowId, ThreadSummary> =
        [was("a", false, true, &[]), was("b", false, false, &[])]
            .into_iter()
            .collect();
    assert_eq!(
        way_back(&ThreadAction::Star, &[row("a"), row("b")], &before),
        vec![(vec![row("b")], ThreadAction::Unstar)]
    );
}

#[test]
fn filing_is_always_taken_back() {
    let before = HashMap::new();
    assert_eq!(
        way_back(&ThreadAction::Archive, &[row("a"), row("b")], &before),
        vec![(vec![row("a"), row("b")], ThreadAction::MoveToInbox)]
    );
    assert_eq!(
        way_back(&ThreadAction::Trash, &[row("a")], &before),
        vec![(vec![row("a")], ThreadAction::Untrash)]
    );
}

#[test]
fn a_row_not_seen_before_shows_no_flag_taken_back() {
    let before = HashMap::new();
    assert!(way_back(&ThreadAction::MarkRead, &[row("a")], &before).is_empty());
}

#[test]
fn the_pane_says_what_was_done() {
    assert_eq!(
        said(&ThreadAction::Archive, 12, false, None),
        "Archived 12 conversations."
    );
    assert_eq!(
        said(
            &ThreadAction::AddLabel("L".into()),
            3,
            false,
            Some("Receipts")
        ),
        "Moved 3 conversations to Receipts."
    );
    assert_eq!(
        said(&ThreadAction::Trash, 2, true, None),
        "Moved 2 messages to the trash."
    );
}
