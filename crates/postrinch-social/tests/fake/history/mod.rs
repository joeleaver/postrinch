//! Scrolling back: older pages fetched, and where a place's history ends.

mod begun;
mod dms;
mod empty;
mod gaps;
mod held;
mod losses;
mod pages;
mod races;
mod removed;
mod reread;
mod resume;
mod strays;

use std::sync::Arc;
use std::time::Duration;

use postrinch_ofscp::Endpoint;
use postrinch_ofscp::http::{Client, Posted};
use postrinch_ofscp::ofscp_core::wire::{Message, MessageCreate};
use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use postrinch_social::{OlderPage, Social, SocialError};
use postrinch_store::{PlaceCursors, SocialPlace};

use crate::common::{Home, PASSWORD, channel_uri, home, requests_to};
use crate::live::{Told, options};

/// Ada's engine, and Bob's channel with messages in it.
pub struct Scroll {
    pub h: Home,
    pub bob: Actor,
    pub group: LocalId,
    pub channel: LocalId,
    /// The channel's place.
    pub place: String,
}

impl Scroll {
    /// With `n` messages in the channel, Ada's account not added yet.
    pub async fn new(n: usize) -> Self {
        let h = home().await;
        let (bob, group, channel) = h.bob_with_group();
        let place = channel_uri(&h.provider, &group, &channel);
        let s = Self {
            h,
            bob,
            group,
            channel,
            place,
        };
        s.post(n);
        s
    }

    /// The same, with Ada's account added and synced.
    pub async fn synced(n: usize) -> Self {
        let s = Self::new(n).await;
        s.h.add().await;
        s.sync().await;
        s
    }

    /// The same, all that is ever posted being of the same second.
    pub async fn synced_in_one_second(n: usize) -> Self {
        let s = Self::new(0).await;
        s.h.provider.faults().stop_clock(true);
        s.post(n);
        s.h.add().await;
        s.sync().await;
        s
    }

    /// Bob posts `n` messages.
    pub fn post(&self, n: usize) {
        for i in 0..n {
            let text = format!("message {i}");
            self.h
                .provider
                .post_as(&self.bob, &self.group, &self.channel, &text);
        }
    }

    pub async fn sync(&self) {
        in_time(self.h.social.sync(&self.h.account()))
            .await
            .expect("sync");
    }

    pub async fn older(&self) -> Result<OlderPage, SocialError> {
        in_time(self.h.social.fetch_older(&self.h.account(), &self.place)).await
    }

    /// Scroll back to the beginning.
    pub async fn all_older(&self) {
        in_time(async { while self.older().await.expect("a page").more {} }).await;
    }

    pub async fn has_older(&self) -> bool {
        self.h
            .social
            .has_older(&self.h.account(), &self.place)
            .await
            .expect("the place")
    }

    pub fn stored(&self) -> SocialPlace {
        self.h
            .social
            .store()
            .social_place(&self.h.account(), &self.place)
            .unwrap()
            .expect("the place")
    }

    /// The ids kept, sorted.
    pub fn kept(&self) -> Vec<String> {
        let kept = self.h.messages(&self.place);
        let mut ids: Vec<_> = kept.into_iter().map(|m| m.id).collect();
        ids.sort();
        ids
    }

    /// The ids of the provider's newest `n` messages below its newest
    /// `skip`, sorted.
    pub fn there(&self, skip: usize, n: usize) -> Vec<String> {
        let all = self.h.provider.messages(&self.group, &self.channel);
        let mut ids: Vec<_> = all
            .iter()
            .rev()
            .skip(skip)
            .take(n)
            .map(|m| m.id.to_string())
            .collect();
        ids.sort();
        ids
    }

    /// The path the channel's pages are at.
    pub fn pages(&self) -> String {
        format!(
            "/api/groups/{}/channels/{}/messages",
            self.group, self.channel
        )
    }

    /// How many pages were asked for.
    pub fn asked(&self) -> usize {
        requests_to(&self.h.provider, &self.pages()).len()
    }

    /// Ada live, on an engine of its own: its events from now on.
    pub async fn go_live(&self) -> (Social, Told) {
        let social = self.h.social.clone().with_live_options(options());
        let told = Told::new(&social);
        social.go_live(&self.h.account()).await.expect("live");
        (social, told)
    }

    /// Wait until `n` of the pages asked for were answered `status`.
    pub async fn until_answered(&self, n: usize, status: u16) {
        let answered = || {
            let pages = requests_to(&self.h.provider, &self.pages());
            pages.iter().filter(|r| r.status == status).count()
        };
        until(&format!("{n} pages answered {status}"), || answered() >= n).await;
    }

    pub fn change_cursors(&self, change: impl FnOnce(&mut PlaceCursors)) {
        self.h
            .social
            .store()
            .change_social_place(&self.h.account(), &self.place, |p| change(&mut p.cursors))
            .unwrap();
    }

    /// Bob, signed in on a client.
    pub async fn bob_client(&self) -> Client {
        let endpoint = Endpoint::new(self.h.provider.authority());
        let identity = self
            .h
            .transport
            .provider(endpoint.clone())
            .sign_in("bob", PASSWORD, "bob's")
            .await
            .expect("Bob signs in");
        self.h.transport.client(Arc::new(identity), endpoint)
    }

    /// Post `body` (wire JSON) through `client`.
    pub async fn post_body(&self, client: &Client, body: serde_json::Value) -> Message {
        let body: MessageCreate = serde_json::from_value(body).unwrap();
        match client
            .post_message(&self.group, &self.channel, &body)
            .await
            .expect("posted")
        {
            Posted::Created(message) | Posted::Existing(message) => message,
        }
    }

    /// Only where scrolling back got to has changed since `before`, and
    /// `unread` messages are unread.
    pub fn assert_no_news(&self, before: &SocialPlace, unread: usize) {
        let mut after = self.stored();
        // Its top too is where it was: only its bottom goes down.
        let same = |cursors: &PlaceCursors| {
            let host = cursors.side(false);
            let top = host.run().map(|run| run.top().clone());
            let resume = host.resume().map(str::to_owned);
            (top, resume, cursors.side(true).clone())
        };
        assert_eq!(same(&after.cursors), same(&before.cursors));
        after.cursors = before.cursors.clone();
        assert_eq!(&after, before);
        let store = self.h.social.store();
        assert_eq!(
            store
                .social_unread_count(&self.h.account(), &self.place)
                .unwrap(),
            unread
        );
    }
}

/// What `asked` comes to, failing where that takes for ever: longer than
/// its requests do before they are given up.
pub async fn in_time<T>(asked: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(120), asked)
        .await
        .expect("it ends")
}

/// Wait until `holds`, failing after a while.
pub async fn until(what: &str, holds: impl Fn() -> bool) {
    let waiting = async {
        while !holds() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(15), waiting)
        .await
        .unwrap_or_else(|_| panic!("never came: {what}"));
}
