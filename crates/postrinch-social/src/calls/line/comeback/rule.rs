//! The rule a comeback applies (§9.3 *Reconnecting*, *One call at a
//! time*): pure, so each case is tested without a socket.
//!
//! The line comes back only to the participation it held: the call `call`,
//! its session `session` there, of the user `user`. It reads the call at
//! its target just before joining ([`before`]), and checks what the join
//! came to ([`after`]).

use postrinch_ofscp::ofscp_core::wire::{Call, CallSession, SessionId};
use postrinch_ofscp::ofscp_core::{Actor, LocalId};

use crate::calls::model::NotBack;

/// The participation the line held when its connection dropped.
pub(super) struct Held<'a> {
    pub call: &'a LocalId,
    pub session: &'a SessionId,
    pub user: &'a Actor,
    /// Whether it is a direct call (§9.7) rather than a channel's.
    pub direct: bool,
}

/// What the read before the join decides.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Before {
    /// The call still holds the session, suspended or not: join with
    /// `resume`.
    Resume,
    /// Nothing to come back to; joining would start, answer or take over
    /// something else.
    End(NotBack),
}

/// What a join that was sent came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum After {
    /// In the call again: `kept` when the host resumed the session.
    Back { kept: bool },
    /// A participation that is not the one held: leave it, and end.
    Leave(NotBack),
}

/// Decide from `read`, the call at the line's target as its host has it
/// now, whether to join at all. In order:
///
/// 1. no call, or another call (the held one ended, and another may have
///    begun): the call ended. Joining would start a call in an empty
///    channel, ring the other person of a direct call again, or answer a
///    ring that is not this call (§9.3, §9.7);
/// 2. the call holds the session: resume it;
/// 3. the call holds the user under another session: the user went on in
///    it on another device, which ended this session `switched` (§9.3).
///    Joining would switch that device out;
/// 4. otherwise the user is no longer in this call, which went on:
///    removed (§9.6), past the host's grace (§9.3), moved by a moderator
///    (§9.6), or switched to another call on another device (§9.3 *One
///    call at a time*), which the call does not tell apart. Joining would
///    put the user back unasked, or switch that other call out.
pub(super) fn before(read: Option<&Call>, held: &Held<'_>) -> Before {
    let Some(call) = read.filter(|call| call.id == *held.call) else {
        return Before::End(NotBack::CallEnded);
    };
    let participants = &call.participants;
    if participants.iter().any(|p| p.session == *held.session) {
        Before::Resume
    } else if participants.iter().any(|p| p.user == *held.user) {
        Before::End(NotBack::Elsewhere)
    } else {
        Before::End(NotBack::Out)
    }
}

/// Decide from `joined`, the session a `call.join` with `resume` came to,
/// whether the line is back. The call can change between the read and the
/// join (§9.3 resumes only a session that has not ended, and joins anew
/// otherwise), so:
///
/// 1. another call: the held one ended in between, and the join started
///    or answered another. Leave it;
/// 2. the held session: back, `kept`;
/// 3. the same call with a new session, which only the session ending in
///    between gives. In a channel's call that may be a removal, or a
///    session past its grace (or another device's, which the join switched
///    out): leave, so the user is not put back unasked. In a direct call
///    the session ends without the call ending only when another device of
///    the user's takes the call (§9.3, §9.7): the join took it back, in
///    the one swap that keeps the participant's role and state. Leaving
///    would end the call for the other person too (§9.3, *When the last
///    participant leaves*), so the line stays (`kept: false`).
pub(super) fn after(joined: &CallSession, held: &Held<'_>) -> After {
    if joined.call.id != *held.call {
        After::Leave(NotBack::CallEnded)
    } else if joined.session == *held.session {
        After::Back { kept: true }
    } else if held.direct {
        After::Back { kept: false }
    } else {
        After::Leave(NotBack::Out)
    }
}

#[cfg(test)]
#[path = "rule_tests.rs"]
mod tests;
