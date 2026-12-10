//! Where a place's calls are hosted (§9.1, §9.7), and what that host
//! offers.
//!
//! A call channel's call is hosted by the channel's provider. A private
//! conversation's direct call is hosted by the callee's home provider
//! (§9.7 *The host*): calling someone goes to their provider, and a ring
//! comes from one's own. Either person may be the callee, so a call
//! going in a conversation may be at either home: both are read, and the
//! one with the call is where it is joined.

use std::sync::Arc;

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::{
    Call, CallSnapshot, CallState, CallsCapabilities, ErrorCode,
};
use postrinch_ofscp::ofscp_core::ws::CallTarget;
use postrinch_ofscp::ofscp_core::{Actor, Authority, DmId};
use postrinch_ofscp::{Endpoint, Identity};
use postrinch_store::PlaceKind;

use crate::conversations::counterparty;
use crate::uris::parse_channel_uri;
use crate::{Social, SocialError, SocialResult, parse_actor};

/// Where a place's calls are hosted, and what the host offers there.
#[derive(Debug, Clone, PartialEq)]
pub struct CallPlace {
    /// The host's domain.
    pub host: String,
    /// Whether the place is a private conversation, whose calls ring
    /// (§9.7), rather than a call channel.
    pub direct: bool,
    /// The host's `capabilities.calls` (§9.1); `None` when it hosts no
    /// calls.
    pub calls: Option<CallsCapabilities>,
}

impl CallPlace {
    /// Whether the host takes this place's calls: it hosts calls at all,
    /// and direct calls for a conversation (`directCalls`, §9.1).
    pub fn takes_calls(&self) -> bool {
        match &self.calls {
            None => false,
            Some(calls) if self.direct => calls.direct_calls == Some(true),
            Some(_) => true,
        }
    }
}

/// A place's call, resolved for an account: who joins, where, and what.
pub(crate) struct Resolved {
    pub identity: Arc<Identity>,
    pub host: Authority,
    pub target: CallTarget,
    pub place: CallPlace,
}

impl Social {
    /// Where `place`'s calls are hosted for `actor`'s account, and what the
    /// host offers. `place` is a call channel's URI or a private
    /// conversation's id, as places are kept.
    pub async fn call_place(&self, actor: &str, place: &str) -> SocialResult<CallPlace> {
        Ok(self.resolve_call(actor, place).await?.place)
    }

    /// The call going in `place`, as its host has it now: the call
    /// [`Social::join_call`] would join. `None` when there is none.
    pub async fn read_call(&self, actor: &str, place: &str) -> SocialResult<Option<Call>> {
        let resolved = self.resolve_call(actor, place).await?;
        let client = self.client(&resolved.identity, &resolved.host);
        let read = read_target(&client, &resolved.target).await;
        self.checked(&resolved.identity, &client, read).await
    }

    /// Resolve `place`'s call for `actor`'s account, reading the host's
    /// capabilities.
    pub(crate) async fn resolve_call(&self, actor: &str, place: &str) -> SocialResult<Resolved> {
        let actor = parse_actor(actor)?;
        let account = self.account(&actor).await?;
        let identity = self.identity(&account).await?;
        let (host, target, direct) = match parse_channel_uri(place) {
            Some(at) => {
                let target = CallTarget::Channel {
                    group_id: at.group,
                    channel_id: at.channel,
                };
                (at.authority, target, false)
            }
            None => {
                let (with, dm_id) = self.conversation(&account.actor, &actor, place).await?;
                let (host, to) = self.direct_host(&identity, with, &dm_id).await?;
                (host, CallTarget::Direct { dm_id, to }, true)
            }
        };
        let calls = self.calls_offered(&host).await?;
        let place = CallPlace {
            host: host.to_string(),
            direct,
            calls,
        };
        Ok(Resolved {
            identity,
            host,
            target,
            place,
        })
    }

    /// Where the direct call of the conversation `dm` with `with` is
    /// hosted, and the `to` its `call.join` names (§9.7): at either home,
    /// as [`home_of`] chooses. A call at one's own home rings oneself, so
    /// it is joined without `to`.
    async fn direct_host(
        &self,
        identity: &Arc<Identity>,
        with: Actor,
        dm: &DmId,
    ) -> SocialResult<(Authority, Option<Actor>)> {
        let theirs = with.domain().clone();
        let own = identity.actor().domain().clone();
        if own == theirs {
            return Ok((theirs, Some(with)));
        }
        let (at_theirs, at_own) = tokio::join!(
            self.direct_call_at(identity, &theirs, dm),
            self.direct_call_at(identity, &own, dm),
        );
        let state = |read: SocialResult<Option<Call>>| read.map(|call| call.map(|c| c.state));
        let me_lower = identity.actor().to_string().as_bytes() < with.to_string().as_bytes();
        Ok(match home_of(state(at_theirs), state(at_own), me_lower)? {
            Home::Own => (own, None),
            Home::Theirs => (theirs, Some(with)),
        })
    }

