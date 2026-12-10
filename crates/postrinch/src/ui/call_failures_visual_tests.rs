//! A call's connection failing, after the calls mockup's "Someone's
//! connection drops", "Your connection drops", "Couldn't rejoin" and
//! "Call ended": a peer's tile dims while they reconnect; one's own drop
//! fades the stage under "Connection lost"; giving up says why with
//! Rejoin, rightmost; Leave goes back to the channel, the call still on
//! there with Join; and a call that ended says when and how long it went.

use postrinch_commands::CallPowers;
use postrinch_ofscp::ofscp_core::ws::CallEndReason;
use postrinch_social::CallEnd;

use crate::call_act::Act;
use crate::call_test_views::{Person, standup};
use crate::call_ui::{Lost, Reach};
use crate::ui::call_visual_window::OnStandup;
use crate::ui::social_visual_checks::*;

const AWAY: &str = "forumall.app isn't answering.";

fn faded(on: &OnStandup) -> bool {
    on.w.app.query(".cstage-tiles.faded").is_some()
}

/// One's own line to the call is down.
fn dropped() -> OnStandup {
    dropped_acting(false)
}

/// [`dropped`], what the screen does the window's own if `really`, with
/// a call on at standup's host.
fn dropped_acting(really: bool) -> OnStandup {
    let mut on = OnStandup::open(CallPowers::default());
    if really {
        call_on_at_the_host(&mut on);
        really_acting(&on);
    }
    on.in_call(&standup(), 60);
    on.w.state.social.call.view.update(|v| {
        if let Some(v) = v {
            v.down = true;
        }
    });
    on.w.app.settle();
    on
}

/// Coming back gave up: the call waits for Rejoin.
fn failed() -> OnStandup {
    failed_acting(false)
}

fn failed_acting(really: bool) -> OnStandup {
    let mut on = dropped_acting(really);
    on.w.state.social.call.live.update(|l| {
        if let Some(l) = l {
            l.lost = Some(Lost::Failed(AWAY.into()));
        }
    });
    on.w.app.settle();
    on
}

/// Standup has a call on at its host, with Mira and Tomás in it.
fn call_on_at_the_host(on: &mut OnStandup) {
    on.w.state.social.places.update(|(_, places)| {
        for p in places.iter_mut().filter(|p| p.name.ends_with("standup")) {
            p.place.object["call"] = serde_json::json!({
                "state": "active",
                "participants": [{"user": "mira@forumall.example"}, {"user": "tomas@sonic.example"}],
            });
        }
    });
}

/// What the screen does is the window's own, not only kept.
fn really_acting(on: &OnStandup) {
    let ui = on.w.state.social.call;
    let kept = ui.reach.get();
    ui.reach.set(Reach {
        acting: crate::call_act::acting,
        ..kept
    });
}

#[test]
fn a_peer_whose_link_drops_is_dimmed_saying_so() {
    let mut on = OnStandup::open(CallPowers::default());
    let mut people = standup();
    people[2] = Person::new("ada@ofscp.example").deafened().reconnecting();
    on.in_call(&people, 60);
    let app = &on.w.app;
    let dim = reads_at(app, ".ctile-dim", "Reconnecting\u{2026}");
    assert_eq!(app.query_all(".ctile-dim").len(), 1, "only Ada's");
    let tiles = app.query_all(".ctile.voice");
    let ada = seen(app, &tiles[2], "Ada's tile");
    within(dim, ada, "the dim");
    assert!(dim.width >= ada.width - 1.0 && dim.height >= ada.height - 1.0);
    let off = (app.query_all(".ctile-off").into_iter())
        .filter(|n| app.bounds(n.clone()).width > 0.0)
        .count();
    assert_eq!(off, 1, "only Tomás's mute: Ada's marks are hidden");
    assert!(!faded(&on), "one's own call goes on");
    assert!(on.w.app.query(".cstage-lost").is_none());
}

