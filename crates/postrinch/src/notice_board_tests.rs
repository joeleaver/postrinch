//! How long each kind of notice stands, and whose success takes it down.

use super::*;

/// What `board` shows, with "!" before trouble.
fn shown(board: NoticeBoard) -> String {
    board.shown().map_or(String::new(), |n| {
        format!("{}{}", if n.trouble { "!" } else { "" }, n.text)
    })
}

#[test]
fn an_error_goes_when_the_same_action_succeeds() {
    let board = NoticeBoard::new();
    board.start("join", "group a").failed("refused");
    assert_eq!(shown(board), "!refused");
    // Trying again takes nothing away: it has not succeeded yet.
    let again = board.start("join", "group a");
    assert_eq!(shown(board), "!refused");
    again.done();
    assert_eq!(shown(board), "");
}

#[test]
fn a_success_clears_no_other_object_and_no_other_action() {
    let board = NoticeBoard::new();
    board.start("join", "group a").failed("refused");
    board.start("join", "group b").done();
    board.start("leave", "group a").done();
    assert_eq!(shown(board), "!refused");
}

#[test]
fn two_errors_stand_until_each_ones_action_succeeds() {
    let board = NoticeBoard::new();
    board.start("join", "a").failed("a refused");
    board.start("send", "b").failed("b refused");
    assert_eq!(shown(board), "!b refused");
    board.start("send", "b").done();
    assert_eq!(shown(board), "!a refused", "it shows again");
    board.start("join", "a").done();
    assert_eq!(shown(board), "");

    board.start("join", "a").failed("a refused");
    board.start("send", "b").failed("b refused");
    board.start("join", "a").done();
    assert_eq!(shown(board), "!b refused");
}

#[test]
fn failing_again_replaces_its_own_error_and_shows_first() {
    let board = NoticeBoard::new();
    board.start("join", "a").failed("once");
    board.start("send", "b").failed("b refused");
    board.start("join", "a").failed("twice");
    assert_eq!(shown(board), "!twice");
    board.start("join", "a").done();
    assert_eq!(shown(board), "!b refused", "nothing of the first is left");
    board.start("send", "b").done();
    assert_eq!(shown(board), "");
}

#[test]
fn an_older_failure_is_not_told_after_a_newer_answer() {
    let board = NoticeBoard::new();
    let (older, newer) = (board.start("join", "a"), board.start("join", "a"));
    newer.done();
    older.failed("late");
    assert_eq!(shown(board), "", "after a success");

    let (older, newer) = (board.start("join", "a"), board.start("join", "a"));
    newer.failed("newer");
    older.failed("late");
    assert_eq!(shown(board), "!newer", "after a failure");
}

#[test]
fn an_older_success_leaves_a_newer_error() {
    let board = NoticeBoard::new();
    let (older, newer) = (board.start("answer", "a"), board.start("answer", "a"));
    newer.failed("declining failed");
    older.done();
    assert_eq!(shown(board), "!declining failed");
}

#[test]
fn an_attempt_ending_late_on_another_object_is_told() {
    let board = NoticeBoard::new();
    let a = board.start("join", "a");
    board.start("join", "b").done();
    a.failed("a refused");
    assert_eq!(shown(board), "!a refused");
}

#[test]
fn an_attempt_dropped_without_an_outcome_changes_nothing() {
    let board = NoticeBoard::new();
    board.start("join", "a").failed("refused");
    drop(board.start("join", "a"));
    assert_eq!(shown(board), "!refused");
}

#[test]
fn what_a_success_said_goes_with_the_next_notice_or_action() {
    let board = NoticeBoard::new();
    board.start("sign in", "a").said("a is signed in");
    assert_eq!(shown(board), "a is signed in");
    board.start_unasked("read", "folders").done();
    assert_eq!(shown(board), "a is signed in", "a load is not the person's");
    let next = board.start("remove", "b");
    assert_eq!(shown(board), "");
    drop(next);

    board.start("sign in", "a").said("a is signed in");
    board.start_unasked("read", "folders").failed("unread");
    board.start_unasked("read", "folders").done();
    assert_eq!(shown(board), "", "it does not come back");

    board.start("sign in", "a").said("a is signed in");
    board.drop_said();
    assert_eq!(shown(board), "");
}

