//! What a refusal says: `federation_denied` heard, and a `404` to leaving.

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use ofscp_core::{Authority, LocalId};
use postrinch_ofscp::http::{Client, DenialObserver};
use postrinch_ofscp::ws::{self, ConnectError, WsOptions};
use postrinch_ofscp::{Endpoint, Error};
use postrinch_ofscp_fake::FakeProvider;

use crate::common::{PASSWORD, signed_in, transport, world};

/// Counts what it is told.
#[derive(Debug, Default)]
struct Heard(Mutex<Vec<Authority>>);

impl Heard {
    fn taken(&self) -> Vec<Authority> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

impl DenialObserver for Heard {
    fn denied<'a>(
        &'a self,
        provider: &'a Authority,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        self.0.lock().unwrap().push(provider.clone());
        Box::pin(async {})
    }
}

/// Alice, of another provider, at one that she has a group on.
async fn away() -> (FakeProvider, FakeProvider, Client, LocalId, Arc<Heard>) {
    let home = FakeProvider::start().await.unwrap();
    let away = FakeProvider::start().await.unwrap();
    let transport = transport();
    let alice = signed_in(&transport, &home, "alice").await;
    let bob = away.add_user("bob", PASSWORD);
    let group = away.create_group(&bob, "Away");
    away.add_member(&group, alice.identity().actor(), "member");
    let heard = Arc::new(Heard::default());
    let client = transport
        .client(alice.identity().clone(), Endpoint::new(away.authority()))
        .heard_by(heard.clone());
    (home, away, client, group, heard)
}

#[tokio::test]
async fn federation_denied_is_heard_by_its_own_code() {
    let (_home, away, client, group, heard) = away().await;
    away.faults().deny_federation(true);
    assert!(client.group(&group).await.is_err());
    assert_eq!(heard.taken(), [away.authority()]);
    away.faults().deny_federation(false);
    let path = format!("/api/groups/{group}");
    for (status, code) in [
        (403, None),
        (403, Some("forbidden")),
        (404, Some("federation_denied")),
    ] {
        away.faults().answer_ending(&path, status, code);
        assert!(client.group(&group).await.is_err());
        assert_eq!(heard.taken(), [], "{status} {code:?}");
    }
}

#[tokio::test]
async fn every_kind_of_signed_request_hears_it() {
    let (_home, away, client, group, heard) = away().await;
    away.faults().deny_federation(true);
    let channel = group.clone();
    let post = serde_json::from_value(serde_json::json!({
        "type": "note", "content": {"text": "hi", "mime": "text/markdown"}, "clientMessageId": "cm_1"
    }));
    let post = post.expect("a message reads");
    assert!(client.post_message(&group, &channel, &post).await.is_err());
    assert_eq!(heard.taken().len(), 1);
    assert!(client.join(&group, &Default::default()).await.is_err());
    assert_eq!(heard.taken().len(), 1);
    assert!(client.leave(&group).await.is_err());
    assert_eq!(heard.taken().len(), 1);
}

#[tokio::test]
async fn an_authenticate_refused_as_denied_is_heard() {
    let (_home, away, client, _group, heard) = away().await;
    away.faults().deny_federation(true);
    let refused = ws::connect(&client, WsOptions::default()).await;
    assert!(
        matches!(refused, Err(ConnectError::Refused { .. })),
        "not signed in"
    );
    assert_eq!(heard.taken(), [away.authority()]);
}

#[tokio::test]
async fn an_unsigned_request_tells_nothing() {
    let (_home, away, client, group, heard) = away().await;
    away.faults().deny_federation(true);
    let path = format!("/api/groups/{group}");
    let read: Result<serde_json::Value, _> = client
        .provider()
        .get_anonymous(path, Default::default())
        .await;
    assert!(read.is_err(), "a group for members only");
    assert_eq!(heard.taken(), []);
}

#[tokio::test]
async fn leaving_a_group_that_is_not_there_is_having_left_only_by_its_code() {
    let w = world().await;
    let path = format!("/api/groups/{}/leave", w.group);
    w.provider
        .faults()
        .answer_ending(&path, 404, Some("not_found"));
    w.alice.leave(&w.group).await.expect("left already");
    for (status, code) in [
        (404, None),
        (404, Some("gone_fishing")),
        (403, Some("forbidden")),
    ] {
        w.provider.faults().answer_ending(&path, status, code);
        let left = w.alice.leave(&w.group).await;
        assert!(matches!(left, Err(Error::Problem(_))), "{status} {code:?}");
    }
}

#[tokio::test]
async fn a_request_that_reads_has_no_body() {
    let w = world().await;
    w.alice.group(&w.group).await.expect("the group");
    w.alice.my_groups().await.expect("the groups");
    let attachment_url = format!("{}/media/0000/a.png", w.provider.base_url());
    let _ = transport().fetch_media(&attachment_url, 10).await;
    let requests = w.provider.requests();
    let reads = requests
        .iter()
        .filter(|r| r.method == "GET" || r.method == "HEAD");
    let mut seen = 0;
    for read in reads {
        assert!(read.body.is_empty(), "{}", read.path);
        for header in ["content-type", "content-length", "transfer-encoding"] {
            assert_eq!(read.header(header), None, "{header} of {}", read.path);
        }
        seen += 1;
    }
    assert!(seen >= 3);
}
