//! The providers holding a place's messages, and how far back what is kept
//! of each goes. A channel has one, its host. A private conversation with
//! someone on another provider has two (§7.4): home holds what the person
//! received, the other provider what they sent, each with its own cursors.

use postrinch_ofscp::ofscp_core::{Actor, Authority, DmId};
use postrinch_store::{PlaceKind, SocialPlace, Store, StoreResult};

use crate::conversations::sent_provider;
use crate::live::held_at;
use crate::sync::message::Reader;
use crate::uris::{ChannelAt, parse_channel_uri};

/// A place as an ask finds it.
pub(super) struct At {
    pub(super) place: SocialPlace,
    /// The provider its messages are kept against ([`Reader::host`]).
    pub(super) host: Authority,
    pub(super) target: Target,
    sides: Vec<Side>,
}

/// What is asked for its pages.
pub(super) enum Target {
    Channel(ChannelAt),
    Conversation(DmId),
}

/// One provider's messages of a place.
#[derive(Debug, Clone)]
pub(super) struct Side {
    pub(super) holder: Authority,
    /// Whether it is the other person's provider, holding what the person
    /// sent.
    pub(super) sent: bool,
    /// What is known of it.
    pub(super) asked: postrinch_store::Side,
    /// Whether any message of it is here, in its run or not.
    pub(super) has_messages: bool,
}

impl Side {
    /// The time below which its messages may be missing.
    fn below(&self) -> i64 {
        self.asked.run().map_or(i64::MAX, |run| run.bottom().at)
    }

    fn is_complete(&self) -> bool {
        self.asked.is_complete()
    }
}

impl At {
    /// The place `id` of `me`'s account; `None` when it is not here, or is
    /// none whose messages can be asked for.
    pub(super) fn read(store: &Store, me: &Actor, id: &str) -> StoreResult<Option<Self>> {
        let account = me.to_string();
        let Some(place) = store.social_place(&account, id)? else {
            return Ok(None);
        };
        let found = match place.kind {
            PlaceKind::Channel => {
                parse_channel_uri(id).map(|at| (at.authority.clone(), Target::Channel(at)))
            }
            PlaceKind::Conversation => DmId::parse(id)
                .ok()
                .map(|dm| (me.domain().clone(), Target::Conversation(dm))),
        };
        let Some((host, target)) = found else {
            return Ok(None);
        };
        let ids = store.social_place_message_ids(&account, id)?;
        let side = |holder: Authority, sent: bool| Side {
            has_messages: ids.iter().any(|(_, id)| held_at(&host, id) == holder),
            asked: place.cursors.side(sent).clone(),
            holder,
            sent,
        };
        let mut sides = vec![side(host.clone(), false)];
        if let Some(holder) = sent_provider(&place, me) {
            sides.push(side(holder, true));
        }
        Ok(Some(Self {
            place,
            host,
            target,
            sides,
        }))
    }

    /// The providers holding its messages.
    pub(super) fn sides(&self) -> &[Side] {
        &self.sides
    }

    /// Whether a side of it may have older messages.
    pub(super) fn has_older(&self) -> bool {
        self.sides.iter().any(|side| !side.is_complete())
    }

    /// The time below which messages may be missing: the newest of where
    /// its sides that have older ones go back to. `None` when none has.
    pub(super) fn older_below(&self) -> Option<i64> {
        self.sides
            .iter()
            .filter(|side| !side.is_complete())
            .map(Side::below)
            .max()
    }

    /// The side to ask next, of those not at their beginning: one with no
    /// run, else the one whose run goes back the least far, as below it the
    /// conversation has a gap. `None` when all are at their beginning.
    pub(super) fn next_side(&self) -> Option<Side> {
        self.sides
            .iter()
            .filter(|side| !side.is_complete())
            .max_by_key(|side| side.below())
            .cloned()
    }

    /// Who reads the place.
    pub(super) fn reader<'a>(&'a self, me: &'a Actor) -> Reader<'a> {
        Reader {
            account: me,
            place: &self.place.id,
            host: &self.host,
        }
    }
}
