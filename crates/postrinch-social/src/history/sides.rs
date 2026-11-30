//! The providers holding a place's messages, and how far back what is kept
//! of each goes. A channel has one, its host. A private conversation with
//! someone on another provider has two (§7.4): home holds what the person
//! received, the other provider what they sent, each with its own cursors.

use postrinch_ofscp::ofscp_core::{Actor, Authority, DmId};
use postrinch_store::{PlaceCursors, PlaceKind, SocialPlace, Store, StoreResult};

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
    /// Where the page older than those kept starts.
    pub(super) older: Option<String>,
    /// Whether nothing older is there.
    pub(super) complete: bool,
    /// What is kept of it (when each was made, and the id it is kept
    /// under), newest first.
    pub(super) held: Vec<(i64, String)>,
}

impl Side {
    /// The cursors of `place` that are this side's: where the next page
    /// starts, and whether there is none.
    pub(super) fn cursors<'a>(
        &self,
        cursors: &'a mut PlaceCursors,
    ) -> (&'a mut Option<String>, &'a mut bool) {
        if self.sent {
            (&mut cursors.older_sent, &mut cursors.sent_complete)
        } else {
            (&mut cursors.older, &mut cursors.complete)
        }
    }

    /// When the oldest message kept of it was made.
    pub(super) fn oldest(&self) -> Option<i64> {
        self.held.last().map(|(created, _)| *created)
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
        let held = |holder: &Authority| {
            ids.iter()
                .filter(|(_, id)| held_at(&host, id) == *holder)
                .cloned()
                .collect()
        };
        let c = &place.cursors;
        let mut sides = vec![Side {
            holder: host.clone(),
            sent: false,
            older: c.older.clone(),
            complete: c.complete,
            held: held(&host),
        }];
        if let Some(holder) = sent_provider(&place, me) {
            sides.push(Side {
                held: held(&holder),
                holder,
                sent: true,
                older: c.older_sent.clone(),
                complete: c.sent_complete,
            });
        }
        Ok(Some(Self {
            place,
            host,
            target,
            sides,
        }))
    }

    /// Whether a side of it may have older messages.
    pub(super) fn has_older(&self) -> bool {
        self.sides.iter().any(|side| !side.complete)
    }

    /// The time below which messages may be missing: the newest of where
    /// its sides that have older ones go back to. `None` when none has.
    pub(super) fn older_below(&self) -> Option<i64> {
        self.sides
            .iter()
            .filter(|side| !side.complete)
            .map(|side| side.oldest().unwrap_or(i64::MAX))
            .max()
    }

    /// The side to ask next, of those not at their beginning and not among
    /// `empty`: one nothing is kept of, else the one whose messages go
    /// back the least far, as below them the conversation has a gap. `None`
    /// when all are at their beginning.
    pub(super) fn next_side(&self, empty: &[Authority]) -> Option<Side> {
        self.sides
            .iter()
            .filter(|side| !side.complete && !empty.contains(&side.holder))
            .max_by_key(|side| side.oldest().unwrap_or(i64::MAX))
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
