//! Switchable faults: what a test turns on to see how the client copes.

use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use ofscp_core::ws::{CLOSE_AUTH_FAILED, CLOSE_REVOKED};

use crate::inner::Inner;

/// The faults' current settings, kept with the provider.
#[derive(Debug, Default)]
pub(crate) struct FaultState {
    /// Signed requests still to answer `503`, and the `Retry-After` to send.
    pub(crate) fail_next: u32,
    pub(crate) fail_retry_after: Option<u64>,
    /// At most this many events are replayed on resume; a longer gap is
    /// answered `truncated` (§7.1).
    pub(crate) replay_limit: Option<usize>,
    /// Every timeline event is delivered twice (at-least-once, §7.1).
    pub(crate) duplicate_events: bool,
    /// Every WebSocket `authenticate` fails (`error`, then close 4001).
    pub(crate) refuse_ws_auth: bool,
    /// Signed requests whose path ends with this (every one, for `""`)
    /// are answered `401` before they are checked.
    pub(crate) refuse_signatures: Option<String>,
    /// Signed `GET`s whose path ends with this are answered `500`.
    pub(crate) fail_reads: Option<String>,
    /// Signed `GET`s whose path ends with this and that carry a `cursor`
    /// (pages after a list's first) are answered `500`.
    pub(crate) fail_next_pages: Option<String>,
    /// Signed `GET`s whose path ends with the first are answered `404`:
    /// only those that carry a `cursor`, where the second is true.
    pub(crate) hide_reads: Option<(String, bool)>,
    /// Every signed request to `/api/me/read-markers` is answered `404`.
    pub(crate) no_read_markers: bool,
    /// Every signed request to `/api/me/notification-settings` is answered
    /// `404`.
    pub(crate) no_notification_settings: bool,
    /// What a resume replays is not sent.
    pub(crate) withhold_replays: bool,
    /// How many of a channel's newest messages its pages leave out.
    pub(crate) leave_out_newest: usize,
    /// Answers to hold back, once they are worked out.
    pub(crate) hold_answers: Option<Arc<HeldAnswers>>,
    /// `POST /api/media` drops its connection after this many body bytes.
    pub(crate) cut_uploads_after: Option<usize>,
    /// `POST /api/media` bodies are read at this many bytes a second.
    pub(crate) upload_bytes_per_sec: Option<u64>,
    /// Signed requests to answer and then drop unanswered.
    pub(crate) drop_answers: Option<DropAnswers>,
    /// `GET /api/groups/{groupId}` leaves out the caller's `membership`.
    pub(crate) omit_membership: bool,
    /// `GET /media/…` is answered `302` to the same path on this origin.
    pub(crate) redirect_media: Option<String>,
    /// Every join of someone not yet a member is answered `403`.
    pub(crate) refuse_joins: bool,
    /// Signed requests whose path ends with this are answered with this
    /// status and `errorCode`.
    pub(crate) answer: Option<(String, u16, Option<String>)>,
    /// Member lists never end: each page's cursor leads back to one of
    /// this many.
    pub(crate) endless_members: Option<usize>,
    /// Channel message pages never end ([`Faults::endless_pages`]).
    pub(crate) endless_pages: Option<usize>,
    /// The federation policy denies every other provider (§8).
    pub(crate) deny_federation: bool,
    /// Verified group changes still to answer `429 too_many_requests`.
    pub(crate) busy_group_changes: u32,
    /// Registering a device key with a bootstrap token is answered with
    /// this status, as a proxy would: no problem details.
    pub(crate) refuse_key_registration: Option<u16>,
}

/// Which signed requests are carried out and then left unanswered.
#[derive(Debug, Clone)]
pub(crate) struct DropAnswers {
    pub(crate) method: String,
    pub(crate) suffix: String,
    /// How many more.
    pub(crate) left: u32,
}

/// The answers a [`Hold`] holds back.
#[derive(Debug)]
pub(crate) struct HeldAnswers {
    suffix: String,
    /// How many were caught.
    caught: tokio::sync::watch::Sender<usize>,
    released: tokio::sync::watch::Sender<bool>,
}

impl HeldAnswers {
    /// Wait here until released, with the answer to a signed `method`
    /// request to `path`, if it is one to hold.
    pub(crate) async fn pass(&self, method: &str, path: &str) {
        if method != "GET" || !path.ends_with(&self.suffix) {
            return;
        }
        self.caught.send_modify(|n| *n += 1);
        // It ends only by the release: the sender is this, and stays.
        let _ = self.released.subscribe().wait_for(|done| *done).await;
    }
}

/// How long [`Hold::caught`] waits.
const CAUGHT_WITHIN: Duration = Duration::from_secs(60);

/// Answers held back ([`Faults::hold_answers_ending`]), until dropped.
pub struct Hold {
    held: Arc<HeldAnswers>,
    inner: Arc<Inner>,
}

