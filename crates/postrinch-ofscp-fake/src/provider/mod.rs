//! The test-facing handle of one fake provider: start it, seed it, switch
//! its faults, inspect what it received.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use ofscp_core::signing::{VerifyingKey, encode_public_key};
use ofscp_core::wire::{
    Availability, Content, Message, MessageCreate, Notification, NotificationKind,
    NotificationSetting, NotificationSubject,
};
use ofscp_core::ws::{DmMessage, Event};
use ofscp_core::{Actor, Authority, DmId, LocalId};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::faults::Faults;
use crate::inner::Inner;
use crate::ops::messages;
use crate::random::token;
use crate::record::RecordedRequest;
use crate::state::{DeviceKey, User};
use crate::ws::hub::To;

mod groups;

/// One fake OFSCP provider on a loopback port, serving HTTPS and the
/// WebSocket with the crate's test certificate. Dropping it shuts it down.
pub struct FakeProvider {
    pub(crate) inner: Arc<Inner>,
    task: JoinHandle<()>,
}

impl Drop for FakeProvider {
    fn drop(&mut self) {
        self.task.abort();
        self.inner.conns.abort_all();
        // Upgraded WebSockets have left the HTTP registry; end them too.
        self.inner.hub.shut_down();
    }
}

impl FakeProvider {
    /// Start a provider on `127.0.0.1` and a free port. Its authority is
    /// `127.0.0.1:PORT`. Needs a running Tokio runtime.
    pub async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let authority = Authority::canonicalize(&format!("127.0.0.1:{port}"))
            .expect("an IP literal and a port form an authority");
        let inner = Arc::new(Inner::new(authority));
        let router = crate::http::router(inner.clone());
        let task = tokio::spawn(crate::server::serve(listener, router, inner.conns.clone()));
        Ok(Self { inner, task })
    }

    /// `127.0.0.1:PORT`, as actors and canonical strings carry it.
    pub fn authority(&self) -> Authority {
        self.inner.authority.clone()
    }

    /// `https://127.0.0.1:PORT`.
    pub fn base_url(&self) -> String {
        self.inner.base_url()
    }

    /// `wss://127.0.0.1:PORT/api/ws`.
    pub fn ws_url(&self) -> String {
        format!("wss://{}/api/ws", self.inner.authority.as_str())
    }

    /// The faults, switchable while the provider runs.
    pub fn faults(&self) -> Faults {
        Faults {
            inner: self.inner.clone(),
        }
    }

    /// Every HTTP request received so far, oldest first.
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.inner.log.lock().unwrap().clone()
    }

    /// How many HTTP requests were received so far: the length of
    /// [`FakeProvider::requests`], without copying them, for a test that
    /// checks often whether the provider is still being asked things.
    pub fn request_count(&self) -> usize {
        self.inner.log.lock().unwrap().len()
    }

    /// The actor `handle@authority` of this provider.
    ///
    /// # Panics
    /// If `handle` is not a valid handle (§2.1).
    pub fn actor(&self, handle: &str) -> Actor {
        Actor::parse_canonical(&format!("{handle}@{}", self.inner.authority.as_str()))
            .unwrap_or_else(|_| panic!("{handle:?} is not a valid handle"))
    }

    /// Create a user who can log in with `password` (§4.1.2).
    pub fn add_user(&self, handle: &str, password: &str) -> Actor {
        let actor = self.actor(handle);
        let now = self.inner.now();
        let user = User {
            actor: actor.clone(),
            password: password.to_owned(),
            display_name: None,
            avatar: None,
            bio: None,
            updated_at: now,
            availability: Availability::Online,
            status: None,
            last_seen: None,
            follows: Vec::new(),
            group_pointers: BTreeMap::new(),
            dm_pointers: BTreeMap::new(),
            read_markers: BTreeMap::new(),
            notifications: Vec::new(),
            notification_settings: Vec::new(),
        };
        self.inner
            .state
            .lock()
            .unwrap()
            .users
            .insert(handle.to_owned(), user);
        actor
    }

    /// Register a device key for a local user without the bootstrap
    /// exchange; returns its `key_id`.
    ///
    /// # Panics
    /// If `actor` is not a user of this provider.
    pub fn add_device_key(&self, actor: &Actor, key: VerifyingKey, device_name: &str) -> String {
        let mut state = self.inner.state.lock().unwrap();
        assert!(
            state.local_user(&self.inner.authority, actor).is_some(),
            "{actor} is not a user of this provider"
        );
        let key_id = format!("dk_{}", token(12));
        state.keys.insert(
            key_id.clone(),
            DeviceKey {
                handle: actor.handle().to_owned(),
                key,
                public_key: encode_public_key(&key),
                device_name: device_name.to_owned(),
                created_at: self.inner.now(),
                revoked: false,
            },
        );
        key_id
    }

    /// Post a chat message as `author`, under every rule a
    /// `message.create` meets; it is stored and fanned out to subscribers.
    ///
    /// # Panics
    /// If the rules refuse it (the author cannot post there, say).
    pub fn post_as(
        &self,
        author: &Actor,
        group: &LocalId,
        channel: &LocalId,
        text: &str,
    ) -> Message {
        let body = MessageCreate {
            client_message_id: None,
            kind: None,
            content: Content {
                text: text.to_owned(),
                mime: "text/plain".to_owned(),
            },
            attachments: None,
            reference: None,
            tags: None,
            mentions: None,
            title: None,
            summary: None,
            cover: None,
            metadata: None,
        };
        messages::create(&self.inner, author, group, channel, body, None)
            .unwrap_or_else(|p| panic!("the post was refused: {p:?}"))
            .into_inner()
    }

    /// Send `to`, a user here, a copy of `message`, held by the other
    /// participant's provider, with the cursor of what is held here of the
    /// conversation: whichever provider sends a private message's copy, it
    /// is the recipient's that holds it (§7.4).
    ///
    /// # Panics
    /// If nothing is held here of it.
    pub fn send_copy(&self, to: &Actor, dm: &DmId, message: &Message) {
        let state = self.inner.state.lock().unwrap();
        let rec = state.dms.get(dm).expect("a conversation held here");
        let event = Event::DmMessage(DmMessage {
            dm_id: dm.clone(),
            cursor: Some(rec.timeline.latest()),
            message: Box::new(message.clone()),
        });
        let to = To::Actors(std::slice::from_ref(to), None);
        self.inner.hub.publish(to, &event, None, 1);
    }

    /// Write the cursors of what is held here of `dm` with `tag` from now
    /// on, as `"{tag}.{seq}"`, so that they read the same as another
    /// provider's that does the same: cursors are each provider's own
    /// (§7.2), and nothing keeps two from writing one alike. Cursors given
    /// before are refused (`400`) from then on.
    ///
    /// # Panics
    /// If nothing is held here of it.
    pub fn set_dm_cursor_tag(&self, dm: &DmId, tag: &str) {
        let mut state = self.inner.state.lock().unwrap();
        let rec = state.dms.get_mut(dm).expect("a conversation held here");
        rec.timeline.set_tag(tag);
    }

    /// The messages a channel holds, oldest first, tombstones included.
    pub fn messages(&self, group: &LocalId, channel: &LocalId) -> Vec<Message> {
        let state = self.inner.state.lock().unwrap();
        state
            .channel(group, channel)
            .map(|(_, c)| c.timeline.messages().map(|s| s.message.clone()).collect())
            .unwrap_or_default()
    }

    /// The provider an upload was made for (its `target`, §5.8), by the
    /// attachment id it was given; `None` for an id never uploaded here.
    pub fn upload_target(&self, attachment: &LocalId) -> Option<Authority> {
        let state = self.inner.state.lock().unwrap();
        state.uploads.get(attachment).map(|u| u.target.clone())
    }

    /// Give every file here a new capability URL, as a provider whose URLs
    /// are short-lived does (§5.8 *Revocation*): the old ones are answered
    /// `404`, and messages read from now on carry the new ones.
    pub fn renew_media(&self) {
        let mut state = self.inner.state.lock().unwrap();
        crate::http::media::renew(&self.inner.base_url(), &mut state);
    }

    /// The notification settings `GET /api/me/notification-settings`
    /// gives `actor` (§10.1); none until set.
    ///
    /// # Panics
    /// If `actor` is not a user of this provider.
    pub fn set_notification_settings(&self, actor: &Actor, prefs: Vec<NotificationSetting>) {
        let mut state = self.inner.state.lock().unwrap();
        state
            .local_user_mut(&self.inner.authority, actor)
            .expect("no such user")
            .notification_settings = prefs;
    }

    /// Put an entry of `kind`, about `subject`, by `author`, in `to`'s
    /// notification feed (§10.1), as a provider of a later version may:
    /// any kind and subject, including ones this version cannot read.
    /// Nothing is sent live; the feed is read over REST.
    ///
    /// # Panics
    /// If `to` is not a user of this provider.
    pub fn notify(
        &self,
        to: &Actor,
        author: &Actor,
        kind: NotificationKind,
        subject: NotificationSubject,
    ) -> LocalId {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let id = state.ids.next("ntf_");
        let notification = Notification {
            id: id.clone(),
            kind,
            subject,
            author: author.clone(),
            created_at: now,
            seen_at: None,
            read_at: None,
        };
        state
            .local_user_mut(&self.inner.authority, to)
            .expect("no such user")
            .notifications
            .push(notification);
        id
    }

    /// The `cache_until` the keys endpoint gives (§4.6), from now.
    pub fn set_key_cache_ttl(&self, ttl: Duration) {
        self.inner.settings.lock().unwrap().key_cache_ttl = signed(ttl);
    }

    /// The advertised and enforced upload limit (§5.8).
    pub fn set_max_upload_bytes(&self, bytes: u64) {
        self.inner.settings.lock().unwrap().max_upload_bytes = bytes;
    }

    /// How long after creation chat lines and memos may be edited.
    pub fn set_edit_window(&self, window: Duration) {
        self.inner.settings.lock().unwrap().edit_window = signed(window);
    }

    /// The per-connection subscription cap (§7.1 *Limits*).
    pub fn set_subscription_cap(&self, cap: usize) {
        self.inner.settings.lock().unwrap().subscription_cap = cap;
    }

    /// Now on this provider's clock (offset by any skew fault).
    pub fn now(&self) -> Timestamp {
        self.inner.now()
    }

    /// How many WebSocket connections are signed in.
    pub fn signed_in_sockets(&self) -> usize {
        self.inner.hub.signed_in()
    }
}

fn signed(d: Duration) -> SignedDuration {
    SignedDuration::try_from(d).expect("a test duration fits a SignedDuration")
}
