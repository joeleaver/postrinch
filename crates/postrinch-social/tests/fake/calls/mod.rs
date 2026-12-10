//! Taking part in calls (§9) through a fake that hosts them: two accounts
//! of one engine, Ada and Bob, in a channel's call or calling each other.

mod channel;
mod comeback;
mod comeback_direct;
mod comeback_race;
mod direct;
mod homes;
mod limits;
mod moderate;
mod rejoin;

use std::time::Duration;

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{CallEvents, CallHandle, CallNews, JoinOptions, Social};

use crate::common::{Home, PASSWORD, channel_uri, home, in_time};
use crate::live::{Told, options};

/// How long a dropped participation is held here: room for the line to
/// come back.
pub const GRACE: Duration = Duration::from_secs(5);

/// A host as `hosting` says, holding a dropped participation for
/// [`GRACE`] and ringing for a second.
pub fn quick(hosting: CallHosting) -> CallHosting {
    CallHosting {
        grace: GRACE,
        ring_seconds: 1,
        ..hosting
    }
}

/// Ada, the owner of a group with two call channels, and Bob, a member,
/// both added to one engine with quick reconnects.
pub struct Room {
    pub h: Home,
    pub social: Social,
    pub ada: String,
    pub bob: String,
    pub group: LocalId,
    /// The call channel `voice`, as its place is named, and its id.
    pub voice: String,
    pub voice_id: LocalId,
    /// The call channel `lounge`, and its id.
    pub lounge: String,
    pub lounge_id: LocalId,
}

pub async fn room(hosting: CallHosting) -> Room {
    let h = home().await;
    h.provider.host_calls(quick(hosting));
    let bob = h.provider.add_user("bob", PASSWORD);
    let group = h.provider.create_group(&h.ada, "Ada's group");
    h.provider.add_member(&group, &bob, "member");
    let bob = bob.to_string();
    let voice = h.provider.create_call_channel(&group, "voice");
    let lounge_id = h.provider.create_call_channel(&group, "lounge");
    h.add().await;
    add(&h.social, &bob).await;
    let social = h.social.clone().with_live_options(options());
    Room {
        ada: h.account(),
        bob,
        voice: channel_uri(&h.provider, &group, &voice),
        voice_id: voice,
        lounge: channel_uri(&h.provider, &group, &lounge_id),
        lounge_id,
        group,
        social,
        h,
    }
}

/// Add `actor`, a user of the fake, to `social`.
pub async fn add(social: &Social, actor: &str) {
    let found = in_time(social.look_up(actor)).await.expect("look-up");
    in_time(social.add(&found, PASSWORD)).await.expect("add");
}

/// `who` joins `place` as it is.
pub async fn join(social: &Social, who: &str, place: &str) -> (CallHandle, CallEvents) {
    in_time(social.join_call(who, place, JoinOptions::default()))
        .await
        .expect("the call is joined")
}

/// The first news `pick` takes, passing over the rest.
pub async fn news<T>(events: &mut CallEvents, mut pick: impl FnMut(CallNews) -> Option<T>) -> T {
    in_time(async {
        loop {
            let news = events.recv().await.expect("more news of the call");
            if let Some(taken) = pick(news) {
                return taken;
            }
        }
    })
    .await
}

/// Who is in `handle`'s call, by handle.
pub fn users(handle: &CallHandle) -> Vec<String> {
    handle
        .call()
        .participants
        .iter()
        .map(|p| p.user.handle().to_owned())
        .collect()
}

/// What `social` tells from now on.
pub fn told(social: &Social) -> Told {
    Told::new(social)
}