#[test]
fn a_success_said_over_an_error_leaves_it_standing() {
    let board = NoticeBoard::new();
    board.start("sign in", "a").failed("a refused");
    board.start("sign in", "b").said("b is signed in");
    assert_eq!(shown(board), "b is signed in");
    board.drop_said();
    assert_eq!(shown(board), "!a refused");
}

#[test]
fn what_is_under_way_goes_when_it_ends() {
    let board = NoticeBoard::new();
    let start = || {
        let mut attempt = board.start("sign in", "a");
        attempt.under_way("finish in your browser");
        assert_eq!(shown(board), "finish in your browser");
        attempt
    };
    start().failed("refused");
    assert_eq!(shown(board), "!refused");
    drop(start());
    assert_eq!(shown(board), "!refused", "it stopped without an answer");
    start().said("a is signed in");
    assert_eq!(shown(board), "a is signed in");
    start().done();
    assert_eq!(shown(board), "");
}

#[test]
fn what_is_under_way_outlasts_another_actions_notices() {
    let board = NoticeBoard::new();
    let mut browser = board.start("sign in", "a");
    browser.under_way("finish in your browser");
    board.start("sign in", "b").said("b is signed in");
    board.drop_said();
    assert_eq!(shown(board), "finish in your browser");
    browser.done();
    assert_eq!(shown(board), "");
}

#[test]
fn an_overtaken_attempt_takes_down_what_it_said_under_way() {
    let board = NoticeBoard::new();
    let mut older = board.start("sign in", "a");
    let newer = board.start("sign in", "a");
    newer.done();
    older.under_way("finish in your browser");
    older.failed("late");
    assert_eq!(shown(board), "");
}

#[test]
fn an_action_on_several_objects_stands_until_each_is_done() {
    let board = NoticeBoard::new();
    let both = || ["a".into(), "b".into()];
    board
        .start_each_unasked("archive", both())
        .failed("not archived");
    board.start("archive", "a").done();
    assert_eq!(shown(board), "!not archived");
    board.start("archive", "b").done();
    assert_eq!(shown(board), "");

    board.start("archive", "a").failed("not archived");
    board.start_each_unasked("archive", both()).done();
    assert_eq!(shown(board), "");
}

#[test]
fn a_result_ends_its_attempt() {
    let board = NoticeBoard::new();
    let failed: Result<u8, String> = Err("no".into());
    assert_eq!(board.start_unasked("load", "x").ended(failed), None);
    assert_eq!(shown(board), "!no");
    let loaded: Result<u8, String> = Ok(1);
    assert_eq!(board.start_unasked("load", "x").ended(loaded), Some(1));
    assert_eq!(shown(board), "");
}

#[test]
fn two_boards_keep_their_own() {
    let (one, other) = (NoticeBoard::new(), NoticeBoard::new());
    one.start("join", "a").failed("refused");
    other.start("join", "a").done();
    assert_eq!(shown(one), "!refused");
}

/// Attempts are numbered where they start, so one ending on a thread of
/// its own keeps its place. Its end reaches the board by the window's
/// thread, which a test drains.
#[test]
fn an_attempt_may_end_on_another_thread() {
    rinch::core::reactive::mark_host_thread();
    let board = NoticeBoard::new();
    let older = board.start("load", "x");
    let newer = board.start("load", "x");
    std::thread::spawn(move || newer.failed("unread"))
        .join()
        .unwrap();
    rinch::core::reactive::drain_main_callbacks();
    assert_eq!(shown(board), "!unread");
    std::thread::spawn(move || older.done()).join().unwrap();
    rinch::core::reactive::drain_main_callbacks();
    assert_eq!(shown(board), "!unread");
    let again = board.start("load", "x");
    std::thread::spawn(move || again.done()).join().unwrap();
    rinch::core::reactive::drain_main_callbacks();
    assert_eq!(shown(board), "");
}

#[test]
fn a_success_is_remembered_only_while_an_earlier_attempt_may_end() {
    let mut ledger = Ledger::default();
    let board = NoticeBoard::new();
    let older = board.start("join", "a");
    let about = |name: &str| {
        vec![About {
            subject: ("join", name.to_owned()),
            of: Vec::new(),
        }]
    };
    ledger.succeeded(older.number + 1, about("a"), None);
    assert_eq!(ledger.succeeded.len(), 1);
    ledger.failed(older.number, about("a"), "late".into());
    assert_eq!(ledger.shown(), None);
    // Other tests' attempts are live too: the oldest there can be.
    ledger.succeeded(0, about("b"), None);
    assert!(!ledger.succeeded.contains_key(&("join", "b".to_owned())));
}

