use postrinch_model::{EmailAddress, ProviderThreadId, SavedView, Timestamp, ViewCount};
use postrinch_store::{IndexProgress, SearchState, StoreError, ThreadEntry};

use super::{Uncounted, tally};
use crate::CommandError;

fn view(name: &str, query: &str) -> SavedView {
    // Views made at different moments, so each has a key of its own.
    let made = Timestamp::from_millis(name.len() as i64);
    let mut view = SavedView::new(name, query, made).unwrap();
    view.count = ViewCount::All;
    view
}

fn thread(id: &str, unread: bool) -> ThreadEntry {
    ThreadEntry {
        account: EmailAddress::parse("me@example.org").unwrap(),
        thread: ProviderThreadId(id.into()),
        latest: Timestamp::from_millis(1),
        unread,
    }
}

const PROGRESS: IndexProgress = IndexProgress {
    indexed: 41,
    total: 100,
};

#[test]
fn a_view_that_waits_for_search_is_named_and_the_others_counted() {
    let inbox = view("Inbox", "in:inbox");
    let words = view("Invoices", "invoice");
    let starred = view("Starred mail", "is:starred");
    let counts = tally(&[inbox.clone(), words.clone(), starred.clone()], |v| {
        if v.key == words.key {
            return Err(StoreError::SearchNotReady(PROGRESS).into());
        }
        Ok(vec![thread("a", true), thread("b", false)])
    })
    .unwrap();
    let counted: Vec<&str> = counts.tallies.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(counted, [inbox.key.as_str(), starred.key.as_str()]);
    assert_eq!((counts.tallies[0].all, counts.tallies[0].unread), (2, 1));
    let uncounted = counts.uncounted.unwrap();
    assert_eq!(
        uncounted,
        Uncounted {
            views: vec![words.key],
            search: SearchState::Building(PROGRESS),
        }
    );
    assert_eq!(
        uncounted.reason(),
        "search is getting ready (41% indexed); try again in a moment"
    );
}

#[test]
fn a_failed_build_leaves_views_out_and_says_so() {
    let words = view("Invoices", "invoice");
    let counts = tally(std::slice::from_ref(&words), |_| {
        Err(StoreError::SearchFailed.into())
    })
    .unwrap();
    assert!(counts.tallies.is_empty());
    let uncounted = counts.uncounted.unwrap();
    assert_eq!(uncounted.search, SearchState::Failed);
    assert!(uncounted.reason().contains("building its index failed"));
}

#[test]
fn every_view_counted_names_none_and_other_failures_still_fail() {
    let inbox = view("Inbox", "in:inbox");
    let counts = tally(std::slice::from_ref(&inbox), |_| Ok(Vec::new())).unwrap();
    assert_eq!(counts.uncounted, None);
    assert_eq!(counts.tallies.len(), 1);
    let failed = tally(std::slice::from_ref(&inbox), |_| {
        Err(CommandError::Invalid("bad search".into()))
    });
    assert!(matches!(failed, Err(CommandError::Invalid(_))));
}
