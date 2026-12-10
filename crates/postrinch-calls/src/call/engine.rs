//! The engine behind [`CallMedia`](super::CallMedia): the call's pairs,
//! kept to its participants, and the news that changes them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::{
    CallParticipant, CallTopology, SessionId, Signal, SignalPeer,
};
use postrinch_social::{CallHandle, CallNews};
use rinch_rtc::RtcConfig;
use rinch_rtc::media::LocalTrack;

use super::bridge::{self, Back, Bridge, Out};
use super::camera::{CameraFlow, Video};
use super::ice;
use super::mute_deafen::MuteDeafen;
use super::own_audio::OwnAudio;
use super::pair::{Pair, Work};
use super::view::{Line, Notice};
use crate::{Camera, Microphone, Screen};

pub(crate) struct Engine {
    pub(crate) id: u64,
    pub(crate) handle: CallHandle,
    pub(crate) bridge: Bridge,
    pub(crate) st: RefCell<State>,
    listeners: RefCell<Vec<Box<dyn FnMut()>>>,
    /// Listeners are being called: a change meanwhile calls them again
    /// after, rather than inside themselves.
    telling: Cell<bool>,
    again: Cell<bool>,
}

pub(crate) struct State {
    pub(crate) topology: CallTopology,
    /// Oneself as the host last said.
    pub(crate) me: CallParticipant,
    /// One's mute, deafen and microphone, as asked for and as the device
    /// stands (§9.5).
    pub(crate) audio: OwnAudio<Microphone>,
    pub(crate) camera: CameraFlow,
    pub(crate) cam: Option<Camera>,
    /// One's screen share, in the same order as the camera (§9.5).
    pub(crate) screen: CameraFlow,
    pub(crate) scr: Option<Screen>,
    pub(crate) speaking: Rc<Cell<bool>>,
    /// Everyone else, in the order they joined.
    pub(crate) people: Vec<CallParticipant>,
    pub(crate) pairs: HashMap<SignalPeer, Rc<Pair>>,
    pub(crate) line: Line,
    pub(crate) notices: Vec<Notice>,
    pub(crate) config: RtcConfig,
    /// Updates turning the camera on, sent and not yet answered.
    pub(crate) camera_asks: u32,
    /// Updates turning the screen share on, sent and not yet answered.
    pub(crate) screen_asks: u32,
}

impl Engine {
    pub(crate) fn start(
        handle: CallHandle,
        events: postrinch_social::CallEvents,
        runtime: &tokio::runtime::Handle,
        mic: Option<Microphone>,
        cam: Option<Camera>,
        muted_before_deafening: Option<bool>,
    ) -> Option<Rc<Self>> {
        let id = bridge::next_id();
        let me = handle.me()?;
        let before = muted_before_deafening.unwrap_or(me.muted);
        let asked = MuteDeafen::new(me.muted, me.deafened, before);
        let st = State {
            topology: handle.call().topology,
            audio: OwnAudio::new(asked, mic),
            camera: CameraFlow::off(),
            cam,
            screen: CameraFlow::off_for(Video::Screen),
            scr: None,
            speaking: Rc::default(),
            people: Vec::new(),
            pairs: HashMap::new(),
            line: Line::Up,
            notices: Vec::new(),
            config: ice::config(&handle.ice_servers()),
            camera_asks: 0,
            screen_asks: 0,
            me,
        };
        let bridge = Bridge::start(id, handle.clone(), events, runtime);
        let engine = Rc::new(Self {
            id,
            handle,
            bridge,
            st: RefCell::new(st),
            listeners: RefCell::default(),
            telling: Cell::new(false),
            again: Cell::new(false),
        });
        bridge::register(id, Rc::downgrade(&engine));
        engine.listen_to_mic();
        engine.newcomer();
        engine.told_as_joined();
        engine.watch_mic();
        Some(engine)
    }

    /// Come into the call as its snapshot has it, as a newcomer: offer to
    /// everyone in it (§9.4 *Who offers*), or to the forwarding unit.
    /// Also after a resume that kept nothing, and after a move.
    fn newcomer(self: &Rc<Self>) {
        let pairs: Vec<Rc<Pair>> = self.st.borrow_mut().pairs.drain().map(|(_, p)| p).collect();
        for pair in pairs {
            pair.close();
        }
        self.reread();
        self.own_camera_as_admitted();
        self.own_screen_as_admitted();
        if self.sfu() {
            let pair = Pair::new(SignalPeer::Sfu, true, true, Rc::downgrade(self));
            self.st
                .borrow_mut()
                .pairs
                .insert(SignalPeer::Sfu, pair.clone());
            pair.push(Work::Offer);
        } else {
            let people = self.st.borrow().people.clone();
            for p in &people {
                self.pair_with(p, true).push(Work::Offer);
            }
        }
        self.apply_audio();
    }

