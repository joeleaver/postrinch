//! A seeded call's summary follows it: started, joined, cameras on and
//! off, left, ended.

use ofscp_core::wire::{CallState, CallSummary};
use ofscp_core::{Actor, LocalId};

use crate::provider::FakeProvider;

/// The summary of `channel`'s call, as served.
fn summary_of(provider: &FakeProvider, channel: &LocalId) -> CallSummary {
    let state = provider.inner.state.lock().unwrap();
    state.channels[channel]
        .channel
        .call
        .clone()
        .expect("a call channel has a summary")
}

fn in_call(summary: &CallSummary) -> Vec<Actor> {
    summary
        .participants
        .iter()
        .flatten()
        .map(|p| p.user.clone())
        .collect()
}

#[tokio::test]
async fn a_call_channels_summary_follows_its_call() {
    let provider = FakeProvider::start().await.unwrap();
    let bob = provider.add_user("bob", "password");
    let ada = provider.add_user("ada", "password");
    let group = provider.create_group(&bob, "G");
    provider.add_member(&group, &ada, "member");
    let voice = provider.create_call_channel(&group, "voice");
    assert_eq!(summary_of(&provider, &voice), CallSummary::inactive());
    assert!(!provider.call_going(&voice));

    provider.start_call(&bob, &group, &voice);
    assert!(provider.call_going(&voice));
    let started = summary_of(&provider, &voice);
    assert_eq!(started.state, CallState::Active);
    assert!(started.id.is_some(), "a call going is named");
    assert!(started.started_at.is_some(), "and says when it began");
    assert_eq!(in_call(&started), std::slice::from_ref(&bob));

    provider.join_call(&ada, &group, &voice);
    let joined = summary_of(&provider, &voice);
    assert_eq!(joined.id, started.id, "the same call");
    assert_eq!(in_call(&joined), [bob.clone(), ada.clone()]);

    provider.leave_call(&bob, &group, &voice);
    assert_eq!(
        in_call(&summary_of(&provider, &voice)),
        std::slice::from_ref(&ada)
    );

    // The last to leave ends it.
    provider.leave_call(&ada, &group, &voice);
    assert_eq!(summary_of(&provider, &voice), CallSummary::inactive());
    assert!(!provider.call_going(&voice));

    provider.start_call(&ada, &group, &voice);
    let again = summary_of(&provider, &voice);
    assert_ne!(again.id, started.id, "another call");
    provider.end_call(&group, &voice);
    assert_eq!(summary_of(&provider, &voice), CallSummary::inactive());
}

#[tokio::test]
async fn a_seeded_camera_shows_in_the_summary() {
    let provider = FakeProvider::start().await.unwrap();
    let bob = provider.add_user("bob", "password");
    let ada = provider.add_user("ada", "password");
    let group = provider.create_group(&bob, "G");
    provider.add_member(&group, &ada, "member");
    let voice = provider.create_call_channel(&group, "voice");
    provider.start_call(&bob, &group, &voice);
    provider.join_call(&ada, &group, &voice);
    let cameras = |provider: &FakeProvider| -> Vec<(Actor, bool)> {
        let summary = summary_of(provider, &voice);
        (summary.participants.iter().flatten())
            .map(|p| (p.user.clone(), p.camera))
            .collect()
    };
    assert_eq!(
        cameras(&provider),
        [(bob.clone(), false), (ada.clone(), false)]
    );

    provider.set_seeded_camera(&bob, &group, &voice, true);
    assert_eq!(
        cameras(&provider),
        [(bob.clone(), true), (ada.clone(), false)]
    );
    // Again: nothing changes.
    provider.set_seeded_camera(&bob, &group, &voice, true);
    assert_eq!(
        cameras(&provider),
        [(bob.clone(), true), (ada.clone(), false)]
    );

    provider.set_seeded_camera(&bob, &group, &voice, false);
    assert_eq!(cameras(&provider), [(bob, false), (ada, false)]);
}

#[tokio::test]
async fn a_participant_s_session_is_found_by_its_channel() {
    let provider = FakeProvider::start().await.unwrap();
    let bob = provider.add_user("bob", "password");
    let ada = provider.add_user("ada", "password");
    let group = provider.create_group(&bob, "G");
    provider.add_member(&group, &ada, "member");
    let voice = provider.create_call_channel(&group, "voice");
    assert_eq!(provider.session_in_call(&bob, &group, &voice), None);

    provider.start_call(&bob, &group, &voice);
    let session = provider.session_in_call(&bob, &group, &voice);
    let call = summary_of(&provider, &voice).id.expect("a call going");
    let held = provider.call_sessions(&call);
    assert_eq!(held.len(), 1);
    assert_eq!(session.as_ref(), Some(&held[0].0));
    assert_eq!(provider.session_in_call(&ada, &group, &voice), None);
    // A seeded participant is bound to no connection: none to drop.
    assert!(!provider.close_call_connection(&held[0].0, 1001));
}
