//! Two providers: a client talks to the other one with its home key (§8).
//!
//! Ada's home is `OFSCP_INTEROP_DOMAIN`, Bob's `OFSCP_INTEROP_PEER_DOMAIN`.
//! Bob makes an open group at his home. Ada joins it there, signs in to its
//! socket, posts in it, and Bob sees her post live; Bob posts and Ada sees
//! his. Each of these makes Bob's provider fetch Ada's key from hers. Then
//! Ada sends Bob a private message at his provider, records the
//! conversation at her home (§7.4), and Bob reads it.

use std::sync::Arc;

use ofscp_core::wire::{
    ChannelCreateRequest, ChannelType, ConversationPointer, DmMessageCreate, GroupCreateRequest,
    JoinCreate, JoinPolicy, Tier, TimelineItem,
};
use ofscp_core::ws::Subscribe;
use ofscp_core::{DmId, LocalId};
use postrinch_ofscp::Endpoint;
use postrinch_ofscp::http::{Client, JoinOutcome, PageRequest};
use postrinch_ofscp::ws::{self, Connection, Events, WsOptions};

use crate::{domain, handle, message, peer_domain, sign_up, transport, wait_for_created};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs two running providers; see the module docs"]
async fn a_member_from_another_provider_takes_part() {
    let (home, away) = (domain(), peer_domain());
    assert_ne!(home, away, "two providers");
    let transport = transport();
    let ada = sign_up(&transport, &home, &handle("ada"), None).await;
    let bob = sign_up(&transport, &away, &handle("bob"), None).await;
    let ada_actor = ada.identity().actor().clone();
    let bob_actor = bob.identity().actor().clone();

    let group = bob
        .create_group(&GroupCreateRequest {
            name: "Federation".into(),
            description: None,
            tier: Some(Tier::Public),
            join_policy: Some(JoinPolicy::Open),
            permissions: None,
            roles: None,
            metadata: None,
            avatar: None,
        })
        .await
        .expect("a group");
    let channel = bob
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

    // Ada, at Bob's provider, with the key her own provider holds.
    let ada_away = transport.client(Arc::clone(ada.identity()), Endpoint::new(away.clone()));
    let joined = ada_away
        .join(&group.id, &JoinCreate::default())
        .await
        .expect("a join from another provider");
    let JoinOutcome::Joined(member) = joined else {
        panic!("an open group answered {joined:?}");
    };
    assert_eq!(member.user, ada_actor);

    let (bob_socket, mut bob_events) = subscribed(&bob, &channel.id).await;
    let (ada_socket, mut ada_events) = subscribed(&ada_away, &channel.id).await;

    let from_ada = ada_away
        .post_message(&group.id, &channel.id, &message("federation"))
        .await
        .expect("a post from another provider")
        .message()
        .clone();
    assert_eq!(from_ada.author, ada_actor);
    wait_for_created(&mut bob_events, &from_ada.id, &channel.id).await;

    let from_bob = bob
        .post_message(&group.id, &channel.id, &message("home"))
        .await
        .expect("a post at home")
        .message()
        .clone();
    wait_for_created(&mut ada_events, &from_bob.id, &channel.id).await;

    let page = ada_away
        .messages(&group.id, &channel.id, &PageRequest::newest())
        .await
        .expect("the history, from another provider");
    for id in [&from_ada.id, &from_bob.id] {
        assert!(
            page.items
                .iter()
                .any(|item| matches!(item, TimelineItem::Message(m) if &m.id == id)),
            "{id} is in the history"
        );
    }
    ada_socket.close().await;
    bob_socket.close().await;

    // A private message goes to the recipient's provider (§7.4 *Sending*),
    // and a pointer to it is kept at the sender's home.
    let dm_id = DmId::derive(&ada_actor, &bob_actor);
    let sent = ada_away
        .send_dm(
            &dm_id,
            &DmMessageCreate {
                client_message_id: format!("interop-dm-{}", crate::unique()),
                to: Some(bob_actor.clone()),
                content: message("dm").content,
                attachments: None,
                mentions: None,
                reference: None,
            },
        )
        .await
        .expect("a private message to another provider")
        .message()
        .clone();
    let pointer = ada
        .put_conversation_pointer(
            &dm_id,
            &ConversationPointer {
                with: bob_actor.clone(),
                last_message: Some(sent.clone()),
            },
        )
        .await
        .expect("the conversation pointer at home");
    println!("pointer: {pointer:?}");
    let read = bob
        .dm_messages(&dm_id, &PageRequest::newest())
        .await
        .expect("the conversation, at the recipient's home");
    assert!(
        read.items
            .iter()
            .any(|item| matches!(item, TimelineItem::Message(m) if m.id == sent.id)),
        "Bob has Ada's private message"
    );

    ada.sign_out().await.expect("sign out");
    bob.sign_out().await.expect("sign out");
}

/// `client` signed in to its provider's socket, subscribed to `channel`.
async fn subscribed(client: &Client, channel: &LocalId) -> (Connection, Events) {
    let (connection, events) = ws::connect(client, WsOptions::default())
        .await
        .expect("the WebSocket sign-in");
    let subscribed = connection
        .subscribe(Subscribe {
            channels: vec![channel.clone()],
            include: None,
            since: None,
        })
        .await
        .expect("subscribe");
    assert_eq!(subscribed.channels, vec![channel.clone()], "subscribed");
    (connection, events)
}