    /// Take the call, oneself and the ICE servers from the handle, as the
    /// latest `call.joined` has them.
    fn reread(&self) {
        let call = self.handle.call();
        let mut st = self.st.borrow_mut();
        // The snapshot holds this participation while the call goes on;
        // without it, oneself stays as last known until the call's end.
        let me = self.handle.me().unwrap_or_else(|| st.me.clone());
        st.topology = call.topology;
        st.config = ice::config(&self.handle.ice_servers());
        let mut people: Vec<CallParticipant> = call
            .participants
            .into_iter()
            .filter(|p| p.session != me.session)
            .collect();
        people.sort_by(|a, b| order(a).cmp(&order(b)));
        st.people = people;
        st.me = me;
    }

    pub(crate) fn sfu(&self) -> bool {
        self.st.borrow().topology == CallTopology::Sfu
    }

    /// The pair with participant `p` in `mesh`, made if there is none:
    /// polite if one joined before them (§9.4), and opening the
    /// negotiation if `opener`.
    fn pair_with(self: &Rc<Self>, p: &CallParticipant, opener: bool) -> Rc<Pair> {
        let key = SignalPeer::Session(p.session.clone());
        if let Some(pair) = self.st.borrow().pairs.get(&key) {
            return pair.clone();
        }
        let polite = order(&self.st.borrow().me) < order(p);
        let pair = Pair::new(key.clone(), polite, opener, Rc::downgrade(self));
        self.st.borrow_mut().pairs.insert(key, pair.clone());
        pair
    }

    /// Something came back from the call's socket. Once the call is over
    /// for us, nothing that comes changes it: a late resume or join would
    /// otherwise bring back state, and pairs no one uses.
    pub(crate) fn back(self: &Rc<Self>, back: Back) {
        if self.ended() {
            return;
        }
        match back {
            Back::News(news) => self.news(news),
            Back::Updated(change, answer) => self.updated(change, answer),
            Back::Over => {
                // The news stopped without an end: the engine behind the
                // call is gone.
                let why = "The call stopped answering.".to_owned();
                self.end(postrinch_social::CallEnd::Lost(why));
            }
        }
        self.changed();
    }

    /// Whether the call is over for us.
    pub(crate) fn ended(&self) -> bool {
        matches!(self.st.borrow().line, Line::Ended(_))
    }

    fn news(self: &Rc<Self>, news: CallNews) {
        match news {
            CallNews::Joined(p) => self.joined(p),
            CallNews::Updated {
                participant,
                resumed,
                ..
            } => self.participant_updated(participant, resumed),
            CallNews::Left { participant, .. } => self.left(&participant.session),
            CallNews::Signal { from, signal, .. } => self.signalled(from, signal),
            CallNews::SignalRefused(why) => {
                tracing::debug!(%why, "a call signal was refused");
            }
            CallNews::Moved(_) => self.newcomer(),
            CallNews::Dropped { .. } => self.st.borrow_mut().line = Line::Down,
            CallNews::Resumed { kept, .. } => {
                self.st.borrow_mut().line = Line::Up;
                if kept {
                    self.lead()
                } else {
                    self.newcomer()
                }
                self.resend_own();
            }
            CallNews::Ended(end) => self.end(end),
        }
    }

    fn joined(self: &Rc<Self>, p: CallParticipant) {
        if p.session == self.st.borrow().me.session {
            return;
        }
        self.left(&p.session);
        if !self.sfu() {
            // A later joiner offers: wait for it (§9.4).
            self.pair_with(&p, false);
        }
        let mut st = self.st.borrow_mut();
        st.people.push(p);
        st.people.sort_by(|a, b| order(a).cmp(&order(b)));
        drop(st);
        self.apply_audio();
    }

    fn participant_updated(self: &Rc<Self>, p: CallParticipant, resumed: bool) {
        let mine = p.session == self.st.borrow().me.session;
        if mine {
            // Only one's own updates change one's camera here; the host
            // holding it off comes as a snapshot (a resume or a move). A
            // camera turned on since this news was sent stays on.
            self.st.borrow_mut().me = p;
        } else {
            let mut st = self.st.borrow_mut();
            if let Some(held) = st.people.iter_mut().find(|q| q.session == p.session) {
                *held = p.clone();
            }
            let pair = st.pairs.get(&SignalPeer::Session(p.session)).cloned();
            drop(st);
            // Their line came back: follow their lead (§9.3).
            if resumed && let Some(pair) = pair {
                pair.push(Work::Follow);
            }
        }
        self.apply_audio();
    }

    /// `session` left, or is gone from a snapshot: its connection closes
    /// and its media stops (§9.5 *Ended sessions*).
    fn left(&self, session: &SessionId) {
        let mut st = self.st.borrow_mut();
        st.people.retain(|p| &p.session != session);
        let pair = st.pairs.remove(&SignalPeer::Session(session.clone()));
        drop(st);
        if let Some(pair) = pair {
            pair.close();
        }
    }

