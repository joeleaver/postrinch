//! A fake home provider with Ada on it, signed in on her "phone" too (to
//! set things up as another device would), and a social engine.

use std::sync::Arc;
use std::time::Duration;

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::DeviceKeyInfo;
use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use postrinch_ofscp::{Endpoint, Options, RetryPolicy, Tls, Transport};
use postrinch_ofscp_fake::{FakeProvider, RecordedRequest, root_certificate_der};
use postrinch_social::{Added, DeviceKeys, Social};
use postrinch_store::{SocialMessage, Store, social_account_key};
use postrinch_sync_core::MemorySecrets;

pub const PASSWORD: &str = "a-test-password-0123";

pub const DEVICE: &str = "Postrinch under test";

/// The longest a test waits for one thing: longer than a request takes
/// before it is given up, retries and all. Waits on the engine's work give
/// up sooner if it stops working (`crate::waiting`).
pub const LONGEST: Duration = Duration::from_secs(120);

/// What `asked` comes to, failing where that takes for ever ([`LONGEST`]),
/// with the line that waited: a hang fails the test, with where it hung,
/// instead of holding up the run. For one call of the engine's, which
/// gives up on its own requests sooner than that.
#[track_caller]
pub fn in_time<T>(asked: impl Future<Output = T>) -> impl Future<Output = T> {
    let at = std::panic::Location::caller();
    async move {
        tokio::time::timeout(LONGEST, asked)
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "gave up waiting for the call at {at}: no answer in {LONGEST:?} in all, \
                 the longest any wait may take (longer than a request takes before \
                 it is given up, retries and all): it hangs"
                )
            })
    }
}

/// A transport that trusts the fakes, with quick retries.
pub fn transport() -> Transport {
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

pub struct Home {
    pub provider: FakeProvider,
    pub social: Social,
    pub keys: Arc<MemorySecrets>,
    pub ada: Actor,
    /// Ada on another device, with a key of its own.
    pub phone: Client,
    pub transport: Transport,
    _dir: tempfile::TempDir,
}

pub async fn home() -> Home {
    let provider = FakeProvider::start().await.unwrap();
    let ada = provider.add_user("ada", PASSWORD);
    let transport = transport();
    let endpoint = Endpoint::new(provider.authority());
    let phone = transport.provider(endpoint.clone());
    let phone = in_time(phone.sign_in("ada", PASSWORD, "phone")).await;
    let phone = phone.expect("the phone signs in");
    let phone = transport.client(Arc::new(phone), endpoint);
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let keys = Arc::new(MemorySecrets::default());
    let social = Social::new(store, transport.clone(), keys.clone()).with_device_name(DEVICE);
    Home {
        provider,
        social,
        keys,
        ada,
        phone,
        transport,
        _dir: dir,
    }
}

impl Home {
    /// Ada's actor, as the store keys her account.
    pub fn account(&self) -> String {
        self.ada.to_string()
    }

    /// Another engine over the same store and transport, keeping keys in
    /// `keys`.
    pub fn social_with_keys(&self, keys: Arc<dyn DeviceKeys>) -> Social {
        Social::new(self.social.store().clone(), self.transport.clone(), keys)
            .with_device_name(DEVICE)
    }

    /// Add Ada's account.
    pub async fn add(&self) -> Added {
        let account = self.account();
        let found = in_time(self.social.look_up(&account)).await;
        let found = found.expect("look-up");
        in_time(self.social.add(&found, PASSWORD))
            .await
            .expect("add")
    }

    /// The keychain entry kept for Ada.
    pub fn key_entry(&self) -> Option<String> {
        self.keys
            .get_key(&social_account_key(&self.account()))
            .unwrap()
    }

    /// Ada's registered device keys, as her phone sees them.
    pub async fn device_keys(&self) -> Vec<DeviceKeyInfo> {
        self.phone
            .device_keys()
            .await
            .expect("the device keys")
            .keys
    }

    /// A user of the home provider, with a group Ada is in and a channel.
    pub fn bob_with_group(&self) -> (Actor, LocalId, LocalId) {
        let bob = self.provider.add_user("bob", PASSWORD);
        let group = self.provider.create_group(&bob, "Bob's group");
        let channel = self.provider.create_channel(&group, "general");
        self.provider.add_member(&group, &self.ada, "member");
        (bob, group, channel)
    }

    /// The messages kept for a place, oldest first.
    pub fn messages(&self, place: &str) -> Vec<SocialMessage> {
        let mut found = self
            .social
            .store()
            .social_place_messages(&self.account(), place)
            .unwrap();
        found.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
        found
    }
}

/// `https://{provider}/api/groups/{group}/channels/{channel}`.
pub fn channel_uri(provider: &FakeProvider, group: &LocalId, channel: &LocalId) -> String {
    format!(
        "https://{}/api/groups/{group}/channels/{channel}",
        provider.authority()
    )
}

/// `https://{provider}/api/groups/{group}`.
pub fn group_uri(provider: &FakeProvider, group: &LocalId) -> String {
    format!("https://{}/api/groups/{group}", provider.authority())
}

/// The recorded requests to `path`, oldest first.
pub fn requests_to(provider: &FakeProvider, path: &str) -> Vec<RecordedRequest> {
    provider
        .requests()
        .into_iter()
        .filter(|r| r.path == path)
        .collect()
}