impl Hold {
    /// Wait until `n` answers in all have been caught.
    ///
    /// # Panics
    /// If they are not for a minute: they were never asked for, or are ones
    /// that are not held.
    pub async fn caught(&self, n: usize) {
        let mut caught = self.held.caught.subscribe();
        let caught = caught.wait_for(|c| *c >= n);
        if tokio::time::timeout(CAUGHT_WITHIN, caught).await.is_err() {
            panic!("{n} answers to {} were never caught", self.held.suffix);
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut faults = self.inner.faults.lock().unwrap();
        faults
            .hold_answers
            .take_if(|now| Arc::ptr_eq(now, &self.held));
        self.held.released.send_replace(true);
    }
}

impl FaultState {
    /// Whether the answer to a signed `method` request to `path` is to be
    /// dropped; counts it if so.
    pub(crate) fn take_drop_answer(&mut self, method: &str, path: &str) -> bool {
        let Some(drop) = &mut self.drop_answers else {
            return false;
        };
        if !drop.method.eq_ignore_ascii_case(method) || !path.ends_with(&drop.suffix) {
            return false;
        }
        drop.left -= 1;
        if drop.left == 0 {
            self.drop_answers = None;
        }
        true
    }
}

/// The faults of one provider, from [`FakeProvider::faults`](crate::FakeProvider::faults).
/// Every switch takes effect at once and stays until it is changed.
#[derive(Clone)]
pub struct Faults {
    pub(crate) inner: Arc<Inner>,
}

impl Faults {
    /// Answer the next `n` **signed** requests with `503
    /// service_unavailable` (and `Retry-After` when given) before checking
    /// them, as a provider does while its keys or replay store are not
    /// ready (§4.5). Unsigned requests are not counted.
    pub fn fail_next(&self, n: u32, retry_after: Option<Duration>) {
        let mut f = self.inner.faults.lock().unwrap();
        f.fail_next = n;
        f.fail_retry_after = retry_after.map(|d| d.as_secs());
    }

    /// Run this provider's clock `secs` seconds ahead of the real one
    /// (behind, when negative). It drives the ±300 s check (§4.5 step 3),
    /// the `Date` header and every timestamp the provider writes.
    pub fn set_clock_offset(&self, secs: i64) {
        self.inner.clock.set_offset(SignedDuration::from_secs(secs));
    }

    /// Stop this provider's clock, or (`false`) run it again: all it writes
    /// while it is stopped is of the same second. The `Date` header runs on.
    pub fn stop_clock(&self, stop: bool) {
        self.inner.clock.stop(stop);
    }

    /// Revoke a device key as `DELETE /api/auth/device-keys/{keyId}` does
    /// (§4.7.1): it leaves the keys endpoint and every socket it signed in
    /// closes with 4003. Returns whether there was such an active key.
    pub fn revoke_key(&self, key_id: &str) -> bool {
        self.inner.revoke_key(key_id)
    }

    /// Close every WebSocket with `code` (4001 or 4003 per §7.1, or an RFC
    /// 6455 code such as 1001).
    pub fn close_sockets(&self, code: u16) {
        self.inner.hub.close_all(code);
    }

    /// Close every WebSocket with 4001 (authentication failed, §7.1).
    pub fn close_sockets_auth_failed(&self) {
        self.close_sockets(CLOSE_AUTH_FAILED);
    }

    /// Close every WebSocket with 4003 (credentials revoked, §7.1) without
    /// revoking anything.
    pub fn close_sockets_revoked(&self) {
        self.close_sockets(CLOSE_REVOKED);
    }

    /// Drop every connection, HTTP and WebSocket, without a close frame or
    /// TLS close_notify: the network failing under the client.
    pub fn drop_sockets(&self) {
        self.inner.hub.drop_all();
        self.inner.conns.abort_all();
    }

    /// Answer every **signed** request `401 unauthorized` before checking
    /// it, as a provider does that cannot get the signer's keys from their
    /// home provider (§4.6). Unsigned requests are answered as usual.
    pub fn refuse_signatures(&self, on: bool) {
        self.inner.faults.lock().unwrap().refuse_signatures = on.then(String::new);
    }

    /// As [`Faults::refuse_signatures`], for only the signed requests
    /// whose path ends with `suffix` (such as `/channels`), as when one
    /// part of a provider cannot check the signer yet. It replaces the
    /// switch; `refuse_signatures(false)` turns it off.
    pub fn refuse_signatures_ending(&self, suffix: &str) {
        self.inner.faults.lock().unwrap().refuse_signatures = Some(suffix.to_owned());
    }