/// `name`, going with the account `of`.
fn of(name: &str, of: &str) -> Object {
    Object::new(name).of(Thing::Account(of.into()))
}

#[test]
fn an_error_goes_with_the_thing_it_is_about() {
    let board = NoticeBoard::new();
    board.start("join", of("a", "ada")).failed("a refused");
    board.start("join", of("b", "bob")).failed("b refused");
    board.gone(Thing::Account("bob".into()));
    assert_eq!(shown(board), "!a refused");
    board.gone(Thing::Account("ada".into()));
    assert_eq!(shown(board), "");
    // There again, it is told of again.
    board.start("join", of("a", "ada")).failed("again");
    assert_eq!(shown(board), "!again");
}

#[test]
fn an_error_on_several_things_stands_for_those_still_here() {
    let board = NoticeBoard::new();
    let file = || board.start_each_unasked("file", [of("a", "ada"), of("b", "bob")]);
    file().failed("not filed");
    board.gone(Thing::Account("ada".into()));
    assert_eq!(shown(board), "!not filed");
    board.start("file", of("b", "bob")).done();
    assert_eq!(shown(board), "");
}

#[test]
fn an_attempt_started_before_its_thing_was_gone_tells_no_failure() {
    let board = NoticeBoard::new();
    let left = board.start_unasked("open", of("a", "ada"));
    let mut asking = board.start("sign in", of("a", "ada"));
    asking.under_way("go to your browser");
    board.gone(Thing::Account("ada".into()));
    assert_eq!(shown(board), "", "nothing is asked for what is gone");
    let back = board.start_unasked("open", of("a", "ada"));
    left.failed("late");
    asking.failed("late");
    assert_eq!(shown(board), "");
    back.failed("opening it again failed");
    assert_eq!(shown(board), "!opening it again failed");
}

#[test]
fn a_caveat_goes_when_the_person_starts_something() {
    let board = NoticeBoard::new();
    board.start("remove", "a").done_but("removed, but");
    assert_eq!(shown(board), "!removed, but");
    let loading = board.start_unasked("load", "");
    assert_eq!(shown(board), "!removed, but", "not for a load");
    loading.done();
    board.start("sync", "").done();
    assert_eq!(shown(board), "");
}

#[test]
fn a_caveat_outlives_the_removal_it_is_about() {
    for gone_first in [false, true] {
        let board = NoticeBoard::new();
        board.start("sign in", of("a", "ada")).failed("refused");
        let removal = board.start("remove", of("a", "ada"));
        if gone_first {
            board.gone(Thing::Account("ada".into()));
            removal.done_but("removed, but");
        } else {
            removal.done_but("removed, but");
            board.gone(Thing::Account("ada".into()));
        }
        assert_eq!(shown(board), "!removed, but");
        board.drop_said();
        assert_eq!(shown(board), "", "the error went with the account");
    }
}

#[test]
fn a_caveat_shows_again_once_what_covered_it_goes() {
    let board = NoticeBoard::new();
    board.start("remove", "a").done_but("removed, but");
    board.start_unasked("sync", "b").failed("offline");
    assert_eq!(shown(board), "!offline");
    // The person acts on what is shown: the caveat is still to come back.
    board.drop_said();
    board.start_unasked("sync", "b").done();
    assert_eq!(shown(board), "!removed, but");
    board.drop_said();
    assert_eq!(shown(board), "");
}

#[test]
fn words_over_a_caveat_give_it_back_to_the_next_start_and_once() {
    let board = NoticeBoard::new();
    let adding = board.start("add", "b");
    board.start("remove", "a").done_but("removed, but");
    adding.said("b was added");
    assert_eq!(shown(board), "b was added");
    let syncing = board.start("sync", "");
    assert_eq!(shown(board), "!removed, but");
    syncing.said("synced");
    board.drop_said();
    assert_eq!(shown(board), "", "it had come back already");
}
