//! The direct calls ringing an account (§9.7), as its home session hears
//! of them. A direct call is hosted by the callee's home, so only home
//! rings; the rings are held in `crate::calls::rings`.
//!
//! `call.ring` starts a ring, and is sent again to each connection that
//! authenticates while the call still rings (§9.7), so a reconnect rings
//! again what still rings. A ring that stopped while the session was down
//! sent its `call.ended` to nobody (§9.2), so each held ring is read again
//! after connecting; one that cannot be read is let go, as the `call.ring`
//! the host sent on authenticating, read after this, holds it again if it
//! still rings.

use postrinch_ofscp::ofscp_core::DmId;
use postrinch_ofscp::ofscp_core::wire::{Call, CallState, ErrorCode};
use postrinch_ofscp::ofscp_core::ws::Event;

use super::LiveEvent;
use super::session::{Context, End, Live, ends_session};
use crate::SocialError;
use crate::calls::RingEnd;
use crate::calls::rings::{IncomingCall, ring_stopped};

impl Live<'_> {
    /// `call.ring`: hold the ring, and tell it if it is new.
    pub(super) fn rang(&self, call: &Call) {
        let Some(ring) = IncomingCall::of(&self.cx.authority, call) else {
            tracing::warn!(provider = %self.cx.authority, call = %call.id, "a ring that is not a ringing direct call");
            return;
        };
        if self.cx.social.rings.rang(&self.cx.key, ring.clone()) {
            self.cx.tell(LiveEvent::Ringing {
                account: self.cx.actor(),
                call: ring,
            });
        }
    }

    /// A direct call's `call.participant` or `call.ended`: the ring it
    /// stops, if it stops one.
    pub(super) fn ring_news(&self, event: &Event) {
        if let Some((call, end)) = ring_stopped(event, self.cx.identity.actor()) {
            self.cx.stop_ring(&call, end);
        }
    }

    /// Read each held ring again from home, after connecting: one that no
    /// longer rings stopped while the session was down. One that cannot be
    /// read is let go too, rather than held when it may have ended: the
    /// host rang this connection again on authenticating for each call
    /// that still rings (§9.7), and those rings are read after this, so
    /// one still ringing is held and told again.
    pub(super) async fn recheck_rings(&self) -> Result<(), End> {
        let held = self.cx.social.rings.of(&self.cx.key);
        if held.is_empty() {
            return Ok(());
        }
        let client = self.cx.client();
        let me = self.cx.identity.actor();
        for ring in held {
            let Ok(dm) = DmId::parse(&ring.dm) else {
                self.cx.stop_ring(&ring.call, RingEnd::Gone);
                continue;
            };
            let read = client.direct_call(&dm).await;
            let end = match self.cx.checked(&client, read).await {
                Ok(call) if call.id.to_string() != ring.call => Some(RingEnd::Gone),
                Ok(call) if call.state == CallState::Ringing => None,
                Ok(call) if call.participants.iter().any(|p| &p.user == me) => {
                    Some(RingEnd::Answered)
                }
                Ok(_) => Some(RingEnd::Gone),
                // §9.7: with no call under the conversation, `404`.
                Err(SocialError::Transport(error))
                    if error.problem().is_some_and(|p| p.is(&ErrorCode::NotFound)) =>
                {
                    Some(RingEnd::Gone)
                }
                Err(error) if ends_session(&error) => return Err(error.into()),
                Err(error) => {
                    tracing::warn!(provider = %self.cx.authority, call = %ring.call, %error, "a ring was not read again; letting it go");
                    Some(RingEnd::Gone)
                }
            };
            if let Some(end) = end {
                self.cx.stop_ring(&ring.call, end);
            }
        }
        Ok(())
    }
}

impl Context {
    /// Stop holding the ring `call`, and tell why, if it was held.
    fn stop_ring(&self, call: &str, end: RingEnd) {
        if self.social.rings.stopped(&self.key, call).is_some() {
            self.tell(LiveEvent::RingEnded {
                account: self.actor(),
                call: call.to_owned(),
                end,
            });
        }
    }

    /// Home's session ended for good: no ring of the account can be
    /// answered from here any more.
    pub(super) fn forget_rings(&self) {
        for ring in self.social.rings.forget(&self.key) {
            self.tell(LiveEvent::RingEnded {
                account: self.actor(),
                call: ring.call,
                end: RingEnd::Gone,
            });
        }
    }
}
