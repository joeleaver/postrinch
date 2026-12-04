//! How long a long stream takes to load: `cargo test --release -p postrinch
//! long_stream_load_time -- --ignored --nocapture`. Not run by default: a
//! time is a measure to read, not a check to pass on a shared runner.

use std::time::{Duration, Instant};

use super::*;
use crate::social_stream_older::Wants;
use crate::social_test_world::{ADA, GENERAL, World, message, world};

const BOB: &str = "bob@far.example";

/// A view of #general holding `count` messages, a reply to every tenth.
fn long_stream(count: usize) -> (World, String) {
    let w = world();
    for at in 0..count {
        let id = format!("m{at}");
        w.put_in(GENERAL, &id, BOB, at as i64);
        if at % 10 == 0 {
            let mut reply = message(GENERAL, &format!("r{at}"), ADA, at as i64);
            reply.parent = Some(id);
            w.store.put_social_message(&reply, "hi").unwrap();
        }
    }
    let view = w.view();
    (w, view)
}

fn ask(view: &str, limit: usize) -> StreamAsk {
    StreamAsk {
        view: view.to_owned(),
        tab: None,
        limit,
        thread: None,
        keep: None,
        older: Wants::default(),
        reaches: None,
        apart: Vec::new(),
        list: false,
        replies: Default::default(),
    }
}

fn timed(w: &World, ask: &StreamAsk) -> Duration {
    let started = Instant::now();
    load(&w.commands, ask, |_| Vec::new())
        .unwrap()
        .expect("loaded");
    started.elapsed()
}

#[test]
#[ignore = "a measure, run by hand in a release build"]
fn long_stream_load_time() {
    for count in [500usize, 2000, 10_000] {
        let (w, view) = long_stream(count);
        // The first load after the store opens reads the place's order.
        let first = timed(&w, &ask(&view, PAGE));
        println!("{count} messages, first load: {first:?}");
        for limit in [PAGE, 4 * PAGE] {
            let runs = 20;
            let took: Duration = (0..runs).map(|_| timed(&w, &ask(&view, limit))).sum();
            println!(
                "{count} messages, limit {limit}: {:?} per load",
                took / runs
            );
        }
    }
}
