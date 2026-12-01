//! A message read again for the addresses its provider gives now.

use postrinch_ofscp::ofscp_core::wire::{Attachment, Message};
use postrinch_social::MediaRef;

use super::{Scroll, in_time};
use crate::common::requests_to;
use crate::media::{bytes, uploaded};

/// A message of Bob's carrying a file, and the file.
async fn file_posted(s: &Scroll) -> (Message, Attachment) {
    let client = s.bob_client().await;
    let attachment = uploaded(&client, "stage.png", bytes(3, 2048)).await;
    let body = serde_json::json!({
        "content": { "text": "the stage", "mime": "text/plain" },
        "attachments": [attachment],
    });
    (s.post_body(&client, body).await, attachment)
}

impl Scroll {
    async fn again(&self, id: &str, created: i64) -> Option<Vec<Attachment>> {
        let account = self.h.account();
        let asked = self
            .h
            .social
            .attachments_again(&account, &self.place, id, created);
        in_time(asked).await.expect("asked")
    }

    fn pages_asked(&self) -> usize {
        let path = format!(
            "/api/groups/{}/channels/{}/messages",
            self.group, self.channel
        );
        requests_to(&self.h.provider, &path).len()
    }
}

#[tokio::test]
async fn a_files_address_is_read_again_far_back() {
    let s = Scroll::new(0).await;
    let (message, old) = file_posted(&s).await;
    s.post(150);
    s.h.add().await;
    s.sync().await;
    s.h.provider.renew_media();
    let account = s.h.account();
    let gone = MediaRef::attachment(&s.bob, &old);
    assert!(s.h.social.fetch_media(&account, &gone).await.is_err());

    let before = s.stored();
    let messages = s.h.messages(&s.place).len();
    let asked = s.pages_asked();
    let created = message.created_at.as_millisecond();
    let found = s.again(message.id.as_str(), created).await.unwrap();
    assert_eq!(found[0].id, old.id);
    assert_ne!(found[0].url, old.url);
    let fresh = MediaRef::attachment(&s.bob, &found[0]);
    let got = s.h.social.fetch_media(&account, &fresh).await.unwrap();
    assert_eq!(got.bytes, bytes(3, 2048));
    assert_eq!(s.pages_asked(), asked + 2, "two pages back");
    // Nothing was kept of the walk.
    assert_eq!(s.stored(), before);
    assert_eq!(s.h.messages(&s.place).len(), messages);

    // Asked again at once, and of what that walk passed, nothing is asked.
    assert!(s.again(message.id.as_str(), created).await.is_some());
    assert_eq!(s.pages_asked(), asked + 2);
}

#[tokio::test]
async fn many_files_of_a_place_share_a_walk() {
    let s = Scroll::synced(120).await;
    let messages = s.h.provider.messages(&s.group, &s.channel);
    let asked = s.pages_asked();
    let ask = |m: &Message| {
        let created = m.created_at.as_millisecond();
        let id = m.id.to_string();
        let s = &s;
        async move { s.again(&id, created).await }
    };
    assert!(ask(&messages[0]).await.is_some());
    // The others are among what its walk passed.
    let (middle, newest) = tokio::join!(ask(&messages[60]), ask(&messages[119]));
    assert!(middle.is_some() && newest.is_some());
    assert_eq!(s.pages_asked(), asked + 2);
}

#[tokio::test]
async fn a_message_gone_is_looked_for_no_further_than_when_it_was_made() {
    let s = Scroll::new(150).await;
    let newest = s.h.provider.now().as_millisecond();
    s.h.add().await;
    let asked = s.pages_asked();
    assert_eq!(s.again("msg_gone", newest + 60_000).await, None);
    assert_eq!(s.pages_asked(), asked + 1);
    // Older than anything there: the place is read to its beginning.
    assert_eq!(s.again("msg_gone", 0).await, None);
    assert_eq!(s.pages_asked(), asked + 3);
    assert_eq!(s.again("msg_gone_too", 0).await, None);
    assert_eq!(s.pages_asked(), asked + 3);
}

#[tokio::test]
async fn a_message_newer_than_the_last_walk_is_looked_for() {
    let s = Scroll::new(3).await;
    s.h.add().await;
    let first = s.h.provider.messages(&s.group, &s.channel)[0].clone();
    let created = first.created_at.as_millisecond();
    assert!(s.again(first.id.as_str(), created).await.is_some());
    let (newer, _) = file_posted(&s).await;
    let created = newer.created_at.as_millisecond();
    assert!(s.again(newer.id.as_str(), created).await.is_some());
}
