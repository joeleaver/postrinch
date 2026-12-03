//! Which of a place's messages made in the same instant comes first.
//!
//! When a message was made does not always say: providers give whole
//! seconds, or milliseconds, and a busy place has several messages in one.
//! Ids say nothing of order either: a provider's ids are its own, and
//! numeric ones sort the wrong way as text ("10" before "9"). A message's
//! [`SocialMessage::seq`](super::SocialMessage::seq) does: among those of
//! its place and instant, least first, the order its provider gave them,
//! else the order they were kept in.
//!
//! A provider gives an order in two ways: its pages list messages in its
//! timeline's order (§7.2), and its live events come in the order things
//! happened. So a message that arrives alone comes after those of its
//! instant ([`Arrival::Newest`]); one of an older page, scrolling back,
//! before them ([`Arrival::Oldest`]); and once a page is kept, its own
//! messages of one instant are put in the page's order
//! ([`Store::order_ties`]).

use std::collections::{BTreeMap, HashMap};

use rhypedb_engine::CompareOp;

use super::messages::MESSAGE;
use super::{KEY, scoped};
use crate::codec::{Fields, FieldsBuilder};
use crate::keys::SEP;
use crate::{Store, StoreResult};

/// Where a message not kept before comes among those of its instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrival {
    /// After them: it came live, or with the newest page.
    Newest,
    /// Before them: it came with a page older than what is kept.
    Oldest,
}

impl Store {
    /// The `seq` a message of the place whose key is `place`, made at
    /// `created` and not kept before, takes when it arrives as `arrival`
    /// says.
    pub(super) fn seq_of_new(
        &self,
        place: &str,
        created: i64,
        arrival: Arrival,
    ) -> StoreResult<i64> {
        let mut seqs = Vec::new();
        for scalars in self.same_instant(place, created)? {
            seqs.push(scalars.i64("seq")?);
        }
        Ok(match arrival {
            Arrival::Newest => seqs.into_iter().max().map_or(0, |s| s + 1),
            Arrival::Oldest => seqs.into_iter().min().map_or(0, |s| s - 1),
        })
    }

    /// [`Store::order_ties`], once a page of a place's messages kept by
    /// [`Store::put_social_message`] is all kept.
    pub fn order_social_ties(
        &self,
        account: &str,
        place: &str,
        page: &[(i64, String)],
    ) -> StoreResult<()> {
        self.social_locked(|| self.order_ties(account, place, page).map(drop))
    }

    /// Put the messages of a page of a place made in one instant in the
    /// page's order among themselves: `page` is the page's messages oldest
    /// first, as their provider gave them, by when each was made and its
    /// id. Others of that instant keep their places; a message of the page
    /// that is not here is passed over. Returns the messages whose `seq`
    /// changed, by id, with the new one. The social lock must be held.
    pub(crate) fn order_ties(
        &self,
        account: &str,
        place: &str,
        page: &[(i64, String)],
    ) -> StoreResult<HashMap<String, i64>> {
        let mut instants: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
        for (created, id) in page {
            instants.entry(*created).or_default().push(id);
        }
        let place = scoped(account, place);
        let prefix = format!("{place}{SEP}");
        let mut moved = HashMap::new();
        for (created, ids) in instants.into_iter().filter(|(_, ids)| ids.len() > 1) {
            // What is here of the page's messages of this instant, by id.
            let mut here: HashMap<String, (u64, i64)> = HashMap::new();
            for scalars in self.same_instant(&place, created)? {
                let key = scalars.str(KEY)?;
                if let Some(id) = key.strip_prefix(&prefix) {
                    here.insert(id.to_owned(), (scalars.id(), scalars.i64("seq")?));
                }
            }
            let members: Vec<(&str, u64, i64)> = ids
                .into_iter()
                .filter_map(|id| here.get(id).map(|&(object, seq)| (id, object, seq)))
                .collect();
            // The places they hold, handed out again in the page's order.
            let mut slots: Vec<i64> = members.iter().map(|&(_, _, seq)| seq).collect();
            slots.sort_unstable();
            for ((id, object, seq), slot) in members.into_iter().zip(slots) {
                if seq != slot {
                    let fields = FieldsBuilder::new().i64("seq", slot).build();
                    self.db_update(MESSAGE, object, fields)?;
                    moved.insert(id.to_owned(), slot);
                }
            }
        }
        if !moved.is_empty() {
            self.timelines.forget(&place);
        }
        Ok(moved)
    }

    /// The messages of the place whose key is `place` made at `created`.
    fn same_instant(&self, place: &str, created: i64) -> StoreResult<Vec<Fields>> {
        let found = self
            .db
            .filter_scan(MESSAGE, "created", CompareOp::Eq, created, None)?;
        let mut here = Vec::new();
        for object in found {
            let scalars = Fields::new(MESSAGE, object);
            if scalars.str("place")? == place {
                here.push(scalars);
            }
        }
        Ok(here)
    }

    /// From format 6 (a format 5 store comes through it), whose messages
    /// had no `seq`: each takes its place among its place's messages of its
    /// instant in the order earlier formats showed them, by key as text, so
    /// that nothing the person saw moves. Not the order they were kept in:
    /// they kept an older page newest first, so that order is the page's
    /// backwards. The next page its
    /// provider gives puts them right ([`Store::order_ties`]). Safe to run
    /// again: it gives each the same `seq` again.
    pub(crate) fn order_kept_ties(&self) -> StoreResult<()> {
        let mut instants: HashMap<(String, i64), Vec<(String, u64)>> = HashMap::new();
        for object in self
            .db
            .scan_type_projected(MESSAGE, &[KEY, "place", "created"])?
        {
            let scalars = Fields::new(MESSAGE, object);
            instants
                .entry((scalars.str("place")?, scalars.datetime("created")?))
                .or_default()
                .push((scalars.str(KEY)?, scalars.id()));
        }
        for mut objects in instants.into_values() {
            objects.sort_unstable();
            for (seq, (_, object)) in (0..).zip(objects) {
                let fields = FieldsBuilder::new().i64("seq", seq).build();
                self.db_update(MESSAGE, object, fields)?;
            }
        }
        Ok(())
    }
}
