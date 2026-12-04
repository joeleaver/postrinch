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
//! messages of one instant are put in the page's order, and beside the
//! others of that instant where the page says which side of it they are
//! on ([`Store::order_ties`]).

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
        ours: &dyn Fn(&str) -> bool,
    ) -> StoreResult<()> {
        self.social_locked(|| self.order_ties(account, place, page, ours).map(drop))
    }

    /// Put the messages of a page of a place made in one instant in the
    /// page's order: `page` is the page's messages oldest first, as their
    /// provider gave them, by when each was made and its id. `ours` says
    /// which of the messages kept here, by id, are of the timeline the page
    /// is of: in a conversation each provider holds its own half (§7.4),
    /// and a page says nothing of where the other's come. A message of the
    /// page that is not here is passed over. Returns the messages whose
    /// `seq` changed, by id, with the new one. The social lock must be
    /// held.
    ///
    /// A page is a stretch of its provider's timeline, which runs in the
    /// order its messages were made, so a message of one of the page's
    /// instants that it does not have is beyond one of its ends. Where the
    /// page goes past that instant at one end alone, it says which: those
    /// of its timeline kept here are newer than the page's own where the
    /// page goes back past the instant, and older where it goes on past it.
    /// The page's own go just below or above them: one that came live, and
    /// that a page fetched before it does not reach, stays above the
    /// page's. Where the page says nothing (it goes past the instant at
    /// both ends, or at neither), the page's own keep the places they hold
    /// among the instant's, in the page's order.
    pub(crate) fn order_ties(
        &self,
        account: &str,
        place: &str,
        page: &[(i64, String)],
        ours: &dyn Fn(&str) -> bool,
    ) -> StoreResult<HashMap<String, i64>> {
        let made = || page.iter().map(|&(created, _)| created);
        let (Some(oldest), Some(newest)) = (made().min(), made().max()) else {
            return Ok(HashMap::new());
        };
        let mut instants: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
        for (created, id) in page {
            instants.entry(*created).or_default().push(id);
        }
        let place = scoped(account, place);
        let mut moved = HashMap::new();
        for (created, ids) in instants {
            let others = match (oldest < created, created < newest) {
                (true, false) => Others::Newer,
                (false, true) => Others::Older,
                (true, true) | (false, false) => Others::Unknown,
            };
            let instant = self.instant_in_order(&place, created)?;
            let Some(order) = in_page_order(&instant, &ids, others, ours) else {
                continue;
            };
            // The places the instant's messages hold, handed out again in
            // the new order.
            for (tie, slot) in order.into_iter().zip(instant.iter().map(|t| t.seq)) {
                if tie.seq != slot {
                    let fields = FieldsBuilder::new().i64("seq", slot).build();
                    self.db_update(MESSAGE, tie.object, fields)?;
                    moved.insert(tie.id.clone(), slot);
                }
            }
        }
        if !moved.is_empty() {
            self.timelines.forget(&place);
        }
        Ok(moved)
    }

    /// The messages of the place whose key is `place` made at `created`,
    /// least `seq` first.
    fn instant_in_order(&self, place: &str, created: i64) -> StoreResult<Vec<Tie>> {
        let prefix = format!("{place}{SEP}");
        let mut instant = Vec::new();
        for scalars in self.same_instant(place, created)? {
            let key = scalars.str(KEY)?;
            if let Some(id) = key.strip_prefix(&prefix) {
                instant.push(Tie {
                    id: id.to_owned(),
                    object: scalars.id(),
                    seq: scalars.i64("seq")?,
                });
            }
        }
        instant.sort_unstable_by_key(|tie| tie.seq);
        Ok(instant)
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

/// A message of a place among those of its instant.
struct Tie {
    id: String,
    object: u64,
    seq: i64,
}

/// Where the messages of an instant that a page does not have, and that
/// are of its timeline, are beside those it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Others {
    Older,
    Newer,
    Unknown,
}

/// `instant`, least first, with the page's messages of it (`ids`, in the
/// page's order) put in that order, and beside the others of the page's
/// timeline as `others` says. `None` when it says nothing to change.
fn in_page_order<'t>(
    instant: &'t [Tie],
    ids: &[&str],
    others: Others,
    ours: &dyn Fn(&str) -> bool,
) -> Option<Vec<&'t Tie>> {
    let members: Vec<&Tie> = ids
        .iter()
        .filter_map(|id| instant.iter().find(|tie| tie.id == *id))
        .collect();
    if members.is_empty() {
        return None;
    }
    let is_member = |tie: &Tie| ids.contains(&tie.id.as_str());
    let rest: Vec<&Tie> = instant.iter().filter(|tie| !is_member(tie)).collect();
    let of_timeline = |tie: &&Tie| ours(&tie.id);
    let at = match others {
        // Just below the oldest of them.
        Others::Newer => rest.iter().position(of_timeline),
        // Just above the newest of them.
        Others::Older => rest.iter().rposition(of_timeline).map(|at| at + 1),
        Others::Unknown => None,
    };
    if let Some(at) = at {
        let mut order = rest;
        order.splice(at..at, members);
        return Some(order);
    }
    // Each in a place one of them held, in the page's order.
    if members.len() < 2 {
        return None;
    }
    let mut members = members.into_iter();
    let order = instant
        .iter()
        .map(|tie| match is_member(tie) {
            true => members.next(),
            false => Some(tie),
        })
        .collect::<Option<Vec<_>>>()?;
    Some(order)
}