#[test]
fn ones_own_drop_fades_the_stage_under_connection_lost() {
    let mut on = dropped();
    let app = &on.w.app;
    let banner = reads_at(
        app,
        ".cstage-lost",
        "Connection lost. Reconnecting to the call\u{2026}",
    );
    let tiles = seen_at(app, ".cstage-tiles");
    assert!(banner.y + banner.height <= tiles.y + 1.0, "over the stage");
    assert!(faded(&on));
    let opacity = app.computed_style(".cstage-tiles", "opacity");
    assert!(
        opacity
            .as_deref()
            .and_then(|o| o.parse::<f32>().ok())
            .is_some_and(|o| o < 0.5),
        "faded: {opacity:?}"
    );
    assert!(
        app.query(".cstage-rejoin").is_none(),
        "it comes back on its own"
    );
    // Leave gives up.
    reads_at(app, ".cctl.leave", "Leave");
    on.w.app.click_on(".cctl.leave");
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::Leave]);
}

#[test]
fn giving_up_says_why_with_rejoin_rightmost() {
    let mut on = failed();
    let app = &on.w.app;
    let banner = reads_at(
        app,
        ".cstage-lost",
        &format!("Couldn't rejoin the call. {AWAY}"),
    );
    assert!(!app.text(".cstage-lost").contains("Reconnecting"));
    let rejoin = reads_at(app, ".cstage-rejoin", "Rejoin");
    within(rejoin, banner, "Rejoin");
    let words = seen_at(app, ".cstage-lost span");
    assert!(rejoin.x > words.x + words.width - 1.0, "rightmost");
    assert!(faded(&on));
    on.w.app.click_on(".cstage-rejoin");
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::Rejoin]);

    // Rejoining: coming back again, as when the line first dropped.
    on.w.state.social.call.live.update(|l| {
        if let Some(l) = l {
            l.lost = Some(Lost::Rejoining);
        }
    });
    on.w.app.settle();
    reads_at(&on.w.app, ".cstage-lost", "Connection lost.");
    assert!(on.w.app.query(".cstage-rejoin").is_none());
    assert!(faded(&on));
}

#[test]
fn leave_after_giving_up_goes_back_to_the_channel_with_join() {
    let mut on = failed();
    on.w.app.click_on(".cctl.leave");
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::Leave]);

    let mut on = failed_acting(true);
    on.w.app.click_on(".cctl.leave");
    on.w.until("the channel", |w| w.app.query(".cstage").is_none());
    let app = &on.w.app;
    reads_at(app, ".scall-live", "In a call");
    let join = reads_at(app, ".scall-go", "Join");
    let who = seen_at(app, ".scall-who");
    assert!(join.y > who.y + who.height, "Join under who is in it");
    assert!(app.query(".scall-ended").is_none(), "leaving says nothing");
}

#[test]
fn leave_while_coming_back_goes_back_to_the_channel() {
    let mut on = dropped_acting(true);
    on.w.app.click_on(".cctl.leave");
    on.w.until("the channel", |w| w.app.query(".cstage").is_none());
    reads_at(&on.w.app, ".scall-go", "Join");
}

#[test]
fn a_call_that_ended_lands_on_the_channel_saying_when_and_how_long() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 42 * 60);
    let end = CallEnd::Ended {
        reason: CallEndReason::Ended,
        by: None,
        duration: Some(42 * 60),
    };
    let before = crate::dates::now().strftime("%H:%M").to_string();
    crate::call_join::finish(on.w.state, 1, Some(end));
    on.w.until("the channel", |w| w.app.query(".cstage").is_none());
    let after = crate::dates::now().strftime("%H:%M").to_string();
    let said = on.w.app.text(".scall-ended");
    assert!(
        [before, after]
            .iter()
            .any(|at| said == format!("The call ended at {at}, after 42 minutes")),
        "{said}"
    );
    reads_at(&on.w.app, ".scall-ended", "after 42 minutes");
    reads_at(&on.w.app, ".scall-go", "Start a call");
}
