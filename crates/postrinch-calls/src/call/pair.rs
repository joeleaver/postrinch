//! A pair: oneself and one peer (another participant in `mesh`, the
//! host's forwarding unit in `sfu`, §9.4), with the peer connection
//! between them and what arrives on it.
//!
//! Everything a pair does to its connection runs in order, one piece of
//! [`Work`] after another, on a task of its own (`negotiate.rs`): each
//! signal is applied after the descriptions received before it (§9.3),
//! and no offer is made while another step awaits rinch-rtc. A connection
//! is replaced, never reused, when §9.3 says to close it: each one has a
//! generation, and the callbacks of one that was replaced are passed over.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

use postrinch_ofscp::ofscp_core::wire::{Signal, SignalPeer, TrackLabel, TrackSource};
use rinch_rtc::media::{Direction, LocalTrack, MediaKind, RemoteTrack, Transceiver};
use rinch_rtc::{IceCandidate, Peer, PeerState, RtcError};

use super::camera::Video;
use super::engine::Engine;
use super::view::Link;
use super::{remote, sdp};

/// One step of a pair's work, done in the order given.
pub(crate) enum Work {
    /// Offer: an initial offer if there is no connection and this side may
    /// open one, a renegotiation otherwise.
    Offer,
    /// A signal from the peer.
    Signal(Signal),
    /// One's own line came back: lead the pair back to one connection
    /// (§9.3 *Reconnecting*).
    Lead,
    /// The peer's line came back: follow its lead.
    Follow,
    /// The connection failed: restart ICE.
    Restart,
    /// One's microphone, camera or screen share changed: put it on the
    /// connection.
    Attach,
    /// One's camera or screen share is off: stop sending it on the
    /// connection, then say so on `done` (§9.5: the frames stop before
    /// the flag goes false).
    Stop(Video, tokio::sync::oneshot::Sender<()>),
}

/// The peer connection of the moment.
pub(crate) struct Conn {
    pub(crate) pc: Peer,
    pub(crate) generation: u64,
    /// The `sess-id` of the remote description applied, once one is.
    pub(crate) remote_session: Option<String>,
    /// The section one's microphone goes out on (receiving only while
    /// there is no microphone).
    pub(crate) mic: Transceiver,
    /// The section one's camera goes out on, once it has been on.
    pub(crate) camera: Option<Transceiver>,
    /// The section one's shared screen goes out on, while one shares: a
    /// section of its own, stopped for good when the share stops.
    pub(crate) screen: Option<Transceiver>,
    /// Whether one's candidates may go: not before the description they
    /// belong to (held meanwhile in `held`).
    pub(crate) ready: bool,
    pub(crate) held: Vec<Option<IceCandidate>>,
}

impl Conn {
    /// Before a description is made: a microphone section with nothing
    /// to send only receives.
    ///
    /// The section is made sending ([`transceiver`]) and turned here, for
    /// two reasons. rinch-rtc's native backend makes each section with a
    /// placeholder track, which webrtc-rs takes only with a sending
    /// direction: asked for a section that only receives, it makes none
    /// (joeleaver/rinch#1992). And applying an offer attaches the offer's
    /// audio section only to a section that can answer its direction, so a
    /// receiving one would be passed over for a new one that the answer
    /// makes, and one's microphone would later go out on a section of its
    /// own.
    pub(crate) fn settle(&self) {
        if self.mic.sender().track().is_none() && self.mic.direction() != Direction::RecvOnly {
            self.mic.set_direction(Direction::RecvOnly);
        }
    }
}

/// The negotiation's state (§9.3, §9.4).
#[derive(Default)]
pub(crate) struct Talk {
    pub(crate) conn: Option<Conn>,
    pub(crate) generations: u64,
    /// This side may make an initial offer: it is the newcomer, the client
    /// of an `sfu` call, or leading after a resume (§9.4 *Who offers*).
    pub(crate) opener: bool,
    /// An offer of ours is out, unanswered.
    pub(crate) offering: bool,
    /// An offer of the peer's was ignored: so are its candidates.
    pub(crate) ignoring: bool,
    /// Leading after a resume: the peer's offers are ignored until its
    /// answer is applied.
    pub(crate) leading: bool,
    /// The remote `sess-id`s of connections closed while leading, whose
    /// late answers are passed over.
    pub(crate) closed_sessions: Vec<String>,
    /// Following a resume: no offer until the leader's is answered.
    pub(crate) waiting: bool,
    /// A renegotiation is due once one may offer.
    pub(crate) renegotiate: bool,
    /// The next offer restarts ICE.
    pub(crate) restart: bool,
    pub(crate) link: Option<Link>,
    pub(crate) ever_connected: bool,
}

/// The peer's `tracks` labels (§9.4), by `mid`.
pub(crate) type Labels = HashMap<String, TrackLabel>;

/// A remote track that arrived, with what is measured of it.
pub(crate) struct Arrived {
    pub(crate) track: RemoteTrack,
    pub(crate) speaking: Rc<Cell<bool>>,
    pub(crate) muted: Rc<Cell<bool>>,
}