    /// A signal for one of the pairs. In `mesh`, one from a session that
    /// is not a participant is not answered (§9.5 *Ended sessions*).
    fn signalled(&self, from: SignalPeer, signal: Signal) {
        let pair = {
            let st = self.st.borrow();
            let known = match &from {
                SignalPeer::Sfu => st.topology == CallTopology::Sfu,
                SignalPeer::Session(s) => st.people.iter().any(|p| &p.session == s),
            };
            known.then(|| st.pairs.get(&from).cloned()).flatten()
        };
        match pair {
            Some(pair) => pair.push(Work::Signal(signal)),
            None => tracing::debug!(?from, "a call signal from no peer of ours"),
        }
    }

    /// One's line came back to the same participation: lead every pair
    /// back to one connection (§9.3 *Reconnecting*), with whoever the
    /// snapshot has.
    fn lead(self: &Rc<Self>) {
        let before: Vec<SessionId> = self
            .st
            .borrow()
            .people
            .iter()
            .map(|p| p.session.clone())
            .collect();
        self.reread();
        let people = self.st.borrow().people.clone();
        for gone in before
            .iter()
            .filter(|s| !people.iter().any(|p| &p.session == *s))
        {
            let pair = self
                .st
                .borrow_mut()
                .pairs
                .remove(&SignalPeer::Session(gone.clone()));
            if let Some(pair) = pair {
                pair.close();
            }
        }
        self.own_camera_as_admitted();
        self.own_screen_as_admitted();
        if self.sfu() {
            let pair = self.st.borrow().pairs.get(&SignalPeer::Sfu).cloned();
            match pair {
                Some(pair) => pair.push(Work::Lead),
                None => self.newcomer(),
            }
        } else {
            for p in &people {
                self.pair_with(p, true).push(Work::Lead);
            }
        }
        self.apply_audio();
    }

    /// The call is over for us: every connection closes and the devices
    /// are let go, also when the call ended only because the connection
    /// did: nothing is held for joining it again, which opens them anew.
    pub(crate) fn end(&self, end: postrinch_social::CallEnd) {
        let mut st = self.st.borrow_mut();
        st.line = Line::Ended(end);
        let pairs: Vec<Rc<Pair>> = st.pairs.drain().map(|(_, p)| p).collect();
        let mic = st.audio.end();
        st.cam = None;
        st.camera = CameraFlow::off();
        let screen = st.scr.take();
        st.screen = CameraFlow::off_for(Video::Screen);
        drop(st);
        drop(mic);
        drop(screen);
        for pair in pairs {
            pair.close();
        }
    }

    pub(crate) fn send(&self, out: Out) {
        self.bridge.send(out);
    }

    pub(crate) fn signal(&self, to: SignalPeer, signal: Signal) {
        self.send(Out::Signal(to, signal));
    }

    pub(crate) fn config(&self) -> RtcConfig {
        self.st.borrow().config.clone()
    }

    pub(crate) fn mic_track(&self) -> Option<LocalTrack> {
        self.st.borrow().audio.mic().map(|m| m.track().clone())
    }

    /// The camera's track while it may be sent: on, and acknowledged.
    pub(crate) fn camera_track(&self) -> Option<LocalTrack> {
        let st = self.st.borrow();
        st.cam
            .as_ref()
            .filter(|_| st.camera.sending())
            .map(|c| c.track().clone())
    }

    /// The shared screen's track while it may be sent: on, and
    /// acknowledged.
    pub(crate) fn screen_track(&self) -> Option<LocalTrack> {
        let st = self.st.borrow();
        st.scr
            .as_ref()
            .filter(|_| st.screen.sending())
            .map(|s| s.track().clone())
    }

    /// One's `video` track while it may be sent.
    pub(crate) fn video_track(&self, video: Video) -> Option<LocalTrack> {
        match video {
            Video::Camera => self.camera_track(),
            Video::Screen => self.screen_track(),
        }
    }

    pub(crate) fn pairs(&self) -> Vec<Rc<Pair>> {
        self.st.borrow().pairs.values().cloned().collect()
    }

    pub(crate) fn on_change(&self, f: Box<dyn FnMut()>) {
        self.listeners.borrow_mut().push(f);
    }

    /// Tell the window the call changed. Listeners may read the view and
    /// act; a change they make tells them again, after.
    pub(crate) fn changed(&self) {
        if self.telling.replace(true) {
            self.again.set(true);
            return;
        }
        loop {
            self.again.set(false);
            let mut listeners = std::mem::take(&mut *self.listeners.borrow_mut());
            for listener in &mut listeners {
                listener();
            }
            let mut held = self.listeners.borrow_mut();
            let added = std::mem::take(&mut *held);
            *held = listeners;
            held.extend(added);
            drop(held);
            if !self.again.get() {
                break;
            }
        }
        self.telling.set(false);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        bridge::unregister(self.id);
        for pair in self.st.get_mut().pairs.values() {
            pair.close();
        }
    }
}

/// The order participants joined in: earlier first, ties by session, the
/// same on every side of a pair.
fn order(p: &CallParticipant) -> (postrinch_ofscp::ofscp_core::wire::Timestamp, &SessionId) {
    (p.joined_at, &p.session)
}
