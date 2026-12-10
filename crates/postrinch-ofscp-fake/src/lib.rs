//! A fake OFSCP provider for tests of Postrinch's OFSCP client.
//!
//! Each [`FakeProvider`] holds its users, groups, channels, messages and
//! conversations in memory and serves the spec's HTTP endpoints and the
//! WebSocket (§7.1) over TLS on a loopback port. Start several to test
//! federation: each verifies the others' signatures by fetching keys
//! (§4.6) as a real provider would. Every request is checked as §4.5 says
//! and recorded ([`FakeProvider::requests`]); [`Faults`] switch on the
//! failures a client has to survive.
//!
//! Clients trust the crate's test root, [`root_certificate_der`] or
//! [`root_certificate_pem`]; the certificate is valid for `127.0.0.1` and
//! `localhost`.
//!
//! # What it does not serve
//!
//! Groups and channels are seeded ([`FakeProvider::create_group`],
//! [`FakeProvider::create_channel`], [`FakeProvider::create_call_channel`]),
//! not created or changed over REST. A call channel's call may be seeded
//! too: started, joined, left and ended by [`FakeProvider::start_call`]
//! and its kin, which tell the call's audience (§9.8). By default no calls
//! are advertised: every call command is refused, and the call endpoints
//! are not served. [`FakeProvider::host_calls`] makes the fake a call host
//! (§9), with the [`CallHosting`] a test chooses.
//! Invites (§5.6) and join requests (§5.7) are served, and their lists
//! are paged per §7.2: by `createdAt` and `requestedAt`, newest first,
//! ties broken by id; invites not expired, and pending requests only. A
//! join takes no body or any JSON; one that asks takes a `JoinCreate`,
//! its message at most 500 characters, and keeps it on the request.
//! Contacts, privacy and notification settings, push, webhooks, discovery, guests, account recovery and pre-signed uploads are
//! not served (`404`).

mod calls;
mod clock;
mod faults;
mod http;
mod inner;
mod ops;
mod problem;
mod provider;
mod random;
mod record;
mod seed;
mod server;
mod state;
mod tls;
mod verify;
mod ws;

pub use calls::{CallHosting, MeshSignal, SfuSignal};
pub use faults::{Faults, Hold};
pub use provider::FakeProvider;
pub use record::{Authentication, RecordedRequest};
pub use tls::{root_certificate_der, root_certificate_pem};