    /// Answer every **signed** request whose path ends with `suffix`
    /// `status`, with `code` as its `errorCode`; without one, as a proxy in
    /// front of the provider would: no problem details at all. It stays
    /// until [`Faults::answer_as_usual`].
    pub fn answer_ending(&self, suffix: &str, status: u16, code: Option<&str>) {
        self.inner.faults.lock().unwrap().answer =
            Some((suffix.to_owned(), status, code.map(str::to_owned)));
    }

    /// Answer every registration of a device key with a bootstrap token
    /// (`POST /api/auth/device-keys`, §4.3) `status`, with no problem
    /// details, as a proxy in front of the provider would; the login before
    /// it goes on as usual. `None` to stop.
    pub fn refuse_key_registration(&self, status: Option<u16>) {
        self.inner.faults.lock().unwrap().refuse_key_registration = status;
    }

    /// Turn [`Faults::answer_ending`] off.
    pub fn answer_as_usual(&self) {
        self.inner.faults.lock().unwrap().answer = None;
    }

    /// Member lists come in pages that never end, with nobody on them: the
    /// cursor of each leads round `cursors` of them, so `1` gives back the
    /// cursor it was asked with, and `usize::MAX` never gives one twice.
    /// `None` to stop.
    pub fn endless_members(&self, cursors: Option<usize>) {
        self.inner.faults.lock().unwrap().endless_members = cursors;
    }

    /// Channel message pages never end, as with a provider whose cursors
    /// are broken: the newest page is as it is, but its `next` leads to a
    /// page with nothing on it, and so does each one's after it, round
    /// `cursors` of them (`1` gives back the cursor it was asked with;
    /// `usize::MAX` never gives one twice). A cursor given before the
    /// fault was turned on is refused (`400`), as the provider no longer
    /// knows it. `None` to stop.
    pub fn endless_pages(&self, cursors: Option<usize>) {
        self.inner.faults.lock().unwrap().endless_pages = cursors;
    }

    /// Deny federation with every other provider (§8 *Authorization*):
    /// their users' signed requests, and their `authenticate`, are answered
    /// `403 federation_denied` before the signature is checked.
    pub fn deny_federation(&self, on: bool) {
        self.inner.faults.lock().unwrap().deny_federation = on;
    }

    /// Answer every signed `GET` whose path ends with `suffix` `500
    /// internal_error`, as a provider failing to read one place, until
    /// `None`. Unlike a `503` it is not retried; unlike a `401` it says
    /// nothing about the key.
    pub fn fail_reads_ending(&self, suffix: Option<&str>) {
        self.inner.faults.lock().unwrap().fail_reads = suffix.map(str::to_owned);
    }

    /// As [`Faults::fail_reads_ending`], for only the reads that go on
    /// from a `cursor`: a list's first page is read, and those after it
    /// fail.
    pub fn fail_next_pages_ending(&self, suffix: Option<&str>) {
        self.inner.faults.lock().unwrap().fail_next_pages = suffix.map(str::to_owned);
    }

    /// Keep no read markers, as a provider may (§7.7): reading and moving
    /// them is answered `404` while on.
    pub fn no_read_markers(&self, on: bool) {
        self.inner.faults.lock().unwrap().no_read_markers = on;
    }

    /// Keep no notification settings, as a provider may (§10.2, §12):
    /// reading and changing them is answered `404` while on.
    pub fn no_notification_settings(&self, on: bool) {
        self.inner.faults.lock().unwrap().no_notification_settings = on;
    }

    /// Answer `404` to signed `GET`s whose path ends with `suffix`, as when
    /// the person may no longer read what is there; `None` to stop.
    pub fn hide_reads_ending(&self, suffix: Option<&str>) {
        self.inner.faults.lock().unwrap().hide_reads = suffix.map(|s| (s.to_owned(), false));
    }

    /// Answer `404` to signed `GET`s whose path ends with `suffix` for a
    /// page after the first (they carry a `cursor`); `None` to stop.
    pub fn hide_next_pages_ending(&self, suffix: Option<&str>) {
        self.inner.faults.lock().unwrap().hide_reads = suffix.map(|s| (s.to_owned(), true));
    }

    /// Leave a channel's newest `n` messages out of its pages, which go
    /// past them all the same, as a provider does with messages the reader
    /// may not see: a page of them alone has no messages, and a `next`.
    /// Events still bring them.
    pub fn leave_out_newest(&self, n: usize) {
        self.inner.faults.lock().unwrap().leave_out_newest = n;
    }

    /// Work out the answers to signed `GET`s whose path ends with
    /// `suffix`, and hold them back until what is given back is dropped:
    /// an answer says how things were when its request came, and arrives
    /// after what happens meanwhile. Replaces an earlier hold, which goes
    /// on holding what it caught.
    pub fn hold_answers_ending(&self, suffix: &str) -> Hold {
        let held = Arc::new(HeldAnswers {
            suffix: suffix.to_owned(),
            caught: tokio::sync::watch::Sender::new(0),
            released: tokio::sync::watch::Sender::new(false),
        });
        self.inner.faults.lock().unwrap().hold_answers = Some(Arc::clone(&held));
        Hold {
            held,
            inner: Arc::clone(&self.inner),
        }
    }

