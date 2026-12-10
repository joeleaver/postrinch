//! When a connection fails (the calls mockup's `peerDrop`, `dropped`,
//! `rejoinFail`) and when the call ends (`ended`), as the media tells the
//! window. The host's grace and the comeback's minute are injected short.

use std::time::Duration;

use postrinch_calls::{Line, Link};
use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp::ofscp_core::ws::CallEndReason;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{CallEnd, JoinOptions};

use crate::harness::{init, mic, pump_for, until};
use crate::room::{Client, Room, all_hear, join, room_timed};

/// The host's grace for a dropped participation, here.
const GRACE: Duration = Duration::from_secs(3);
/// How long a line tries to come back, here.
const COMEBACK: Duration = Duration::from_secs(2);

pub fn quick_room(main: &crate::harness::Main) -> Room {
    let hosting = CallHosting {
        grace: GRACE,
        ..CallHosting::mesh()
    };
    room_timed(main, hosting, &["ada", "bob"], COMEBACK)
}

/// `who`'s network fails: its call connection closes, and every sign-in
/// is refused until [`back`].
pub fn drop_line(r: &Room, who: &Client) {
    r.provider.faults().refuse_ws_auth(true);
    assert!(
        r.provider
            .close_call_connection(&who.handle.session(), 1001)
    );
    until("the line to drop", || who.view().line == Line::Down);
}

pub fn back(r: &Room) {
    r.provider.faults().refuse_ws_auth(false);
}

#[test]
fn a_peer_whose_network_fails_shows_reconnecting_then_leaves() {
    let main = init();
    rinch_rtc::testing::set_ice_timeouts(
        Duration::from_millis(800),
        Duration::from_secs(4),
        Duration::from_millis(200),
    );
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);
    let bob_s = bob.handle.session();

    // Bob's network goes: his socket and his media both stop. His leave
    // never reaches the host, whose grace runs.
    drop_line(&r, &bob);
    drop(bob);
    until("Ada to see Bob reconnecting", || {
        ada.sees_session(&bob_s)
            .is_some_and(|p| p.link == Link::Reconnecting)
    });
    // The host drops him (§9.3 `disconnected`): he leaves the call.
    until("Bob to leave Ada's call", || {
        ada.sees_session(&bob_s).is_none()
    });
    assert_eq!(ada.view().line, Line::Up);
}

#[test]
fn ones_own_dropped_line_keeps_the_call_and_comes_back() {
    let main = init();
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    drop_line(&r, &ada);
    pump_for(Duration::from_millis(300));
    assert!(ada.sees(&bob).is_some(), "the call stays while it is down");
    back(&r);
    until("Ada's line to come back", || ada.view().line == Line::Up);
    all_hear(&[&ada, &bob]);
}

#[test]
fn a_line_that_does_not_come_back_gives_up_and_lets_the_microphone_go() {
    let main = init();
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    drop_line(&r, &ada);
    assert!(ada.media.has_microphone(), "kept while the line comes back");
    let started = std::time::Instant::now();
    until("Ada's line to give up", || {
        matches!(ada.view().line, Line::Ended(CallEnd::Lost(_)))
    });
    assert!(started.elapsed() >= COMEBACK - Duration::from_millis(300));
    let Line::Ended(end) = ada.view().line else {
        unreachable!("matched above");
    };
    assert!(end.rejoinable());
    assert!(!ada.media.has_microphone(), "let go once given up");
}

/// §9.5: undeafening goes back to the mute from before deafening, also
/// across a call joined again after its line was lost.
#[test]
fn rejoin_opens_the_microphone_anew_and_undeafens_to_the_earlier_mute() {
    let main = init();
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);
    ada.media.set_deafened(true);
    // Held so at the host too: a join while her old session is still in
    // its grace takes its state over (§9.3, *The same call*).
    until("Ada deafened at the host", || {
        ada.handle.me().is_some_and(|p| p.deafened)
    });
    let me = ada.view().me;
    assert!(me.muted && !me.muted_before_deafening, "unmuted before");
    let call = ada.handle.call().id;
    drop_line(&r, &ada);
    until("Ada's line to give up", || {
        matches!(ada.view().line, Line::Ended(_))
    });
    back(&r);

    let deafened = JoinOptions {
        muted: Some(true),
        deafened: Some(true),
        ..JoinOptions::default()
    };
    let rejoined = main.run(
        r.social
            .rejoin_call(&r.people[0], &r.voice, call.as_str(), deafened),
    );
    let (handle, events) = rejoined.expect("Ada joins again");
    assert_eq!(handle.call().id, call);
    // The chosen microphone, opened again.
    let media = postrinch_calls::CallMedia::start(
        handle.clone(),
        events,
        main.rt.handle(),
        Some(mic(0)),
        None,
        Some(me.muted_before_deafening),
    )
    .expect("in the call");
    let again = Client { handle, media };
    assert!(again.view().me.deafened && again.view().me.muted);
    again.media.set_deafened(false);
    let me = again.view().me;
    assert!(!me.deafened && !me.muted, "unmuted, as before deafening");
    all_hear(&[&again, &bob]);
}

#[test]
fn a_call_ended_by_its_host_ends_for_everyone_in_it() {
    let main = init();
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    // The room's call channel, `…/groups/<group>/channels/<channel>`.
    let mut ids = r.voice.rsplit('/').step_by(2).map(LocalId::new);
    let (channel, group) = (ids.next(), ids.next());
    let (Some(Ok(channel)), Some(Ok(group))) = (channel, group) else {
        panic!("not a channel's place: {}", r.voice);
    };
    r.provider.end_call(&group, &channel);
    for who in [&ada, &bob] {
        until("the call to end", || {
            matches!(
                who.view().line,
                Line::Ended(CallEnd::Ended {
                    reason: CallEndReason::Ended,
                    ..
                })
            )
        });
        assert!(!matches!(&who.view().line, Line::Ended(e) if e.rejoinable()));
    }
}

#[test]
fn a_call_ends_when_its_last_participant_leaves() {
    let main = init();
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);
    let call = ada.handle.call().id;

    main.run(bob.media.leave().heard());
    until("Bob to leave Ada's call", || ada.sees(&bob).is_none());
    assert_eq!(ada.view().line, Line::Up, "the call goes on with Ada");
    main.run(ada.media.leave().heard());
    let going = main.run(r.social.read_call(&r.people[0], &r.voice));
    let going = going.expect("the call read");
    assert!(
        going.as_ref().is_none_or(|c| c.id != call),
        "the call ended: {going:?}"
    );
}
