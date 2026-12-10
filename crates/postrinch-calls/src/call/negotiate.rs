//! A pair's negotiation: perfect negotiation (§9.4) with the rules of
//! §9.3 for initial offers, answers from a new connection, and leading or
//! following a pair back after a resume.

use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::{IceCandidate as WireCandidate, Signal, TrackLabel};
use rinch_rtc::{Description, PeerState, SignalingState};

use super::pair::{Labels, Pair, Work};
use super::{media, sdp};

impl Pair {
    /// Do `work` after everything given before it.
    pub(crate) fn push(self: &Rc<Self>, work: Work) {
        if self.closed.get() {
            return;
        }
        self.work.borrow_mut().push_back(work);
        if self.running.replace(true) {
            return;
        }
        let pair = self.clone();
        rinch_core::unowned(|| {
            rinch_core::spawn_local(async move {
                loop {
                    let next = pair.work.borrow_mut().pop_front();
                    let Some(next) = next else { break };
                    if !pair.closed.get() {
                        pair.step(next).await;
                    }
                }
                pair.running.set(false);
            })
        });
    }

    async fn step(self: &Rc<Self>, work: Work) {
        match work {
            Work::Offer => self.offer().await,
            Work::Signal(Signal::Offer { sdp, tracks }) => self.offered(sdp, tracks).await,
            Work::Signal(Signal::Answer { sdp, tracks }) => self.answered(sdp, tracks).await,
            Work::Signal(Signal::Ice { candidate }) => self.ice(candidate),
            Work::Lead => self.lead().await,
            Work::Follow => self.follow().await,
            Work::Restart => self.restart().await,
            Work::Attach => {
                if media::attach(self).await {
                    self.offer().await;
                }
            }
            Work::Stop(video, done) => {
                media::stop_video(self, video).await;
                let _ = done.send(());
            }
        }
    }

    /// Offer, if this side may: not while an offer of ours is out, nor
    /// while following a resume (then it is due later), nor first to a
    /// peer that offers first (§9.4 *Who offers*).
    async fn offer(self: &Rc<Self>) {
        let generation = {
            let mut talk = self.talk.borrow_mut();
            if talk.offering || talk.waiting {
                talk.renegotiate = true;
                return;
            }
            match talk.conn.as_ref() {
                Some(c) => Some(c.generation),
                None if talk.opener => None,
                None => return,
            }
        };
        let generation = match generation {
            Some(g) => g,
            None => match self.new_conn().await {
                Some(g) => g,
                None => return,
            },
        };
        let pc = {
            let mut talk = self.talk.borrow_mut();
            let restart = std::mem::take(&mut talk.restart);
            talk.renegotiate = false;
            let Some(conn) = talk.conn.as_mut() else {
                return;
            };
            if conn.pc.signaling_state() != SignalingState::Stable {
                talk.renegotiate = true;
                return;
            }
            if restart {
                conn.pc.restart_ice();
            }
            conn.ready = false;
            conn.settle();
            conn.pc.clone()
        };
        let offer = pc.create_offer().await;
        if !self.current(generation) {
            return;
        }
        let offer = match offer {
            Ok(offer) => offer,
            Err(e) => {
                tracing::warn!(error = %e, "a call's offer could not be made");
                return;
            }
        };
        self.talk.borrow_mut().offering = true;
        let tracks = self.own_labels();
        self.send(Signal::Offer {
            sdp: offer.sdp,
            tracks,
        });
        self.release_candidates(generation);
    }

