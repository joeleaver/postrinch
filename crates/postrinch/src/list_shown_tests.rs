use postrinch_commands::{
    CommandError, Commands, Grouping, IndexProgress, SearchState, ThreadPage,
};
use postrinch_model::{SavedView, Timestamp};
use postrinch_store::{Store, StoreError};

use super::show;
use crate::recent::{self, ListKey};
use crate::state::State;

fn key(name: &str, query: &str) -> ListKey {
    // Names of their own, so these lists are not the cache tests' lists.
    let made = Timestamp::from_millis(1_000 + name.len() as i64);
    ListKey {
        view: SavedView::new(name, query, made).unwrap(),
        grouping: Grouping::default(),
    }
}

fn page(total: usize) -> ThreadPage {
    ThreadPage {
        total,
        offset: 0,
        threads: Vec::new(),
    }
}

fn building() -> CommandError {
    CommandError::Store(StoreError::SearchNotReady(IndexProgress {
        indexed: 41,
        total: 100,
    }))
}

/// A window with a store whose search is ready, showing `shown`'s rows.
fn window(shown: &ListKey) -> (tempfile::TempDir, Commands, State) {
    let dir = tempfile::tempdir().unwrap();
    let commands = Commands::new(Store::open(dir.path()).unwrap());
    let state = State::new();
    recent::want(shown.clone());
    state.page.set(Some(page(7)));
    (dir, commands, state)
}

fn answer(
    commands: &Commands,
    state: State,
    key: &ListKey,
    page: Result<ThreadPage, CommandError>,
) {
    let loading = state.error.start_unasked("load the list", "");
    show(commands, state, key.clone(), page, loading, 0);
}

#[test]
fn a_list_by_words_waits_in_place_of_its_rows() {
    let _turn = recent::serial();
    let words = key("Waiting invoices", "invoice");
    let (_dir, commands, state) = window(&words);
    answer(&commands, state, &words, Err(building()));
    assert!(state.list_waits.get());
    assert_eq!(state.page.get(), None, "not the rows shown before");
    assert_eq!(state.error.shown(), None, "waiting is not trouble");
}

#[test]
fn a_failed_build_is_said_in_the_same_place() {
    let _turn = recent::serial();
    let words = key("Failed invoices", "invoice");
    let (_dir, commands, state) = window(&words);
    answer(
        &commands,
        state,
        &words,
        Err(CommandError::Store(StoreError::SearchFailed)),
    );
    assert!(state.list_waits.get());
    assert_eq!(state.search_ready.get(), SearchState::Failed);
    assert!(
        crate::search_ready::wait_line(&state.search_ready.get())
            .contains("building its index failed")
    );
    assert_eq!(state.error.shown(), None);
}

#[test]
fn a_late_answer_for_a_list_left_changes_nothing() {
    let _turn = recent::serial();
    let left = key("Left invoices", "invoice");
    let shown = key("Shown inbox", "in:inbox");
    let (_dir, commands, state) = window(&shown);
    // The list left waits for search: the one shown keeps its rows.
    answer(&commands, state, &left, Err(building()));
    assert!(!state.list_waits.get());
    assert_eq!(state.page.get(), Some(page(7)));
    // The list shown waits; the one left answers late, with rows or
    // trouble: the note stays.
    let words = key("Shown invoices", "invoice");
    recent::want(words.clone());
    answer(&commands, state, &words, Err(building()));
    answer(&commands, state, &left, Ok(page(3)));
    answer(
        &commands,
        state,
        &left,
        Err(CommandError::Invalid("bad".into())),
    );
    assert!(state.list_waits.get());
    assert_eq!(state.page.get(), None);
    // Once the list shown loads, its rows replace the note.
    answer(&commands, state, &words, Ok(page(2)));
    assert!(!state.list_waits.get());
    assert_eq!(state.page.get(), Some(page(2)));
}
