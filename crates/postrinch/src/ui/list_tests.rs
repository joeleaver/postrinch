//! The thread list in a window of its own, off screen: what it builds for
//! a long list, and that it keeps up with the list as it changes.

use std::time::Instant;

use postrinch_commands::{ThreadAction, ThreadPage, ThreadRow};
use postrinch_model::{EmailAddress, ProviderThreadId, ThreadSummary, Timestamp};
use rinch::testing::TestApp;

use super::*;
use crate::appearance::Settings;
use crate::ui::list_window::ROW_HEIGHT;
use crate::ui::{keys, style};

const HOUR: i64 = 3_600_000;

fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

/// Thread `n`, an hour older than thread `n - 1`.
fn thread(n: usize) -> ThreadRow {
    ThreadRow {
        summary: ThreadSummary {
            account: me(),
            id: ProviderThreadId(format!("t{n}")),
            subject: format!("Subject {n}"),
            participants: Vec::new(),
            latest: Timestamp::from_millis(1_700_000_000_000 - n as i64 * HOUR),
            snippet: format!("What thread {n} says"),
            message_count: 1,
            unread_count: n.is_multiple_of(3).into(),
            starred: false,
            has_attachments: false,
            labels: Vec::new(),
            replied_last: None,
        },
        chips: Vec::new(),
        excerpt: None,
        remote: false,
        message: None,
    }
}

fn page(threads: Vec<ThreadRow>, total: usize) -> ThreadPage {
    ThreadPage {
        total,
        offset: 0,
        threads,
    }
}

fn id(n: usize) -> RowId {
    (me(), ProviderThreadId(format!("t{n}")), None)
}

struct Window {
    app: TestApp,
    state: State,
}

/// The list alone in a window 700 pixels tall, with the window's keys.
fn window(count: usize) -> Window {
    let state = State::with(Settings::default());
    state
        .page
        .set(Some(page((0..count).map(thread).collect(), count)));
    let app = TestApp::builder(move |__scope| {
        let root = rsx! {
            div { class: "app", style: "flex-direction: row;",
                style { {style::CSS} {crate::ui::row_menu::CSS} }
                {thread_list(__scope, state)}
            }
        };
        keys::listen(root.clone(), state);
        root
    })
    .size(600, 700)
    .mount();
    let mut window = Window { app, state };
    window.app.settle();
    window
}

impl Window {
    /// Scroll the rows to `top`, as the wheel or the scroll bar does.
    fn scroll_to(&mut self, top: f64) {
        self.rows().set_scroll_top(top);
        self.app.settle();
        let now = self.rows().scroll_top();
        assert!((now - top).abs() < 1.0, "scrolled to {now}, not {top}");
    }

    fn rows(&self) -> NodeHandle {
        self.app.query(".rows").unwrap()
    }

    /// Every element under the list's scroll box.
    fn elements(&self) -> usize {
        fn count(node: &NodeHandle) -> usize {
            node.children().iter().map(|c| 1 + count(c)).sum()
        }
        count(&self.rows())
    }

    /// The subjects of the rows built, in order.
    fn subjects(&self) -> Vec<String> {
        self.app
            .query_all(".row .subject")
            .iter()
            .map(|s| self.app.text(s.clone()))
            .collect()
    }
}

/// Before → after numbers for the pull request: run with
/// `cargo test --release -p postrinch list_scaling_numbers -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn list_scaling_numbers() {
    for count in [100, 2_000] {
        let started = Instant::now();
        let mut w = window(count);
        let built = started.elapsed();
        let elements = w.elements();
        // A reload as after a thread is opened: the same threads, the first
        // one with new mail.
        let mut threads: Vec<ThreadRow> = (0..count).map(thread).collect();
        threads[0].summary.latest = Timestamp::from_millis(1_800_000_000_000);
        let started = Instant::now();
        w.state.page.set(Some(page(threads, count)));
        w.app.settle();
        let reload = started.elapsed();
        println!(
            "{count} threads: {elements} elements under .rows, built in {built:?}, reloaded in {reload:?}"
        );
    }
}

#[test]
fn a_long_list_builds_only_the_rows_near_the_view() {
    let mut w = window(2_000);
    let built = w.app.query_all(".row").len();
    assert!(
        (5..=40).contains(&built),
        "{built} rows built before the list's height is known"
    );
    assert!(w.elements() < 1_500, "{} elements", w.elements());
    // Once its height is known, a screenful and a few either side; as the
    // window grows or shrinks, as many as fill it.
    for (height, most) in [(500, 16), (1_400, 32)] {
        w.app.resize(600, height);
        w.app.settle();
        let view = f64::from(w.app.bounds(".rows").height);
        let built = w.app.query_all(".row").len();
        let fill = (view / ROW_HEIGHT).ceil() as usize;
        assert!(
            (fill..=most).contains(&built),
            "{built} rows built for a view of {view} pixels"
        );
    }
    let rows = w.rows();
    assert!(
        rows.scroll_height() >= 2_000.0 * ROW_HEIGHT,
        "it scrolls as far as every row would: {}",
        rows.scroll_height()
    );
    assert_eq!(w.subjects()[0], "Subject 0");
}