    /// The peer's offer: answered, ignored, or answered on a new
    /// connection, as §9.3 and §9.4 say.
    async fn offered(self: &Rc<Self>, sdp: String, tracks: Vec<TrackLabel>) {
        let session = sdp::session_id(&sdp);
        let fresh = {
            let mut talk = self.talk.borrow_mut();
            // A rejoiner ignores the peer's offers until its answer is
            // applied, whatever its role (§9.3 *Reconnecting*).
            if talk.leading {
                talk.ignoring = true;
                return;
            }
            let remote = talk.conn.as_ref().map(|c| c.remote_session.clone());
            let initial = match &remote {
                None => true,
                Some(None) => true,
                Some(Some(held)) => Some(held) != session.as_ref(),
            };
            if initial {
                // Two initial offers crossing: the roles decide.
                let crossing = matches!(remote, Some(None)) && talk.offering;
                if crossing && !self.polite {
                    talk.ignoring = true;
                    return;
                }
            } else if talk.offering {
                // A collision on renegotiation: the impolite side ignores
                // the offer; the polite one rolls its own back (applying
                // the remote offer does) and offers again after.
                if !self.polite {
                    talk.ignoring = true;
                    return;
                }
                talk.offering = false;
                talk.renegotiate = true;
            }
            talk.ignoring = false;
            initial
        };
        let generation = if fresh {
            // An initial offer beats a renegotiation: a new connection
            // answers it.
            match self.new_conn().await {
                Some(g) => g,
                None => return,
            }
        } else {
            match self.talk.borrow().conn.as_ref() {
                Some(c) => c.generation,
                None => return,
            }
        };
        self.answer_offer(generation, sdp, session, tracks).await;
    }

    /// Apply the peer's offer to connection `generation` and answer it.
    async fn answer_offer(
        self: &Rc<Self>,
        generation: u64,
        sdp: String,
        session: Option<String>,
        tracks: Vec<TrackLabel>,
    ) {
        let Some(pc) = self.talk.borrow().conn.as_ref().map(|c| c.pc.clone()) else {
            return;
        };
        let before = self.set_labels(tracks);
        let applied = pc.set_remote_description(Description::offer(sdp)).await;
        if !self.current(generation) {
            return;
        }
        if let Err(e) = applied {
            self.put_back_labels(before);
            tracing::warn!(error = %e, "a call's offer could not be applied");
            return;
        }
        if let Some(conn) = self.talk.borrow_mut().conn.as_mut() {
            conn.remote_session = session;
            conn.ready = false;
            conn.settle();
        }
        let answer = pc.create_answer().await;
        if !self.current(generation) {
            return;
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => {
                tracing::warn!(error = %e, "a call's answer could not be made");
                return;
            }
        };
        let tracks = self.own_labels();
        self.send(Signal::Answer {
            sdp: answer.sdp,
            tracks,
        });
        self.release_candidates(generation);
        let due = {
            let mut talk = self.talk.borrow_mut();
            // A follower may offer again once the leader's offer is
            // answered (§9.3).
            talk.waiting = false;
            std::mem::take(&mut talk.renegotiate)
        };
        self.tracks_changed();
        if due || self.unnegotiated() {
            self.offer().await;
        }
    }

    /// The peer's answer: applied, passed over as stale, or, from a new
    /// connection of the peer's, met with a new connection and an initial
    /// offer (§9.3 *Initial offers*).
    async fn answered(self: &Rc<Self>, sdp: String, tracks: Vec<TrackLabel>) {
        let session = sdp::session_id(&sdp);
        let expected = {
            let mut talk = self.talk.borrow_mut();
            if session
                .as_ref()
                .is_some_and(|s| talk.closed_sessions.contains(s))
            {
                return;
            }
            let Some(conn) = talk.conn.as_ref() else {
                return;
            };
            if conn
                .remote_session
                .as_ref()
                .is_some_and(|held| Some(held) != session.as_ref())
            {
                talk.offering = false;
                None
            } else if !talk.offering {
                return;
            } else {
                Some((conn.generation, conn.pc.clone()))
            }
        };
        let Some((generation, pc)) = expected else {
            // From a new connection of the peer's, which ours can't
            // continue: a new one of ours offers to it.
            if self.new_conn().await.is_some() {
                self.offer().await;
            }
            return;
        };
        let before = self.set_labels(tracks);
        let applied = pc.set_remote_description(Description::answer(sdp)).await;
        if !self.current(generation) {
            return;
        }
        if let Err(e) = applied {
            // Rejected: stale, changing nothing. Keep waiting for the
            // answer to our offer (§9.3 *Initial offers*).
            self.put_back_labels(before);
            tracing::debug!(error = %e, "a call's answer was passed over");
            return;
        }
        let due = {
            let mut talk = self.talk.borrow_mut();
            if let Some(conn) = talk.conn.as_mut() {
                conn.remote_session = session;
            }
            talk.offering = false;
            talk.ignoring = false;
            talk.leading = false;
            talk.closed_sessions.clear();
            std::mem::take(&mut talk.renegotiate)
        };
        self.tracks_changed();
        if due || self.unnegotiated() {
            self.offer().await;
        }
    }

