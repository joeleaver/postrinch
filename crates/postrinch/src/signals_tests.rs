use std::cell::RefCell;
use std::sync::mpsc::channel;
use std::time::Duration;

use signal_hook::consts::{SIGINT, SIGTERM, SIGUSR1};

use super::*;

#[test]
fn the_first_signal_quits_and_later_ones_end_at_once() {
    let quits = RefCell::new(0);
    let again = RefCell::new(Vec::new());
    on_each(
        [SIGTERM, SIGINT, SIGTERM],
        || *quits.borrow_mut() += 1,
        |signal| again.borrow_mut().push(signal),
    );
    assert_eq!(*quits.borrow(), 1);
    assert_eq!(*again.borrow(), [SIGINT, SIGTERM]);
}

#[test]
fn no_signal_no_quit() {
    let quits = RefCell::new(0);
    on_each([], || *quits.borrow_mut() += 1, |_| panic!("nothing came"));
    assert_eq!(*quits.borrow(), 0);
}

#[test]
fn signals_are_named_in_the_log() {
    assert_eq!(name(SIGTERM), "SIGTERM");
    assert_eq!(name(SIGINT), "SIGINT");
    assert_eq!(name(SIGUSR1), format!("signal {SIGUSR1}"));
}

/// A real signal reaches the watching thread, which quits. SIGUSR1 stands
/// in for SIGTERM: the test process's own SIGTERM is left alone, and only
/// one signal is sent, as a second would end the test process by default.
#[test]
fn a_real_signal_quits_from_the_watching_thread() {
    let (quit, quitted) = channel();
    watch_signals([SIGUSR1], move || quit.send(()).unwrap()).unwrap();
    signal_hook::low_level::raise(SIGUSR1).unwrap();
    quitted
        .recv_timeout(Duration::from_secs(10))
        .expect("the watching thread quits");
}