#[test]
fn every_row_is_as_tall_as_the_windowing_counts_on() {
    let mut w = window(0);
    let mut plain = thread(1);
    plain.summary.snippet = String::new();
    let mut chipped = thread(2);
    chipped.chips = vec![postrinch_commands::Chip {
        label: "L".into(),
        name: "Work".into(),
        color: Some("#c33".into()),
        search: "label:Work".into(),
    }];
    let mut found = thread(3);
    found.remote = true;
    found.excerpt = Some(postrinch_commands::Excerpt {
        before: "a ".into(),
        hit: "hit".into(),
        after: " after".into(),
    });
    let mut long = thread(4);
    long.summary.subject = "A very long subject ".repeat(20);
    long.summary.snippet = "A very long snippet ".repeat(20);
    long.summary.message_count = 12;
    long.summary.has_attachments = true;
    w.state
        .page
        .set(Some(page(vec![thread(0), plain, chipped, found, long], 5)));
    w.app.settle();
    let rows = w.app.query_all(".row");
    assert_eq!(rows.len(), 5);
    for row in rows {
        let height = f64::from(w.app.bounds(row.clone()).height);
        assert!(
            (height - ROW_HEIGHT).abs() < 0.5,
            "a row is {height} tall, not {ROW_HEIGHT}"
        );
        // And all it shows fits in that: none of it is cut off.
        assert!(
            row.scroll_height() <= row.client_height() + 0.5,
            "a row's content is {} tall in {}",
            row.scroll_height(),
            row.client_height()
        );
    }
    // Under the pointer, Reply, Reply all and Forward take the date's
    // place without making the row taller.
    w.app.hover(".row");
    w.app.settle();
    let height = f64::from(w.app.bounds(".row").height);
    assert!(
        (height - ROW_HEIGHT).abs() < 0.5,
        "{height} under the pointer"
    );
}

#[test]
fn scrolling_builds_the_rows_scrolled_to_where_they_belong() {
    let mut w = window(2_000);
    let top = 1_000.0 * ROW_HEIGHT;
    w.scroll_to(top);
    let subjects = w.subjects();
    assert!(
        subjects.contains(&"Subject 1000".to_owned()),
        "{subjects:?}"
    );
    assert!(!subjects.contains(&"Subject 0".to_owned()));
    assert!(w.app.query_all(".row").len() <= 40);
    // Row 1000 sits at the top of the view, where the full list has it.
    let view = w.app.bounds(".rows");
    let first = w
        .app
        .query_all(".row")
        .into_iter()
        .find(|r| w.app.text(r.clone()).contains("Subject 1000"))
        .unwrap();
    let y = w.app.bounds(first).y;
    assert!(
        (y - view.y).abs() <= 1.5,
        "row 1000 at {y}, view at {}",
        view.y
    );
}

#[test]
fn the_keys_scroll_the_open_row_into_view() {
    let mut w = window(2_000);
    w.state.select(Some(id(0)));
    w.app.settle();
    for _ in 0..30 {
        w.app.press_key("j");
    }
    w.app.settle();
    assert_eq!(w.state.selected.get(), Some(id(30)));
    let row = w.app.query(".row.chosen").expect("the open row is built");
    let (bounds, view) = (w.app.bounds(row), w.app.bounds(".rows"));
    assert!(
        bounds.y >= view.y && bounds.y + bounds.height <= view.y + view.height + 0.5,
        "the open row {bounds:?} is in view {view:?}"
    );
    // A row far off opened another way is scrolled to as well.
    w.state.select(Some(id(1_500)));
    w.app.settle();
    let row = w.app.query(".row.chosen").expect("row 1500 is built");
    assert!(w.app.text(row).contains("Subject 1500"));
}

#[test]
fn a_write_that_keeps_the_row_to_show_does_not_pull_the_list_back() {
    let mut w = window(2_000);
    let listed: Vec<RowId> = (0..2_000).map(id).collect();
    // Picked with Shift from the first row to the fourth, none open.
    w.state
        .picking
        .rows
        .update(|rows| rows.extend(&listed, Some(&id(0)), 3));
    w.app.settle();
    assert_eq!(w.state.picking.rows.with(|r| r.end().cloned()), Some(id(3)));
    let top = 900.0 * ROW_HEIGHT;
    w.scroll_to(top);
    // A write that leaves the same far end, as a plan acted on does.
    w.state.picking.rows.update(|_| {});
    w.app.settle();
    assert!(
        (w.rows().scroll_top() - top).abs() < 1.0,
        "scrolled back to {}",
        w.rows().scroll_top()
    );
}

