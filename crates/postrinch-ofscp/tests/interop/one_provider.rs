//! One provider: everything a client does at home.
//!
//! It checks: discovery and its domain, registration, the device key and
//! the signed requests made with it, `GET /api/me`, a group, a channel,
//! the WebSocket challenge sign-in, `subscribe`, `ping`, a
//! `message.create` over the socket and a REST post (both seen as
//! `message.created` and read back in the history), and signing out.

use ofscp_core::wire::{ChannelCreateRequest, ChannelType, GroupCreateRequest, TimelineItem};
use ofscp_core::ws::{ChannelMessageCreate, Command, Event, Subscribe};
use postrinch_ofscp::Endpoint;
use postrinch_ofscp::http::PageRequest;
use postrinch_ofscp::ws::{self, WsOptions};

use crate::{domain, handle, message, sign_up, transport, wait_for_created};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a running provider; see the module docs"]
async fn a_real_provider_speaks_with_this_client() {
    let domain = domain();
    let transport = transport();
    let discovery = transport
        .provider(Endpoint::new(domain.clone()))
        .discover()
        .await
        .expect("discovery");
    println!("discovered {:?}", discovery.provider);
    assert_eq!(
        discovery.provider.domain, domain,
        "discovery names its DOMAIN"
    );

    let invite = std::env::var("OFSCP_INTEROP_INVITE").ok();
    let client = sign_up(&transport, &domain, &handle("interop"), invite).await;
    let me = client.me().await.expect("GET /api/me");
    println!("signed in as {me:?}");
    let keys = client.device_keys().await.expect("device keys");
    println!("device keys: {keys:?}");

    let group = client
        .create_group(&GroupCreateRequest {
            name: "Interop".into(),
            description: None,
            tier: None,
            join_policy: None,
            permissions: None,
            roles: None,
            metadata: None,
            avatar: None,
        })
        .await
        .expect("a group");
    let channel = client
        .create_channel(
            &group.id,
            &ChannelCreateRequest {
                name: Some("general".into()),
                kind: ChannelType::Text,
                tier: None,
                topic: None,
                tags: None,
                permissions: None,
                call_limit: None,
                metadata: None,
            },
        )
        .await
        .expect("a channel");

    let (connection, mut events) = ws::connect(&client, WsOptions::default())
        .await
        .expect("the WebSocket sign-in");
    let subscribed = connection
        .subscribe(Subscribe {
            channels: vec![channel.id.clone()],
            include: None,
            since: None,
        })
        .await
        .expect("subscribe");
    println!("subscribed: {subscribed:?}");
    connection.ping().await.expect("ping");

    // `message.create` over the socket: the reply is the `message.created`,
    // which is a timeline change and so reaches `Events` too.
    let reply = connection
        .request(Command::MessageCreate(ChannelMessageCreate {
            group_id: group.id.clone(),
            channel_id: channel.id.clone(),
            message: message("ws"),
        }))
        .await
        .expect("message.create");
    let Event::MessageCreated(created) = reply.body else {
        panic!("message.create answered {}", reply.body.kind());
    };
    let mut posted = vec![created.message.id.clone()];
    wait_for_created(&mut events, &posted[0], &channel.id).await;

    if skipped("rest-post") {
        println!("skipped: the REST post");
    } else {
        let id = client
            .post_message(&group.id, &channel.id, &message("rest"))
            .await
            .expect("a REST post")
            .message()
            .id
            .clone();
        wait_for_created(&mut events, &id, &channel.id).await;
        posted.push(id);
    }

    let page = client
        .messages(&group.id, &channel.id, &PageRequest::newest())
        .await
        .expect("the history");
    for id in &posted {
        assert!(
            page.items
                .iter()
                .any(|item| matches!(item, TimelineItem::Message(m) if &m.id == id)),
            "{id} is in the history"
        );
    }

    connection.close().await;
    client.sign_out().await.expect("sign out");
}

/// Whether `OFSCP_INTEROP_SKIP` (comma-separated) names `check`.
fn skipped(check: &str) -> bool {
    std::env::var("OFSCP_INTEROP_SKIP").is_ok_and(|skip| skip.split(',').any(|s| s.trim() == check))
}