pub(crate) struct Pair {
    pub(crate) peer: SignalPeer,
    /// Polite in collisions: the earlier joiner, or the client in `sfu`.
    pub(crate) polite: bool,
    pub(crate) engine: Weak<Engine>,
    pub(crate) talk: RefCell<Talk>,
    pub(crate) work: RefCell<VecDeque<Work>>,
    pub(crate) running: Cell<bool>,
    pub(crate) closed: Cell<bool>,
    pub(crate) arrived: RefCell<Vec<Arrived>>,
    /// The peer's `tracks` labels, by `mid`, from its last description.
    pub(crate) labels: RefCell<Labels>,
}

impl Pair {
    pub(crate) fn new(
        peer: SignalPeer,
        polite: bool,
        opener: bool,
        engine: Weak<Engine>,
    ) -> Rc<Self> {
        Rc::new(Self {
            peer,
            polite,
            engine,
            talk: RefCell::new(Talk {
                opener,
                ..Talk::default()
            }),
            work: RefCell::default(),
            running: Cell::new(false),
            closed: Cell::new(false),
            arrived: RefCell::default(),
            labels: RefCell::default(),
        })
    }

    /// The link as the window shows it.
    pub(crate) fn link(&self) -> Link {
        self.talk.borrow().link.unwrap_or(Link::Connecting)
    }

    /// Close the pair for good: its connection, and what plays from it.
    pub(crate) fn close(&self) {
        self.closed.set(true);
        self.work.borrow_mut().clear();
        let conn = self.talk.borrow_mut().conn.take();
        if let Some(conn) = conn {
            conn.pc.close();
        }
        self.arrived.borrow_mut().clear();
    }

    /// Whether `generation` is still the connection's, and the pair open.
    pub(crate) fn current(&self, generation: u64) -> bool {
        !self.closed.get()
            && self
                .talk
                .borrow()
                .conn
                .as_ref()
                .is_some_and(|c| c.generation == generation)
    }

    /// Send `signal` to the peer.
    pub(crate) fn send(&self, signal: Signal) {
        if let Some(engine) = self.engine.upgrade() {
            engine.signal(self.peer.clone(), signal);
        }
    }

    /// Replace the connection with a new one, with one's own microphone
    /// and camera on it; `None` if no connection can be made, or the pair
    /// closed meanwhile. One closed while leading keeps its remote
    /// `sess-id` among those whose answers are passed over (§9.3).
    pub(crate) async fn new_conn(self: &Rc<Self>) -> Option<u64> {
        let engine = self.engine.upgrade()?;
        let generation = {
            let mut talk = self.talk.borrow_mut();
            if let Some(old) = talk.conn.take() {
                if talk.leading
                    && let Some(session) = old.remote_session
                {
                    talk.closed_sessions.push(session);
                }
                old.pc.close();
            }
            talk.offering = false;
            talk.ignoring = false;
            talk.restart = false;
            talk.link = Some(if talk.ever_connected {
                Link::Reconnecting
            } else {
                Link::Connecting
            });
            talk.generations += 1;
            talk.generations
        };
        self.arrived.borrow_mut().clear();
        self.labels.borrow_mut().clear();
        let pc = match Peer::new(engine.config()) {
            Ok(pc) => pc,
            Err(e) => {
                tracing::warn!(error = %e, "a call's peer connection could not be made");
                return None;
            }
        };
        self.watch(&pc, generation);
        let mic = engine.mic_track();
        let camera = engine.camera_track();
        let screen = engine.screen_track();
        drop(engine);
        let (mic, camera, screen) = equip(&pc, mic, camera, screen).await?;
        if self.closed.get() || self.talk.borrow().generations != generation {
            pc.close();
            return None;
        }
        self.talk.borrow_mut().conn = Some(Conn {
            pc,
            generation,
            remote_session: None,
            mic,
            camera,
            screen,
            ready: false,
            held: Vec::new(),
        });
        Some(generation)
    }

    /// Follow connection `generation`'s candidates, state and tracks.
    fn watch(self: &Rc<Self>, pc: &Peer, generation: u64) {
        let pair = Rc::downgrade(self);
        pc.on_ice_candidate(move |c| {
            if let Some(pair) = pair.upgrade() {
                pair.candidate(generation, c);
            }
        });
        let pair = Rc::downgrade(self);
        pc.on_connection_state(move |state| {
            if let Some(pair) = pair.upgrade() {
                pair.state(generation, state);
            }
        });
        let pair = Rc::downgrade(self);
        pc.on_track(move |track| {
            if let Some(pair) = pair.upgrade()
                && pair.current(generation)
            {
                remote::arrived(&pair, track);
            }
        });
        let pair = Rc::downgrade(self);
        pc.on_error(move |e| match e {
            RtcError::Media(why) => {
                tracing::warn!(error = %why, "a call's media failed");
                if let Some(engine) = pair.upgrade().and_then(|p| p.engine.upgrade()) {
                    engine.media_failed(why);
                }
            }
            e => tracing::debug!(error = %e, "a call's peer connection"),
        });
    }

