//! A reply to a post, end to end against a fake provider: written in the
//! composer under the post in the reader, with a picture, sent through the
//! outbox, sent again after its answer was lost, and shown in the reader
//! with its picture.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use postrinch_commands::Commands;
use postrinch_ofscp::ofscp_core::wire::{MessageCreate, MessageType};
use postrinch_ofscp::{Endpoint, Options, RetryPolicy, Tls, Transport};
use postrinch_ofscp_fake::{FakeProvider, root_certificate_der};
use postrinch_social::Social;
use postrinch_store::{PlaceRef, Store};
use postrinch_sync_core::MemorySecrets;
use serde_json::json;

use crate::social_compose::WriteTo;
use crate::social_compose_held::thread_key;
use crate::social_compose_join::disk_item;
use crate::social_media::Kind;
use crate::social_stream::MessageAt;
use crate::state::State;

const PASSWORD: &str = "a-test-password-0123";

/// The longest any one wait on the provider takes before the test fails.
const LONGEST: Duration = Duration::from_secs(120);

/// A transport that trusts the fake, with quick retries.
fn transport() -> Transport {
    let options = Options {
        retry: RetryPolicy {
            first_backoff: Duration::from_millis(20),
            ..RetryPolicy::default()
        },
        ..Options::default()
    };
    let tls = Tls::with_extra_roots(vec![root_certificate_der().to_vec()]).unwrap();
    Transport::new(tls, options).unwrap()
}

/// A picture, as a file to attach.
fn picture(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("sweep-8x.png");
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 40, 40, 255]))
        .save(&path)
        .unwrap();
    path
}

/// `what`, failing the test where it takes longer than [`LONGEST`].
async fn wait<T>(what: impl Future<Output = T>) -> T {
    tokio::time::timeout(LONGEST, what)
        .await
        .expect("the provider answers in time")
}

#[test]
fn a_reply_with_a_picture_goes_again_after_a_lost_answer_and_shows_under_the_post() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let provider = rt.block_on(FakeProvider::start()).unwrap();
    let ada = provider.add_user("ada", PASSWORD);
    let bob = provider.add_user("bob", PASSWORD);
    let group = provider.create_group(&bob, "Synth Makers");
    let channel = provider.create_channel(&group, "blog");
    provider.add_member(&group, &ada, "member");
    let transport = transport();
    let endpoint = Endpoint::new(provider.authority());

    // Bob's article, posted from his own client.
    let bobs_provider = transport.provider(endpoint.clone());
    let signed_in = bobs_provider.sign_in("bob", PASSWORD, "bob's");
    let identity = rt.block_on(wait(signed_in)).unwrap();
    let bobs = transport.client(Arc::new(identity), endpoint);
    let article: MessageCreate = serde_json::from_value(json!({
        "type": "article",
        "title": "Building a ladder filter in Rust",
        "content": { "mime": "text/markdown", "text": "Last time the filter was linear." },
    }))
    .unwrap();
    rt.block_on(wait(bobs.post_message(&group, &channel, &article)))
        .unwrap();

    // Ada's Postrinch, her account added and synced.
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let social = Social::new(
        store.clone(),
        transport.clone(),
        Arc::new(MemorySecrets::default()),
    );
    let account = ada.to_string();
    let found = rt.block_on(wait(social.look_up(&account))).unwrap();
    rt.block_on(wait(social.add(&found, PASSWORD))).unwrap();
    rt.block_on(wait(social.sync(&account))).unwrap();
    let place = format!(
        "https://{}/api/groups/{group}/channels/{channel}",
        provider.authority()
    );
    let kept = store.social_place_messages(&account, &place).unwrap();
    let post = kept.iter().find(|m| m.kind == "article").expect("synced");
    let commands = Commands::new(store.clone());
    crate::actions::init(Rc::new(commands.clone()), None);

    // The reply, written under the post with a picture, and sent.
    let state = State::new();
    let composer = state.social.stream.thread_composer;
    let at = MessageAt {
        account: account.clone(),
        place: place.clone(),
        id: post.id.clone(),
    };
    let to = WriteTo {
        place: PlaceRef {
            account: account.clone(),
            id: place.clone(),
        },
        reply_to: Some(post.id.clone()),
    };
    composer.writes(&thread_key(&at), Some(to));
    let file = disk_item(
        &commands,
        Some(&account),
        picture(dir.path()),
        "sweep-8x.png".into(),
    );
    composer
        .tray
        .update(|t| t.push(composer.numbered(file.unwrap())));
    composer.typed("And at eight, where the aliasing goes away.".into());
    state.send_social(composer);
    assert_eq!(composer.error.get(), None);
    assert!(composer.tray.with(Vec::is_empty), "the composer is cleared");

    // Its answer is lost: the provider took it, and it is sent again.
    provider.faults().drop_answers("POST", "/messages", 1);
    let first = rt.block_on(wait(social.send_outbox(&account))).unwrap();
    assert_eq!((first.sent, first.failed), (0, 1));
    let second = rt.block_on(wait(social.send_outbox(&account))).unwrap();
    assert_eq!((second.sent, second.failed), (1, 0));
    let replies: Vec<_> = provider
        .messages(&group, &channel)
        .into_iter()
        .filter(|m| {
            m.reference
                .as_ref()
                .is_some_and(|r| r.id.as_str() == post.id)
        })
        .collect();
    assert_eq!(replies.len(), 1, "made once, however often it was sent");
    // A reply is a plain message that refers to the post (§7.1): its type
    // left out, which the provider keeps as "message".
    assert_eq!(replies[0].kind, MessageType::Message);
    let attached = &replies[0].attachments;
    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0].mime, "image/png");

    // The reader shows it under the post, its picture with it.
    let loaded = crate::social_reader_load::load(&commands, &at)
        .unwrap()
        .unwrap();
    assert_eq!(loaded.replies.len(), 1);
    let reply = &loaded.replies[0];
    assert!(reply.item.posted && reply.item.pending.is_none());
    assert_eq!(reply.item.message.id, replies[0].id.as_str());
    assert!(
        reply.html.contains("where the aliasing goes away"),
        "{}",
        reply.html
    );
    assert_eq!(reply.media.len(), 1);
    assert_eq!(reply.media[0].kind, Kind::Picture);
}
