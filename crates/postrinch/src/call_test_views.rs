//! Calls as tests make them by hand: a [`CallView`] of made-up people,
//! with no peer, track or provider behind it.

use postrinch_calls::{
    CallView, CameraState, Line, Link, MicrophoneState, ParticipantView, SelfView,
};
use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::wire::{CallTopology, SessionId};

/// One other person in a made-up call: their session is their handle.
#[derive(Debug, Clone, Default)]
pub struct Person {
    pub user: &'static str,
    pub muted: bool,
    pub deafened: bool,
    pub camera: bool,
    /// Sharing their screen, as they say.
    pub screen: bool,
    pub server_muted: bool,
    pub speaking: bool,
    /// Their own link is being brought back.
    pub reconnecting: bool,
}

impl Person {
    pub fn new(user: &'static str) -> Self {
        Self {
            user,
            ..Self::default()
        }
    }

    pub fn muted(self) -> Self {
        Self {
            muted: true,
            ..self
        }
    }

    pub fn deafened(self) -> Self {
        Self {
            muted: true,
            deafened: true,
            ..self
        }
    }

    pub fn camera(self) -> Self {
        Self {
            camera: true,
            ..self
        }
    }

    pub fn sharing(self) -> Self {
        Self {
            screen: true,
            ..self
        }
    }

    pub fn speaking(self) -> Self {
        Self {
            speaking: true,
            ..self
        }
    }

    pub fn reconnecting(self) -> Self {
        Self {
            reconnecting: true,
            ..self
        }
    }

    /// Their session: their handle.
    pub fn session(&self) -> String {
        self.user.split('@').next().unwrap_or(self.user).to_owned()
    }
}

/// A call with `people` in it besides oneself, session `me`, everything
/// off and connected.
pub fn call(people: &[Person]) -> CallView {
    CallView {
        topology: CallTopology::Mesh,
        me: SelfView {
            session: SessionId::new("me").unwrap(),
            muted: false,
            deafened: false,
            muted_before_deafening: false,
            microphone: MicrophoneState::Open,
            camera: CameraState::Off,
            screen: CameraState::Off,
            server_muted: false,
            server_deafened: false,
            speaking: false,
        },
        participants: people.iter().map(participant).collect(),
        line: Line::Up,
        sfu: None,
        notices: Vec::new(),
    }
}

fn participant(p: &Person) -> ParticipantView {
    ParticipantView {
        session: SessionId::new(&p.session()).unwrap(),
        user: Actor::parse_canonical(p.user).unwrap(),
        muted: p.muted,
        deafened: p.deafened,
        camera: p.camera,
        server_muted: p.server_muted,
        server_deafened: false,
        speaking: p.speaking,
        video: None,
        screen: p.screen,
        screen_video: None,
        audio: None,
        link: if p.reconnecting {
            Link::Reconnecting
        } else {
            Link::Connected
        },
    }
}

/// Mira, Tomás (muted) and Ada (deafened), Mira speaking: the mockup's
/// voice call.
pub fn standup() -> Vec<Person> {
    vec![
        Person::new("mira@forumall.example").speaking(),
        Person::new("tomas@sonic.example").muted(),
        Person::new("ada@ofscp.example").deafened(),
    ]
}

/// `n` people, each with their camera on.
pub fn crowd(n: usize) -> Vec<Person> {
    const NAMES: [&str; 9] = [
        "kenji@forumall.example",
        "mira@forumall.example",
        "tomas@sonic.example",
        "ada@ofscp.example",
        "ines@sonic.example",
        "luis@forumall.example",
        "noor@sonic.example",
        "sam@ofscp.example",
        "eli@forumall.example",
    ];
    NAMES
        .iter()
        .take(n)
        .map(|u| Person::new(u).camera())
        .collect()
}
