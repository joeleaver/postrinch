//! Editing a published article against a fake provider: a file added
//! while editing goes up at once, through the draft the changes are kept
//! in, and Save sends the edit with the file up already.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use postrinch_commands::Commands;
use postrinch_ofscp::ofscp_core::wire::MessageCreate;
use postrinch_ofscp::{Endpoint, Options, RetryPolicy, Tls, Transport};
use postrinch_ofscp_fake::{FakeProvider, root_certificate_der};
use postrinch_social::{DraftUploadState, Social};
use postrinch_store::Store;
use postrinch_sync_core::MemorySecrets;
use serde_json::json;

use crate::actions::Engine;
use crate::social_compose_join::disk_item;
use crate::social_writer_files::Goes;
use crate::state::State;

const PASSWORD: &str = "a-test-password-0123";

/// The longest any one wait takes before the test fails.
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

/// `what`, failing the test where it takes longer than [`LONGEST`].
async fn wait<T>(what: impl Future<Output = T>) -> T {
    tokio::time::timeout(LONGEST, what)
        .await
        .expect("the provider answers in time")
}

#[test]
fn a_file_added_while_editing_a_post_goes_up_at_once_and_with_the_edit() {
    rinch::core::reactive::mark_host_thread();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let provider = rt.block_on(FakeProvider::start()).unwrap();
    let ada = provider.add_user("ada", PASSWORD);
    let group = provider.create_group(&ada, "Synth Makers");
    let channel = provider.create_channel(&group, "blog");
    let transport = transport();
    let endpoint = Endpoint::new(provider.authority());

    // Ada's article, posted from another client of hers.
    let elsewhere = transport.provider(endpoint.clone());
    let signed_in = elsewhere.sign_in("ada", PASSWORD, "ada's other");
    let identity = rt.block_on(wait(signed_in)).unwrap();
    let client = transport.client(Arc::new(identity), endpoint);
    let article: MessageCreate = serde_json::from_value(json!({
        "type": "article",
        "title": "Ladder filters",
        "content": { "mime": "text/markdown", "text": "Four poles." },
    }))
    .unwrap();
    rt.block_on(wait(client.post_message(&group, &channel, &article)))
        .unwrap();

    // Her Postrinch, synced, with the engine to upload through.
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
    let engine = Engine {
        runtime: rt.handle().clone(),
        social: social.clone(),
    };
    crate::actions::init_with_engine(Rc::new(commands.clone()), engine);

    // ✎ on it, and a picture added after its text.
    let state = State::new();
    let writer = state.social.writer;
    writer.places.set(commands.social_places().unwrap());
    let item = commands
        .social_message(&account, &place, &post.id)
        .unwrap()
        .unwrap();
    state.edit_social_post(&item);
    assert!(writer.open.get() && writer.is_editing());
    let path = dir.path().join("sweep.png");
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 40, 40, 255]))
        .save(&path)
        .unwrap();
    let file = disk_item(&commands, Some(&account), path, "sweep.png".into());
    writer.made(writer.session.get(), Goes::After, 1, Ok(vec![file]));
    assert_eq!(writer.error.get(), None);

    // It goes up at once: the editor hears so, and it is up soon.
    let draft = writer.draft.get().expect("the changes are kept as a draft");
    let heard = writer.uploads.get();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0].draft, draft);
    let started = Instant::now();
    loop {
        rinch::core::reactive::drain_main_callbacks();
        let told = social.draft_uploads(&account, &draft).unwrap();
        if told
            .iter()
            .any(|u| matches!(u.state, DraftUploadState::Uploaded { .. }))
        {
            break;
        }
        assert!(started.elapsed() < LONGEST, "still going up: {told:?}");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Save sends the edit, the file up already going with it.
    state.publish_post();
    assert_eq!(writer.error.get(), None);
    assert!(!writer.open.get());
    let outbox = commands.social_outbox(&account).unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(
        outbox[0].uploads.len(),
        1,
        "the file up already goes with it"
    );
    assert!(commands.social_drafts().unwrap().is_empty());
    let sent = rt.block_on(wait(social.send_outbox(&account))).unwrap();
    assert_eq!((sent.sent, sent.failed), (1, 0));
    let messages = provider.messages(&group, &channel);
    assert_eq!(messages.len(), 1, "an edit, not a new post");
    let attached = &messages[0].attachments;
    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0].mime, "image/png");
}
