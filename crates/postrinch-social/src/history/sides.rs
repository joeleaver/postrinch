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
        below(&self.asked)
    }

    fn is_complete(&self) -> bool {
        self.asked.is_complete()
    }
}

/// Who holds a place's messages: its host, and each provider with a side
/// of it, with whether that is the side of what the person sent.
struct Holders {
    host: Authority,
    target: Target,
    holders: Vec<(Authority, bool)>,
}

impl Holders {
    /// `None` for a place whose messages can't be asked for.
    fn of(place: &SocialPlace, me: &Actor) -> Option<Self> {
        let (host, target) = match place.kind {
            PlaceKind::Channel => {
                parse_channel_uri(&place.id).map(|at| (at.authority.clone(), Target::Channel(at)))
            }
            PlaceKind::Conversation => DmId::parse(&place.id)
                .ok()
                .map(|dm| (me.domain().clone(), Target::Conversation(dm))),
        }?;
        let mut holders = vec![(host.clone(), false)];
        if let Some(holder) = sent_provider(place, me) {
            holders.push((holder, true));
        }
        Some(Self {
            host,
            target,
            holders,
        })
    }
}

/// [`At::older_below`] of `place` as given, its cursors read already:
/// `None` when its messages can't be asked for. What it says comes of the
/// place alone, so it is always of the cursors it was given.
pub(super) fn older_below(place: &SocialPlace, me: &Actor) -> Option<Option<i64>> {
    let holders = Holders::of(place, me)?.holders;
    Some(floor(
        holders.iter().map(|(_, sent)| place.cursors.side(*sent)),
    ))
}

/// The newest of where `sides` that have older messages go back to.
fn floor<'a>(sides: impl IntoIterator<Item = &'a postrinch_store::Side>) -> Option<i64> {
    sides
        .into_iter()
        .filter(|side| !side.is_complete())
        .map(below)
        .max()
}

/// The time below which a side's messages may be missing.
fn below(side: &postrinch_store::Side) -> i64 {
    side.run().map_or(i64::MAX, |run| run.bottom().at)
}

impl At {
    /// The place `id` of `me`'s account; `None` when it is not here, or is
    /// none whose messages can be asked for.
    pub(super) fn read(store: &Store, me: &Actor, id: &str) -> StoreResult<Option<Self>> {
        let account = me.to_string();
        let Some(place) = store.social_place(&account, id)? else {
            return Ok(None);
        };
        let Some(Holders {
            host,
            target,
            holders,
        }) = Holders::of(&place, me)
        else {
            return Ok(None);
        };
        let ids = store.social_place_message_ids(&account, id)?;
        let sides = holders
            .into_iter()
            .map(|(holder, sent)| Side {
                has_messages: ids.iter().any(|(_, id)| held_at(&host, id) == holder),
                asked: place.cursors.side(sent).clone(),
                holder,
                sent,
            })
            .collect();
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
        floor(self.sides.iter().map(|side| &side.asked))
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