#[test]
fn a_reload_keeps_the_scroll_and_the_rows_shown() {
    let mut w = window(2_000);
    let top = 800.0 * ROW_HEIGHT;
    w.scroll_to(top);
    let mut threads: Vec<ThreadRow> = (0..2_000).map(thread).collect();
    threads[0].summary.latest = Timestamp::from_millis(1_800_000_000_000);
    threads[805].summary.subject = "Changed".into();
    w.state.page.set(Some(page(threads, 2_000)));
    w.app.settle();
    assert!((w.rows().scroll_top() - top).abs() < 1.0);
    let subjects = w.subjects();
    assert!(subjects.contains(&"Subject 800".to_owned()), "{subjects:?}");
    assert!(subjects.contains(&"Changed".to_owned()), "{subjects:?}");
}

#[test]
fn show_more_and_the_empty_list_follow_the_rows() {
    let mut w = window(0);
    assert!(w.app.text(".rows").contains("Nothing here."));
    w.state
        .page
        .set(Some(page((0..300).map(thread).collect(), 1_000)));
    w.app.settle();
    assert!(!w.app.text(".rows").contains("Nothing here."));
    let rows = w.rows();
    w.scroll_to(rows.scroll_height() - rows.client_height());
    assert!(w.subjects().contains(&"Subject 299".to_owned()));
    let more = w.app.query(".more").unwrap();
    assert_eq!(w.app.text(more.clone()), "Show more (300 of 1,000)");
    let shown = w.state.shown.get();
    w.app.click_on(more);
    assert_eq!(w.state.shown.get(), shown + crate::state::PAGE);
}

#[test]
fn rows_are_found_by_the_index_as_loaded_and_as_pending_actions_leave_them() {
    let state = State::with(Settings::default());
    state
        .page
        .set(Some(page((0..20_000).map(thread).collect(), 20_000)));
    // Every row of twenty thousand, one by one: a scan per lookup would be
    // two hundred million comparisons, each copying three ids.
    let started = Instant::now();
    for n in 0..20_000 {
        let row = find_row(state, &id(n)).unwrap();
        assert_eq!(row.summary.subject, format!("Subject {n}"));
    }
    assert!(
        started.elapsed().as_secs() < 5,
        "{:?} to find every row",
        started.elapsed()
    );
    assert!(find_row(state, &id(20_000)).is_none());
    assert_eq!(row_ids(state).len(), 20_000);

    // A pending mark-read shows on the row found; a pending trash takes
    // the row out of the list, and the row is still found for what acts
    // on it.
    let change = |number, action| crate::changes::Change {
        number,
        rows: vec![id(1)],
        action,
    };
    state.pending.set(vec![change(1, ThreadAction::MarkRead)]);
    assert_eq!(find_row(state, &id(1)).unwrap().summary.unread_count, 0);
    assert_eq!(row_ids(state).len(), 20_000);
    state
        .pending
        .update(|p| p.push(change(2, ThreadAction::Trash)));
    let ids = row_ids(state);
    assert_eq!(ids.len(), 19_999);
    assert_eq!(&ids[..2], &[id(0), id(2)]);
    assert!(find_row(state, &id(1)).is_some());
}

#[test]
fn while_searching_rows_are_found_in_the_results_and_the_servers_rows() {
    let state = State::with(Settings::default());
    state
        .page
        .set(Some(page((0..10).map(thread).collect(), 10)));
    state.search.set(Some("hit".into()));
    assert!(row_ids(state).is_empty(), "no results yet");
    state.results.set(Some(postrinch_commands::SearchResults {
        query: "hit".into(),
        threads: vec![thread(20), thread(21)],
        more: false,
        remote: None,
    }));
    let mut server = thread(30);
    server.remote = true;
    state.remote.set(Some(crate::remote_search::RemoteSearch {
        query: "hit".into(),
        asked: crate::remote_search::Asked::Gmail,
        status: crate::remote_search::RemoteStatus::Asking { waiting: 0 },
        rows: vec![server],
    }));
    assert_eq!(&*row_ids(state), &[id(20), id(21), id(30)]);
    assert!(find_row(state, &id(30)).unwrap().remote);
    assert!(
        find_row(state, &id(3)).is_none(),
        "the folder is not listed"
    );
    // The servers' rows of an earlier search are not.
    state
        .remote
        .update(|r| r.as_mut().unwrap().query = "old".into());
    assert_eq!(&*row_ids(state), &[id(20), id(21)]);
    // Nor those of an account the search was kept from.
    state
        .remote
        .update(|r| r.as_mut().unwrap().query = "hit".into());
    state
        .search_accounts
        .set(vec![EmailAddress::parse("other@example.org").unwrap()]);
    assert_eq!(&*row_ids(state), &[id(20), id(21)]);
}
