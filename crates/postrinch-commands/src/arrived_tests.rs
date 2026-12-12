use postrinch_model::{
    Account, EmailAddress, Flags, Label, LabelKind, Mailbox, Message, MessageHeaders, Provider,
    ProviderMessageId, ProviderThreadId, SystemLabel, Timestamp,
};
use postrinch_store::{IndexProgress, Store, StoreError};

use super::Watched;
use crate::{CommandError, Commands};

fn address(s: &str) -> EmailAddress {
    EmailAddress::parse(s).unwrap()
}

fn message(me: &EmailAddress, thread: &str, at: i64, labels: &[&str]) -> Message {
    Message {
        account: me.clone(),
        id: ProviderMessageId(format!("{thread}-{at}")),
        thread: ProviderThreadId(thread.into()),
        headers: MessageHeaders {
            subject: Some(format!("About {thread}")),
            from: vec![Mailbox::new(None, address("ann@example.org"))],
            to: vec![Mailbox::new(None, me.clone())],
            ..Default::default()
        },
        received: Timestamp::from_millis(at),
        labels: labels.iter().map(|l| l.to_string()).collect(),
        flags: Flags {
            unread: true,
            starred: false,
        },
        snippet: String::new(),
        body_text: String::new(),
        downloaded: true,
        attachments: Vec::new(),
        size: 0,
    }
}

/// Unread mail come in: dinner in the inbox, and an invoice only a
/// search by words finds.
fn setup() -> (tempfile::TempDir, Commands) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let me = address("me@example.org");
    store
        .put_account(&Account::new(me.clone(), Provider::Google))
        .unwrap();
    let inbox = LabelKind::System(SystemLabel::Inbox);
    store
        .put_label(&me, &Label::new("INBOX", "INBOX", inbox))
        .unwrap();
    store
        .put_message(&message(&me, "dinner", 300, &["INBOX"]), None)
        .unwrap();
    store
        .put_message(&message(&me, "invoice", 400, &[]), None)
        .unwrap();
    (dir, Commands::new(store))
}

fn watched(name: &str, query: &str) -> Watched {
    Watched {
        name: name.into(),
        query: query.into(),
        accounts: Vec::new(),
    }
}

fn subjects(arrived: &[super::Arrived]) -> Vec<(&str, &str)> {
    arrived
        .iter()
        .map(|a| (a.view.as_str(), a.subject.as_str()))
        .collect()
}

#[test]
fn a_view_waiting_for_search_is_left_out_and_told_once_ready() {
    let (_dir, commands) = setup();
    let views = [watched("Inbox", "in:inbox"), watched("Invoices", "invoice")];
    let since = Timestamp::from_millis(0);
    let not_ready = |unavailable: StoreError| {
        let progress_or_failed = std::cell::Cell::new(Some(unavailable));
        commands
            .arrived_from(&views, false, 20, |view| {
                if view.name == "Invoices" {
                    let e = progress_or_failed.take().unwrap();
                    return Err(CommandError::Store(e));
                }
                let query = crate::query_or::Either::parse(
                    &format!("({}) is:unread", view.query),
                    crate::views::now(),
                )?;
                commands.found_since(&query, since, &view.accounts)
            })
            .unwrap()
    };
    let progress = IndexProgress {
        indexed: 41,
        total: 100,
    };
    // The inbox is still told while the index builds, or after it failed.
    let building = not_ready(StoreError::SearchNotReady(progress));
    assert_eq!(subjects(&building), [("Inbox", "About dinner")]);
    let failed = not_ready(StoreError::SearchFailed);
    assert_eq!(subjects(&failed), [("Inbox", "About dinner")]);
    // Once ready, asked again from the same moment, the invoice is found.
    let ready = commands.arrived(&views, since, false, 20).unwrap();
    assert_eq!(
        subjects(&ready),
        [("Invoices", "About invoice"), ("Inbox", "About dinner")]
    );
}

#[test]
fn another_failure_still_fails() {
    let (_dir, commands) = setup();
    let views = [watched("Inbox", "in:inbox")];
    let failed = commands.arrived_from(&views, false, 20, |_| {
        Err(CommandError::Invalid("bad search".into()))
    });
    assert!(matches!(failed, Err(CommandError::Invalid(_))));
}