    /// A candidate of the peer's. One for a connection with no remote
    /// description, or following an offer that was ignored, belongs to a
    /// connection closed or an offer passed over: dropped (§9.3).
    fn ice(&self, candidate: WireCandidate) {
        let talk = self.talk.borrow();
        if talk.ignoring {
            return;
        }
        let Some(conn) = talk.conn.as_ref() else {
            return;
        };
        if conn.remote_session.is_none() {
            return;
        }
        conn.pc.add_ice_candidate(sdp::from_wire(candidate));
    }

    /// Lead the pair back after one's own resume (§9.3): restart ICE on a
    /// connection that is `stable`; close any other and offer from a new
    /// one.
    async fn lead(self: &Rc<Self>) {
        let stable = {
            let mut talk = self.talk.borrow_mut();
            talk.leading = true;
            talk.opener = true;
            talk.waiting = false;
            talk.ignoring = false;
            talk.closed_sessions.clear();
            let stable = !talk.offering
                && talk.conn.as_ref().is_some_and(|c| {
                    c.remote_session.is_some() && c.pc.signaling_state() == SignalingState::Stable
                });
            if stable {
                talk.restart = true;
            }
            stable
        };
        if !stable && self.new_conn().await.is_none() {
            return;
        }
        self.offer().await;
    }

    /// Follow the peer's lead after its resume (§9.3): drop any
    /// negotiation in progress, close a connection that has no remote
    /// description, and offer nothing until its offer is answered.
    async fn follow(self: &Rc<Self>) {
        let rollback = {
            let mut talk = self.talk.borrow_mut();
            talk.leading = false;
            talk.closed_sessions.clear();
            talk.ignoring = false;
            talk.waiting = true;
            if std::mem::take(&mut talk.offering) {
                talk.renegotiate = true;
            }
            match talk.conn.as_ref() {
                Some(c) if c.remote_session.is_none() => {
                    c.pc.close();
                    talk.conn = None;
                    None
                }
                Some(c) if c.pc.signaling_state() == SignalingState::HaveLocalOffer => {
                    Some((c.generation, c.pc.clone()))
                }
                _ => None,
            }
        };
        if let Some((generation, pc)) = rollback {
            let rolled = pc.set_remote_description(Description::rollback()).await;
            if let Err(e) = rolled
                && self.current(generation)
            {
                tracing::warn!(error = %e, "a call's offer could not be rolled back");
            }
        }
    }

    /// The connection failed: restart ICE with a new offer (§9.4
    /// *Renegotiation*), unless it has come back meanwhile.
    async fn restart(self: &Rc<Self>) {
        let failed = {
            let mut talk = self.talk.borrow_mut();
            let failed = talk
                .conn
                .as_ref()
                .is_some_and(|c| c.pc.state() == PeerState::Failed);
            if failed {
                talk.restart = true;
            }
            failed
        };
        if failed {
            self.offer().await;
        }
    }

    /// Take the peer's `tracks` labels from the description about to be
    /// applied, before it is: a track it brings surfaces as it applies,
    /// and is someone's by them. What they replaced is given back, to be
    /// put back if the description is not applied
    /// ([`Self::put_back_labels`]).
    fn set_labels(&self, tracks: Vec<TrackLabel>) -> Labels {
        let labels = tracks.into_iter().map(|l| (l.mid.clone(), l)).collect();
        std::mem::replace(&mut *self.labels.borrow_mut(), labels)
    }

    /// The description the labels came with was not applied: the
    /// connection is as it was, and so are its labels.
    fn put_back_labels(&self, before: Labels) {
        *self.labels.borrow_mut() = before;
    }

    /// The labels may name other owners now: playback and the window
    /// follow.
    fn tracks_changed(&self) {
        if let Some(engine) = self.engine.upgrade() {
            engine.audio_changed();
        }
    }
}