    /// Leave the caller's `membership` out of every group read, as a
    /// provider may, since the spec only asks for it (§5.5 SHOULD): a
    /// client then has to find itself in the member list.
    pub fn omit_membership(&self, on: bool) {
        self.inner.faults.lock().unwrap().omit_membership = on;
    }

    /// Answer every join of someone not yet a member `403 forbidden`,
    /// whatever the group's policy, as for a person who is banned (§13).
    pub fn refuse_joins(&self, on: bool) {
        self.inner.faults.lock().unwrap().refuse_joins = on;
    }

    /// Answer the next `n` group changes (a join, an invite's redemption,
    /// an approval or a leave) `429 too_many_requests` with `Retry-After:
    /// 1`, as a provider does when the caller already has 16 of that kind
    /// in flight, or its provider's actors 64. The signature is checked
    /// first, so its nonce is spent: a retry must be signed afresh.
    pub fn busy_group_changes(&self, n: u32) {
        self.inner.faults.lock().unwrap().busy_group_changes = n;
    }

    /// Make every WebSocket `authenticate` fail with `error`
    /// (`unauthorized`) and close 4001.
    pub fn refuse_ws_auth(&self, on: bool) {
        self.inner.faults.lock().unwrap().refuse_ws_auth = on;
    }

    /// Replay at most `limit` events on resume; beyond that the
    /// `subscribed` ack lists the channel as `truncated` and replays
    /// nothing, so the client backfills over REST (§7.1). `None` replays
    /// everything.
    pub fn set_replay_limit(&self, limit: Option<usize>) {
        self.inner.faults.lock().unwrap().replay_limit = limit;
    }

    /// Send no replay after the `subscribed` ack, as where the connection
    /// fails before it.
    pub fn withhold_replays(&self, on: bool) {
        self.inner.faults.lock().unwrap().withhold_replays = on;
    }

    /// Deliver every timeline event twice.
    pub fn duplicate_events(&self, on: bool) {
        self.inner.faults.lock().unwrap().duplicate_events = on;
    }

    /// Carry out the next `n` signed `method` requests whose path ends
    /// with `suffix`, then drop each one's connection instead of answering:
    /// the change is made, but the client never hears so, as when the
    /// network fails after the provider took a request. `n` of 0 turns it
    /// off.
    pub fn drop_answers(&self, method: &str, suffix: &str, n: u32) {
        self.inner.faults.lock().unwrap().drop_answers = (n > 0).then(|| DropAnswers {
            method: method.to_owned(),
            suffix: suffix.to_owned(),
            left: n,
        });
    }

    /// Drop the connection of a `POST /api/media` once `bytes` bytes of its
    /// body have arrived: an upload interrupted part-way.
    pub fn cut_uploads_after(&self, bytes: Option<usize>) {
        self.inner.faults.lock().unwrap().cut_uploads_after = bytes;
    }

    /// Answer every `GET` of a file with a redirect to the same path on
    /// `origin` (`https://host:port`), as a provider that keeps its files
    /// at another host does (§5.8).
    pub fn redirect_media(&self, origin: Option<&str>) {
        self.inner.faults.lock().unwrap().redirect_media = origin.map(str::to_owned);
    }

    /// Read `POST /api/media` bodies at most `bytes_per_sec`. The client
    /// is held back only once the socket buffers between them are full,
    /// so a small body is sent at once and only the response is late.
    /// Use bodies well past the buffers (several MiB on loopback) to slow
    /// the client's sending itself.
    pub fn slow_uploads(&self, bytes_per_sec: Option<u64>) {
        self.inner.faults.lock().unwrap().upload_bytes_per_sec = bytes_per_sec;
    }

    /// Restart the provider's in-memory replay store, as a restart would
    /// (§4.5 *Restarts*): every WebSocket closes with 1001, and until the
    /// provider's clock passes now + 300 s every signed request is answered
    /// `503` with the `Retry-After` the spec asks for. Requests signed
    /// with a timestamp from before then stay refused, so
    /// [`end_warm_up`](Self::end_warm_up) is how a test ends it early.
    pub fn restart_replay_store(&self) {
        let now = self.inner.clock.now();
        self.inner.replay.restart(now);
        self.inner.hub.close_all(1001);
    }

    /// End a replay-store warm-up now, as if its 300 s had passed.
    pub fn end_warm_up(&self) {
        self.inner.replay.end_warm_up();
    }

    /// When the replay-store warm-up ends, if one is running.
    pub fn warm_up_until(&self) -> Option<Timestamp> {
        self.inner.replay.warm_up_until(self.inner.clock.now())
    }
}
