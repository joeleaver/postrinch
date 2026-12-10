use postrinch_ofscp::ofscp_core::wire::CallState::{Active, Ringing};

use super::*;

/// A read that failed.
const FAILED: Result<Option<CallState>, &str> = Err("unreachable");

#[test]
fn a_call_at_one_home_is_joined_there() {
    for me_lower in [false, true] {
        assert_eq!(
            home_of::<&str>(Ok(Some(Ringing)), Ok(None), me_lower),
            Ok(Home::Theirs)
        );
        assert_eq!(
            home_of::<&str>(Ok(None), Ok(Some(Active)), me_lower),
            Ok(Home::Own)
        );
    }
}

#[test]
fn no_call_rings_them_at_theirs() {
    assert_eq!(home_of::<&str>(Ok(None), Ok(None), true), Ok(Home::Theirs));
}

#[test]
fn a_home_that_fails_gives_way_to_the_one_with_the_call() {
    assert_eq!(home_of(FAILED, Ok(Some(Ringing)), false), Ok(Home::Own));
    assert_eq!(home_of(Ok(Some(Active)), FAILED, true), Ok(Home::Theirs));
}

#[test]
fn a_home_that_fails_with_no_call_at_the_other_fails() {
    assert_eq!(home_of(FAILED, Ok(None), true), Err("unreachable"));
    assert_eq!(home_of(Ok(None), FAILED, true), Err("unreachable"));
    assert_eq!(home_of(FAILED, FAILED, true), Err("unreachable"));
}

#[test]
fn the_active_call_wins_over_a_ring() {
    for me_lower in [false, true] {
        assert_eq!(
            home_of::<&str>(Ok(Some(Active)), Ok(Some(Ringing)), me_lower),
            Ok(Home::Theirs)
        );
        assert_eq!(
            home_of::<&str>(Ok(Some(Ringing)), Ok(Some(Active)), me_lower),
            Ok(Home::Own)
        );
    }
}

#[test]
fn both_ringing_is_settled_by_glare() {
    // The lower ref cancels its own call (at their home) and answers the
    // other's, at its own; the higher keeps its own (§9.7 *Glare*).
    assert_eq!(
        home_of::<&str>(Ok(Some(Ringing)), Ok(Some(Ringing)), true),
        Ok(Home::Own)
    );
    assert_eq!(
        home_of::<&str>(Ok(Some(Ringing)), Ok(Some(Ringing)), false),
        Ok(Home::Theirs)
    );
}
