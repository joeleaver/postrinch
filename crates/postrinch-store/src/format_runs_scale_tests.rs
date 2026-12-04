//! The step from format 8 on a store of a real size, measured by hand. Not
//! run with the others: they build a store and leave it where they are told.
//!
//! ```text
//! export POSTRINCH_SCALE_STORE=/some/scratch/dir
//! cargo test --release -p postrinch-store scale_store_build -- --ignored
//! cp -r $POSTRINCH_SCALE_STORE $POSTRINCH_SCALE_STORE.8   # kept at format 8
//! # Opened twice, timed: the first opening does the step, the second not;
//! # the step's CPU time is the difference. Copy .8 back to do it again.
//! /usr/bin/time -f "%U user" cargo test --release -p postrinch-store \
//!     scale_store_open -- --ignored
//! ```

use std::path::PathBuf;

use super::runs::{ADA, message, place, read};
use crate::{PlaceCursors, PlaceKind, Store};

/// Places, and messages in each.
const PLACES: usize = 400;
const MESSAGES: usize = 100;

fn root() -> PathBuf {
    std::env::var_os("POSTRINCH_SCALE_STORE")
        .expect("POSTRINCH_SCALE_STORE names where the store is")
        .into()
}

/// A format 8 store at `POSTRINCH_SCALE_STORE`: 400 places, a fifth of
/// them conversations, with 100 messages each. Nine places in ten have a
/// run on their host's side, and so do those conversations on the side of
/// what was sent (a channel has none).
#[test]
#[ignore = "builds a large store, for measuring by hand"]
fn scale_store_build() {
    let root = root();
    assert!(
        !root.join("db").exists(),
        "{} holds a store",
        root.display()
    );
    let store = Store::open(&root).unwrap();
    for p in 0..PLACES {
        let kind = if p % 5 == 0 {
            PlaceKind::Conversation
        } else {
            PlaceKind::Channel
        };
        let id = format!("https://groups.example/api/groups/g{}/c{p}", p / 20);
        let ids: Vec<(i64, String)> = (0..MESSAGES)
            .map(|m| {
                (
                    1_700_000_000 + (p * MESSAGES + m) as i64,
                    format!("{id}/m{m}"),
                )
            })
            .collect();
        let marks: Vec<(i64, &str)> = ids.iter().rev().map(|(at, id)| (*at, &**id)).collect();
        let run = || read(&marks, Some("older"));
        let mut cursors = PlaceCursors::default();
        if p % 10 != 0 {
            *cursors.side_mut(false) = run();
        }
        if kind == PlaceKind::Conversation && p % 10 != 0 {
            *cursors.side_mut(true) = run();
        }
        store.put_social_place(&place(&id, kind, cursors)).unwrap();
        for (at, mid) in &ids {
            let mut message = message(&id, mid, *at);
            message.message["content"]["text"] = "words of a message ".repeat(20).into();
            store.put_social_message(&message, mid).unwrap();
        }
    }
    super::super::record_format(&store, 8).unwrap();
    tell_runs(&store);
}

/// Open the store at `POSTRINCH_SCALE_STORE`, upgrading it if it is older.
#[test]
#[ignore = "opens a store built by scale_store_build, for measuring by hand"]
fn scale_store_open() {
    let started = std::time::Instant::now();
    let store = Store::open(root()).unwrap();
    eprintln!("opened in {:?}", started.elapsed());
    tell_runs(&store);
}

/// Say how many places the store has, and how many sides with a run.
fn tell_runs(store: &Store) {
    let places = store.social_places(ADA).unwrap();
    let runs = places
        .iter()
        .flat_map(|p| [p.cursors.side(false), p.cursors.side(true)])
        .filter(|s| s.run().is_some())
        .count();
    eprintln!("{} places, {runs} sides with a run", places.len());
}
