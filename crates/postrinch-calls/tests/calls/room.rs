//! A fake provider hosting calls (`postrinch-ofscp-fake`), a group with
//! a call channel, and its members signed in to one social engine; and
//! participants of the channel's call, each with its media.

use std::sync::Arc;
use std::time::Duration;

use postrinch_calls::{CallMedia, CallView, Camera, Link, Microphone, ParticipantView};
use postrinch_ofscp::ofscp_core::wire::SessionId;
use postrinch_ofscp::{Options, RetryPolicy, Tls, Transport};
use postrinch_ofscp_fake::{CallHosting, FakeProvider, root_certificate_der};
use postrinch_social::{CallEvents, CallHandle, JoinOptions, LiveOptions, Social};
use postrinch_store::Store;
use postrinch_sync_core::MemorySecrets;

use crate::harness::{Main, WAIT, until};

const PASSWORD: &str = "a-test-password-0123";

pub struct Room {
    pub provider: FakeProvider,
    pub social: Social,
    /// The members, as actors: the first owns the group.
    pub people: Vec<String>,
    /// The call channel's place.
    pub voice: String,
    _dir: tempfile::TempDir,
}

/// A provider hosting calls as `hosting` says (holding a dropped
/// participation for 15 s), with a group of `names` and its call channel.
pub fn room(main: &Main, hosting: CallHosting, names: &[&str]) -> Room {
    let hosting = CallHosting {
        grace: Duration::from_secs(15),
        ..hosting
    };
    room_timed(main, hosting, names, LiveOptions::default().call_comeback)
}

/// [`room`], its host's grace as `hosting` says, and its lines trying to
/// come back for `comeback` ([`LiveOptions::call_comeback`]).
pub fn room_timed(main: &Main, hosting: CallHosting, names: &[&str], comeback: Duration) -> Room {
    main.rt.block_on(async {
        let provider = FakeProvider::start().await.expect("the fake provider");
        provider.host_calls(hosting);
        let actors: Vec<_> = names
            .iter()
            .map(|n| provider.add_user(n, PASSWORD))
            .collect();
        let group = provider.create_group(&actors[0], "the group");
        for member in &actors[1..] {
            provider.add_member(&group, member, "member");
        }
        let channel = provider.create_call_channel(&group, "voice");
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let social = Social::new(store, transport(), Arc::new(MemorySecrets::default()))
            .with_device_name("Postrinch under test")
            .with_live_options(LiveOptions {
                first_backoff: Duration::from_millis(20),
                max_backoff: Duration::from_millis(200),
                call_comeback: comeback,
                ..LiveOptions::default()
            });
        let people: Vec<String> = actors.iter().map(ToString::to_string).collect();
        for actor in &people {
            let found = tokio::time::timeout(WAIT, social.look_up(actor)).await;
            let found = found.expect("in time").expect("look-up");
            let added = tokio::time::timeout(WAIT, social.add(&found, PASSWORD)).await;
            added.expect("in time").expect("add");
        }
        let voice = format!(
            "https://{}/api/groups/{group}/channels/{channel}",
            provider.authority()
        );
        Room {
            provider,
            social,
            people,
            voice,
            _dir: dir,
        }
    })
}

/// A transport that trusts the fake, with quick retries.
fn transport() -> Transport {
    let options = Options {
        retry: RetryPolicy {
            first_backoff: Duration::from_millis(20),
            ..RetryPolicy::default()
        },
        ..Options::default()
    };
    let tls = Tls::with_extra_roots(vec![root_certificate_der().to_vec()]).unwrap();
    Transport::new(tls, options).unwrap()
}

/// One participant: its handle (to reach past the media, as another
/// client would) and its media.
pub struct Client {
    pub handle: CallHandle,
    pub media: CallMedia,
}

impl Client {
    pub fn view(&self) -> CallView {
        self.media.view()
    }

    /// Whom this client sees in the call, by session.
    pub fn sees(&self, other: &Client) -> Option<ParticipantView> {
        self.sees_session(&other.handle.session())
    }

    /// Whom this client sees in the call, by session.
    pub fn sees_session(&self, session: &SessionId) -> Option<ParticipantView> {
        self.view()
            .participants
            .into_iter()
            .find(|p| &p.session == session)
    }

    /// Whether `other` is heard here: connected, and speaking (the fake
    /// microphone's tone, measured on the track that arrived).
    pub fn hears(&self, other: &Client) -> bool {
        self.hears_session(&other.handle.session())
    }

    /// Whether the participant `session` is heard here.
    pub fn hears_session(&self, session: &SessionId) -> bool {
        self.sees_session(session)
            .is_some_and(|p| p.link == Link::Connected && p.speaking && p.audio.is_some())
    }
}

/// `who` joins the room's call without media: a participant this test
/// does not hear from, standing in for one whose media is elsewhere.
pub fn join_bare(main: &Main, room: &Room, who: usize) -> (CallHandle, CallEvents) {
    let actor = room.people[who].clone();
    let joined = main.run(
        room.social
            .join_call(&actor, &room.voice, JoinOptions::default()),
    );
    joined.expect("the call is joined")
}

/// `who` joins the room's call with `mic`, `options` as given, and its
/// media starts.
pub fn join(
    main: &Main,
    room: &Room,
    who: usize,
    mic: Option<Microphone>,
    camera: Option<Camera>,
    options: JoinOptions,
) -> Client {
    let actor = room.people[who].clone();
    let joined = main.run(room.social.join_call(&actor, &room.voice, options));
    let (handle, events) = joined.expect("the call is joined");
    let media = CallMedia::start(handle.clone(), events, main.rt.handle(), mic, camera, None)
        .expect("the participation is in the call");
    Client { handle, media }
}

/// Wait until each of `clients` hears every other.
#[track_caller]
pub fn all_hear(clients: &[&Client]) {
    until("everyone to hear everyone", || {
        clients.iter().all(|a| {
            clients
                .iter()
                .filter(|b| !std::ptr::eq(*a, **b))
                .all(|b| a.hears(b))
        })
    });
}
