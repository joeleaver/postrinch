//! What a connection's events follow on from.
//!
//! A subscription with no gap follows on from its place's side as it then
//! was ([`Stamp`]), and its events say so to the side, which counts them
//! for as long as it is that one. None of this outlives the connection: the
//! next subscribes from where the side resumes.

use std::collections::BTreeMap;

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp::ofscp_core::ws::Subscribed;
use postrinch_store::Stamp;

use super::subscribe::Scope;

/// The places subscribed on a connection, by the id the provider knows them
/// by (a channel's local id, or a dmId).
#[derive(Debug, Default)]
pub(crate) struct Following {
    subscribed: BTreeMap<LocalId, Subscription>,
    /// How many of the provider's `subscribed` the events still have to
    /// come to, of the ids answered. Before the last, a private message may
    /// be past a gap that the replay is yet to close.
    unreached: BTreeMap<LocalId, usize>,
}

#[derive(Debug)]
struct Subscription {
    scope: Scope,
    follows: Option<Stamp>,
}

impl Following {
    /// The provider answered a subscription to `id`.
    pub(super) fn answered(&mut self, id: &LocalId) {
        *self.unreached.entry(id.clone()).or_default() += 1;
    }

    /// The events came to the provider's answer to a subscription: what
    /// comes now is after it.
    pub(super) fn reached(&mut self, ack: &Subscribed) {
        for id in &ack.channels {
            match self.unreached.get_mut(id) {
                Some(left) if *left > 1 => *left -= 1,
                _ => {
                    self.unreached.remove(id);
                }
            }
        }
    }

    /// `id` is subscribed, and follows on from what has the stamp, if
    /// anything: not while it waits for a backfill.
    pub(super) fn subscribe(&mut self, id: LocalId, scope: Scope, follows: Option<Stamp>) {
        self.subscribed.insert(id, Subscription { scope, follows });
    }

    /// Nothing is missing any more between `id`'s subscription and what
    /// has the stamp.
    pub(super) fn follow(&mut self, id: &LocalId, stamp: Stamp) {
        if let Some(subscription) = self.subscribed.get_mut(id) {
            subscription.follows = Some(stamp);
        }
    }

    /// `id` is no longer subscribed.
    pub(super) fn let_go(&mut self, id: &LocalId) {
        self.subscribed.remove(id);
    }

    /// What an event of `place` that comes now follows on from.
    pub(super) fn at(&self, place: &str) -> Option<Stamp> {
        let (id, subscription) = self.of(place)?;
        subscription
            .follows
            .filter(|_| !self.unreached.contains_key(id))
    }

    /// Whether `place` is subscribed as the messages the person sent.
    pub(super) fn is_sent(&self, place: &str) -> bool {
        self.of(place)
            .is_some_and(|(_, s)| matches!(s.scope, Scope::Sent { .. }))
    }

    /// What `id` is subscribed as.
    pub(super) fn scope(&self, id: &LocalId) -> Option<&Scope> {
        self.subscribed.get(id).map(|s| &s.scope)
    }

    /// The ids subscribed, each with what it follows on from.
    pub(super) fn all(&self) -> impl Iterator<Item = (&LocalId, Option<Stamp>)> {
        self.subscribed.iter().map(|(id, s)| (id, s.follows))
    }

    fn of(&self, place: &str) -> Option<(&LocalId, &Subscription)> {
        self.subscribed
            .iter()
            .find(|(_, s)| s.scope.place() == place)
    }
}

#[cfg(test)]
mod tests {
    use postrinch_ofscp::ofscp_core::{Actor, dm_id};

    use super::*;

    /// Ada's conversation with Erin.
    fn scope() -> Scope {
        let [ada, erin] =
            ["ada@a.example", "erin@a.example"].map(|a| Actor::parse_canonical(a).unwrap());
        let dm = dm_id(&ada, &erin);
        Scope::Conversation {
            place: dm.to_string(),
            dm,
        }
    }

    fn id() -> LocalId {
        LocalId::new(scope().place()).unwrap()
    }

    fn ack() -> Subscribed {
        serde_json::from_value(serde_json::json!({ "channels": [id()] })).unwrap()
    }

    #[test]
    fn events_follow_on_once_they_came_to_the_answer() {
        let stamp = Stamp::fresh();
        let mut following = Following::default();
        assert_eq!(following.at(scope().place()), None);
        following.answered(&id());
        following.subscribe(id(), scope(), Some(stamp));
        assert_eq!(following.at(scope().place()), None, "it may be from before");
        following.reached(&ack());
        assert_eq!(following.at(scope().place()), Some(stamp));
        following.let_go(&id());
        assert_eq!(following.at(scope().place()), None);
    }

    #[test]
    fn subscribed_again_the_last_answer_is_what_counts() {
        let stamp = Stamp::fresh();
        let mut following = Following::default();
        for _ in 0..2 {
            following.answered(&id());
        }
        following.subscribe(id(), scope(), Some(stamp));
        following.reached(&ack());
        assert_eq!(following.at(scope().place()), None);
        following.reached(&ack());
        assert_eq!(following.at(scope().place()), Some(stamp));
    }

    #[test]
    fn nothing_follows_on_before_a_gap_is_closed() {
        let stamp = Stamp::fresh();
        let mut following = Following::default();
        following.subscribe(id(), scope(), None);
        assert_eq!(following.at(scope().place()), None);
        assert_eq!(following.all().collect::<Vec<_>>(), [(&id(), None)]);
        following.follow(&id(), stamp);
        assert_eq!(following.at(scope().place()), Some(stamp));
        // One let go before its gap was closed.
        following.let_go(&id());
        following.follow(&id(), stamp);
        assert_eq!(following.at(scope().place()), None);
    }
}
