//! Opt-in interop against real OFSCP providers (Forumall, re-ofscp).
//! `tools/ofscp-interop.sh` starts the providers and runs these; CI runs
//! that script (docs/merging.md).
//!
//! Ignored by default. Local providers serve plain HTTP, and this client
//! speaks only HTTPS and WSS, so the tests put a TLS proxy in front of each
//! provider with a certificate they trust (`proxy.rs`):
//!
//! ```text
//! OFSCP_INTEROP_UPSTREAM=127.0.0.1:8444   # the provider's plain HTTP port
//! OFSCP_INTEROP_DOMAIN=localhost:8443     # its DOMAIN; the proxy listens here
//! cargo test -p postrinch-ofscp --test interop -- --ignored --nocapture
//! ```
//!
//! - `OFSCP_INTEROP_INVITE`: an account invite (§4.1.1), for a provider
//!   whose registration is not open (re-ofscp's is `invite`).
//! - `OFSCP_INTEROP_SKIP=rest-post` leaves out the REST post, for a
//!   provider older than it.
//! - `OFSCP_INTEROP_PEER_UPSTREAM` and `OFSCP_INTEROP_PEER_DOMAIN`: a second
//!   provider, for [`federation`]. The proxy on a domain's port also passes
//!   plain HTTP through, so the two providers can fetch each other's keys
//!   over loopback (Forumall's `FEDERATION_INSECURE_LOCALHOST`).
//!
//! A provider's `DOMAIN` must be its `OFSCP_INTEROP_…DOMAIN`, since
//! signatures bind to it (§4.4.2).

mod federation;
mod one_provider;
mod proxy;

use std::sync::Arc;
use std::time::Duration;

use ofscp_core::wire::{Content, MessageCreate, RegistrationRequest};
use ofscp_core::ws::Event;
use ofscp_core::{Authority, LocalId};
use postrinch_ofscp::http::Client;
use postrinch_ofscp::ws::{Events, Incoming};
use postrinch_ofscp::{Endpoint, Options, Tls, Transport};

pub const PASSWORD: &str = "interop-password-0123456789";

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set; see tests/interop/main.rs"))
}

/// The provider at `OFSCP_INTEROP_DOMAIN`.
fn domain() -> Authority {
    Authority::canonicalize(&env("OFSCP_INTEROP_DOMAIN")).expect("an authority")
}

/// The second provider, at `OFSCP_INTEROP_PEER_DOMAIN`.
fn peer_domain() -> Authority {
    Authority::canonicalize(&env("OFSCP_INTEROP_PEER_DOMAIN")).expect("an authority")
}

/// A transport that trusts the proxies' certificate.
fn transport() -> Transport {
    Transport::new(
        Tls::with_extra_roots(vec![proxy::root().to_vec()]).expect("tls"),
        Options::default(),
    )
    .expect("a transport")
}

/// Different in every call and every run, as providers keep their
/// accounts and messages between runs against the same data.
fn unique() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .subsec_nanos();
    format!("{}x{nanos:x}", std::process::id())
}

/// A handle no earlier run took.
fn handle(who: &str) -> String {
    format!("{who}{}", unique())
}

/// A new account `handle` on `domain`, with a device key: registration
/// (§4.1.1, with `invite` when the provider asks for one) and the bootstrap
/// token's key registration (§4.2).
async fn sign_up(
    transport: &Transport,
    domain: &Authority,
    handle: &str,
    invite: Option<String>,
) -> Client {
    let provider = transport.provider(Endpoint::new(domain.clone()));
    let bootstrap = provider
        .register(&RegistrationRequest {
            handle: handle.to_owned(),
            password: PASSWORD.to_owned(),
            recovery_email: None,
            invite_token: invite,
        })
        .await
        .expect("registration");
    let identity = provider
        .register_device(handle, &bootstrap, "postrinch interop")
        .await
        .expect("a device key");
    transport.client(Arc::new(identity), Endpoint::new(domain.clone()))
}

/// Read events until the `message.created` for `id`, which must be in
/// `channel`.
async fn wait_for_created(events: &mut Events, id: &LocalId, channel: &LocalId) {
    let created = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match events.recv().await.expect("an event") {
                Incoming::Event(frame) => match frame.body {
                    Event::MessageCreated(created) if &created.message.id == id => return created,
                    other => println!("event: {}", other.kind()),
                },
                Incoming::Closed(reason) => panic!("closed: {reason}"),
            }
        }
    })
    .await
    .expect("message.created over the socket");
    assert_eq!(&created.channel_id, channel);
}

/// A plain-text message, its client id naming `via`.
fn message(via: &str) -> MessageCreate {
    MessageCreate {
        client_message_id: Some(format!("interop-{via}-{}", unique())),
        kind: None,
        content: Content {
            text: format!("hello over {via}"),
            mime: "text/plain".into(),
        },
        attachments: None,
        reference: None,
        tags: None,
        mentions: None,
        title: None,
        summary: None,
        cover: None,
        metadata: None,
    }
}
