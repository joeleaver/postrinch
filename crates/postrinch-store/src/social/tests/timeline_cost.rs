//! What holding a place's timeline costs and saves, to size `HELD`
//! (social/timeline.rs): `cargo test --release -p postrinch-store
//! timeline_hold_cost -- --ignored --nocapture`, with `TMPDIR` on a tmpfs
//! (`/dev/shm/...`) so that building the place is not waiting on the disk.
//! Not run by default: a time is a measure to read, not a check to pass on
//! a shared runner.

use std::time::{Duration, Instant};

use super::*;
use crate::social::scoped;

#[test]
#[ignore = "a measure, run by hand in a release build"]
fn timeline_hold_cost() {
    for count in [100usize, 1000, 10_000] {
        let (dir, store) = ada_with_general();
        for at in 0..count {
            let mut m = message(ADA, GENERAL, &format!("m{at}"), at as i64);
            // A reply to every tenth, and every message unread.
            if at % 10 == 5 {
                m.parent = Some(format!("m{}", at - 5));
            }
            store.put_social_message(&m, "hi").unwrap();
        }
        drop(store);
        // Opened afresh: nothing is held.
        let store = Store::open(dir.path()).unwrap();
        let started = Instant::now();
        let timeline = store.timeline(&scoped(ADA, GENERAL), false).unwrap();
        let read = started.elapsed();
        let runs = 100;
        let started = Instant::now();
        for _ in 0..runs {
            store.social_unread(ADA, GENERAL).unwrap();
        }
        let held: Duration = started.elapsed() / runs;
        let bytes = timeline.heap_bytes();
        println!(
            "{count} messages, all unread: read {read:?}, held {held:?}, {bytes} bytes ({} a message)",
            bytes / count
        );
    }
}