    /// The direct call `host` has in `dm`, read as `identity`.
    async fn direct_call_at(
        &self,
        identity: &Arc<Identity>,
        host: &Authority,
        dm: &DmId,
    ) -> SocialResult<Option<Call>> {
        let client = self.client(identity, host);
        let target = CallTarget::Direct {
            dm_id: dm.clone(),
            to: None,
        };
        let read = read_target(&client, &target).await;
        self.checked(identity, &client, read).await
    }

    /// The other person of a private conversation kept for the account,
    /// and its `dmId`.
    async fn conversation(
        &self,
        account: &str,
        me: &Actor,
        place: &str,
    ) -> SocialResult<(Actor, DmId)> {
        let no_place = || SocialError::NoPlace {
            actor: account.to_owned(),
            place: place.to_owned(),
        };
        let (name, id) = (account.to_owned(), place.to_owned());
        let kept = self
            .blocking(move |store| store.social_place(&name, &id))
            .await?
            .filter(|kept| kept.kind == PlaceKind::Conversation)
            .ok_or_else(no_place)?;
        let with = counterparty(&kept, me).ok_or_else(no_place)?;
        let dm_id = DmId::parse(place).map_err(|_| no_place())?;
        Ok((with, dm_id))
    }

    /// The calls `host` offers, from its discovery document (§9.1), read
    /// now: a provider may start or stop hosting calls at any time.
    async fn calls_offered(&self, host: &Authority) -> SocialResult<Option<CallsCapabilities>> {
        let provider = self.transport.provider(Endpoint::new(host.clone()));
        let discovery = provider.discover().await?;
        Ok(discovery.capabilities.calls)
    }
}

/// Which person's home a conversation's direct call is joined at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Home {
    /// The other person's: the call going there, or a call anew, which
    /// rings them.
    Theirs,
    /// One's own: the call going there rings oneself.
    Own,
}

/// Choose the home from the state of the call each has (`None`: no call
/// there), read at once; `me_lower` when one's own ref sorts below the
/// other person's (§2.2, byte order).
///
/// - A call at one home only is joined there, even when the other could
///   not be read: the call that answered is the one going.
/// - A call at both (each called the other at once): the `active` one;
///   both ringing (or both active), the one glare keeps (§9.7 *Glare*),
///   the call the person whose ref sorts higher started, at the other's
///   home. So the lower one joins at its own home, answering.
/// - No call at either: a call anew, at theirs. A home that could not be
///   read then fails the choice, as a call may be ringing there.
fn home_of<E>(
    theirs: Result<Option<CallState>, E>,
    own: Result<Option<CallState>, E>,
    me_lower: bool,
) -> Result<Home, E> {
    match (theirs, own) {
        (Ok(Some(there)), Ok(Some(here))) => Ok(match (there, here) {
            (CallState::Active, CallState::Ringing) => Home::Theirs,
            (CallState::Ringing, CallState::Active) => Home::Own,
            _ if me_lower => Home::Own,
            _ => Home::Theirs,
        }),
        (Ok(Some(_)), Ok(None) | Err(_)) => Ok(Home::Theirs),
        (Ok(None) | Err(_), Ok(Some(_))) => Ok(Home::Own),
        (Ok(None), Ok(None)) => Ok(Home::Theirs),
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}

/// Refuse a place whose host does not take its calls.
pub(crate) fn offered(place: &CallPlace) -> SocialResult<()> {
    if place.takes_calls() {
        return Ok(());
    }
    Err(SocialError::NoCalls {
        provider: place.host.clone(),
        direct: place.direct,
    })
}

/// The call going at `target` as `client`'s host has it, read over REST
/// (§9.2): `None` when a call channel has none (`inactive`), or when a
/// conversation has none there (§9.7: `404`).
pub(crate) async fn read_target(
    client: &Client,
    target: &CallTarget,
) -> postrinch_ofscp::Result<Option<Call>> {
    match target {
        CallTarget::Channel {
            group_id,
            channel_id,
        } => match client.channel_call(group_id, channel_id).await? {
            CallSnapshot::Call(call) => Ok(Some(*call)),
            CallSnapshot::Inactive => Ok(None),
        },
        CallTarget::Direct { dm_id, .. } => match client.direct_call(dm_id).await {
            Ok(call) => Ok(Some(call)),
            Err(error) if error.problem().is_some_and(|p| p.is(&ErrorCode::NotFound)) => Ok(None),
            Err(error) => Err(error),
        },
    }
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
