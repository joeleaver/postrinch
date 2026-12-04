//! One channel in two of the person's accounts, Ada's and Carl's: a read
//! marker that moves by sync or live moves the other copy too, and a post
//! as either lands read in both.

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::{ReadMarkerUpdate, ReadMarkersUpdateRequest};
use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use postrinch_social::LiveEvent;

use super::{Told, elsewhere, is_new, options, post_each, user};
use crate::common::{Home, PASSWORD, channel_uri, home, in_time};

/// Bob's group, Ada and Carl in it, both added here; Carl signed in on a
/// device of his own too.
struct Twins {
    h: Home,
    carl: Actor,
    carl_device: Client,
    bob: Actor,
    group: LocalId,
    general: LocalId,
    place: String,
}

async fn twins() -> Twins {
    let h = home().await;
    let (bob, group, general) = h.bob_with_group();
    let (carl, carl_device) = user(&h, "carl").await;
    h.provider.add_member(&group, &carl, "member");
    let place = channel_uri(&h.provider, &group, &general);
    Twins {
        h,
        carl,
        carl_device,
        bob,
        group,
        general,
        place,
    }
}

impl Twins {
    /// Add Carl's account here.
    async fn add_carl(&self) {
        let found = in_time(self.h.social.look_up(&self.carl.to_string())).await;
        let found = found.expect("look-up");
        in_time(self.h.social.add(&found, PASSWORD))
            .await
            .expect("add Carl");
    }

    /// Which of the messages `account` keeps of #general are unread,
    /// oldest first.
    fn unread(&self, account: &str) -> Vec<bool> {
        let mut kept = self
            .h
            .social
            .store()
            .social_place_messages(account, &self.place)
            .unwrap();
        kept.sort_by_key(|m| (m.created, m.seq));
        kept.iter().map(|m| m.unread).collect()
    }

    /// Ada's phone reads #general up to `id`.
    async fn phone_reads(&self, id: &str) {
        let request = ReadMarkersUpdateRequest {
            markers: vec![ReadMarkerUpdate {
                scope_id: self.general.clone(),
                last_read_message_id: LocalId::new(id).unwrap(),
            }],
        };
        elsewhere(|| self.h.phone.update_read_markers(&request)).await;
    }

    /// Where Carl's home has his marker of #general.
    async fn carls_marker_at_home(&self) -> Option<String> {
        let markers = elsewhere(|| self.carl_device.read_markers()).await;
        markers
            .scopes
            .into_iter()
            .find(|s| s.scope_id == self.general)
            .and_then(|s| s.last_read_message_id)
            .map(|id| id.to_string())
    }
}

#[tokio::test]
async fn a_marker_moved_on_another_device_reads_the_other_account_by_sync() {
    let t = twins().await;
    let ids = post_each(
        &t.h.provider,
        &t.bob,
        &t.group,
        &t.general,
        &["1", "2", "3"],
    )
    .await;
    t.h.add().await;
    t.add_carl().await;
    let carl = t.carl.to_string();
    assert_eq!(t.unread(&carl), [true, true, true]);

    t.phone_reads(&ids[1]).await;
    in_time(t.h.social.sync(&t.h.account()))
        .await
        .expect("sync Ada");
    assert_eq!(t.unread(&t.h.account()), [false, false, true]);
    assert_eq!(t.unread(&carl), [false, false, true]);
    // And at Carl's home, for his other devices.
    in_time(t.h.social.send_outbox(&carl))
        .await
        .expect("Carl's outbox");
    assert_eq!(t.carls_marker_at_home().await, Some(ids[1].clone()));
}

#[tokio::test]
async fn a_marker_moved_live_reads_the_other_account_and_says_so() {
    let t = twins().await;
    let ids = post_each(
        &t.h.provider,
        &t.bob,
        &t.group,
        &t.general,
        &["1", "2", "3"],
    )
    .await;
    t.h.add().await;
    t.add_carl().await;
    let social = t.h.social.clone().with_live_options(options());
    let mut told = Told::new(&social);
    in_time(social.go_live(&t.h.account())).await.expect("live");
    told.caught_up(1).await;

    t.phone_reads(&ids[1]).await;
    let carl = t.carl.to_string();
    let event = told
        .until(
            "Carl's copy read",
            |e| matches!(e, LiveEvent::Read { account, .. } if *account == carl),
        )
        .await;
    assert_eq!(
        event,
        LiveEvent::Read {
            account: carl.clone(),
            place: t.place.clone(),
            marker: ids[1].clone(),
        }
    );
    assert_eq!(t.unread(&carl), [false, false, true]);
}

#[tokio::test]
async fn a_post_as_one_account_lands_read_in_the_others_copy() {
    let t = twins().await;
    post_each(&t.h.provider, &t.bob, &t.group, &t.general, &["1"]).await;
    t.h.add().await;
    t.add_carl().await;
    let social = t.h.social.clone().with_live_options(options());
    let mut told = Told::new(&social);
    in_time(social.go_live(&t.h.account())).await.expect("live");
    told.caught_up(1).await;

    // Carl posts on his own device: it reaches Ada's copy live.
    let posted = t.h.provider.post_as(&t.carl, &t.group, &t.general, "hello");
    let id = posted.id.to_string();
    told.until("Carl's post in Ada's copy", |e| is_new(e, &id))
        .await;
    let kept =
        t.h.social
            .store()
            .social_message(&t.h.account(), &t.place, &id)
            .unwrap()
            .expect("kept in Ada's copy");
    assert!(!kept.unread, "the person's own post is read");
}

#[tokio::test]
async fn a_post_as_one_account_comes_read_in_the_others_first_page() {
    let t = twins().await;
    post_each(&t.h.provider, &t.bob, &t.group, &t.general, &["1"]).await;
    post_each(&t.h.provider, &t.h.ada, &t.group, &t.general, &["2"]).await;
    t.h.add().await;
    t.add_carl().await;
    assert_eq!(t.unread(&t.carl.to_string()), [true, false]);
}