    /// One of our candidates: sent once its description has gone.
    fn candidate(&self, generation: u64, candidate: Option<IceCandidate>) {
        let ready = {
            let mut talk = self.talk.borrow_mut();
            match talk.conn.as_mut() {
                Some(c) if c.generation == generation && !self.closed.get() => {
                    if !c.ready {
                        c.held.push(candidate.clone());
                    }
                    c.ready
                }
                _ => return,
            }
        };
        if ready {
            self.send(Signal::Ice {
                candidate: sdp::to_wire(candidate),
            });
        }
    }

    /// Our description has gone: the candidates held for it may follow.
    pub(crate) fn release_candidates(&self, generation: u64) {
        let held = {
            let mut talk = self.talk.borrow_mut();
            match talk.conn.as_mut() {
                Some(c) if c.generation == generation => {
                    c.ready = true;
                    std::mem::take(&mut c.held)
                }
                _ => return,
            }
        };
        for candidate in held {
            self.send(Signal::Ice {
                candidate: sdp::to_wire(candidate),
            });
        }
    }

    /// Connection `generation` changed state: a failure restarts ICE.
    fn state(self: &Rc<Self>, generation: u64, state: PeerState) {
        if !self.current(generation) {
            return;
        }
        let link = {
            let mut talk = self.talk.borrow_mut();
            let link = match state {
                PeerState::Connected => {
                    talk.ever_connected = true;
                    Link::Connected
                }
                PeerState::New | PeerState::Connecting if !talk.ever_connected => Link::Connecting,
                PeerState::Closed => return,
                _ => Link::Reconnecting,
            };
            talk.link.replace(link) != Some(link)
        };
        if state == PeerState::Failed {
            self.push(Work::Restart);
        }
        if link && let Some(engine) = self.engine.upgrade() {
            engine.changed();
        }
    }

    /// The `tracks` labels of what we send on the connection (§9.4): every
    /// section of ours with a `mid`, a track, and a direction that sends.
    pub(crate) fn own_labels(&self) -> Vec<TrackLabel> {
        let talk = self.talk.borrow();
        let Some(conn) = talk.conn.as_ref() else {
            return Vec::new();
        };
        let ours = [(Some(&conn.mic), TrackSource::Microphone)]
            .into_iter()
            .chain([(conn.camera.as_ref(), TrackSource::Camera)])
            .chain([(conn.screen.as_ref(), TrackSource::Screen)]);
        ours.filter_map(|(t, source)| {
            let t = t?;
            let sends = matches!(t.direction(), Direction::SendRecv | Direction::SendOnly);
            let mid = t.mid()?;
            (sends && t.sender().track().is_some()).then_some(TrackLabel {
                mid,
                source,
                session: None,
            })
        })
        .collect()
    }

    /// Whether a section of ours is not yet negotiated: a renegotiation is
    /// due (as when an offer we answered had no section ours could join).
    pub(crate) fn unnegotiated(&self) -> bool {
        let talk = self.talk.borrow();
        talk.conn.as_ref().is_some_and(|c| {
            let mic = c.mic.sender().track().is_some() && c.mic.mid().is_none();
            let unmade = |t: &Option<Transceiver>| t.as_ref().is_some_and(|t| t.mid().is_none());
            mic || unmade(&c.camera) || unmade(&c.screen)
        })
    }
}

/// One's sections on a new connection: the microphone's, and the
/// camera's and the screen's if they are sent.
type Equipped = (Transceiver, Option<Transceiver>, Option<Transceiver>);

/// Put one's microphone, camera and shared screen on a new connection.
/// With no microphone the section still receives, so the peer's voice
/// has a section of its own offer to come on.
async fn equip(
    pc: &Peer,
    mic: Option<LocalTrack>,
    camera: Option<LocalTrack>,
    screen: Option<LocalTrack>,
) -> Option<Equipped> {
    // Made sending even with no microphone, so that it can take the
    // peer's audio section in an answer (see [`Conn::settle`]).
    let mic_tx = transceiver(pc, MediaKind::Audio, mic.as_ref(), Direction::SendRecv).await?;
    let camera_tx = match camera {
        Some(track) => {
            Some(transceiver(pc, MediaKind::Video, Some(&track), Direction::SendRecv).await?)
        }
        None => None,
    };
    let screen_tx = match screen {
        Some(track) => {
            Some(transceiver(pc, MediaKind::Video, Some(&track), Direction::SendOnly).await?)
        }
        None => None,
    };
    Some((mic_tx, camera_tx, screen_tx))
}

/// A new section of `kind` that sends in `direction`, `track` if there is
/// one.
pub(crate) async fn transceiver(
    pc: &Peer,
    kind: MediaKind,
    track: Option<&LocalTrack>,
    direction: Direction,
) -> Option<Transceiver> {
    let t = match pc.add_transceiver(kind, direction) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(error = %e, "a call's media section could not be added");
            return None;
        }
    };
    if let Some(track) = track
        && let Err(e) = t.sender().replace_track(Some(track)).await
    {
        tracing::warn!(error = %e, "a call's track could not be sent");
    }
    Some(t)
}
