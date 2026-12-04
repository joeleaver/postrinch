//! An upload's steps, run in a chosen order against asking for the file
//! again, giving up on that, and Send.
//!
//! The runtime has one thread for the engine and one for the store's
//! calls, which run in the order they were made: after
//! [`World::store_idle`] every call made so far has run, and no task has
//! gone on from it yet. The file is never there, so its upload is refused
//! without a provider, and that is kept for the place it was for.

use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::sync::mpsc;
use std::task::Poll;
use std::time::Duration;

use postrinch_ofscp::{Options, Tls, Transport};
use postrinch_store::{ContentKind, SocialChange, SocialContent, SocialDraft, SocialPost};
use postrinch_sync_core::MemorySecrets;
use tempfile::TempDir;
use tokio::sync::broadcast::{Receiver, error::TryRecvError};

use super::*;
use crate::LiveEvent;
use crate::media::progress::file_key;

const ADA: &str = "ada@groups.example";
const A: &str = "https://groups.example/api/groups/g1/channels/a";
const B: &str = "https://groups.example/api/groups/g1/channels/b";

/// Ada's draft `d1`, and the picture it carries.
struct World {
    social: Social,
    events: Receiver<LiveEvent>,
    picture: DraftMedia,
    _dir: TempDir,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let transport = Transport::new(Tls::platform().unwrap(), Options::default()).unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        let social = Social::new(store, transport, Arc::new(MemorySecrets::default()));
        Self {
            events: social.live_events(),
            social,
            picture: DraftMedia::File {
                path: dir.path().join("gone.png"),
                mime: None,
            },
            _dir: dir,
        }
    }

    fn save(&self, place: &str, attachments: Vec<DraftMedia>) {
        let draft = SocialDraft {
            id: "d1".into(),
            account: ADA.into(),
            place: Some(place.into()),
            reply_to: None,
            updated: 1,
            kind: ContentKind::Chat,
            title: None,
            body: String::new(),
            tags: Vec::new(),
            cover: None,
            attachments,
            edits: None,
            proposal: None,
        };
        self.social.store.put_social_draft(&draft).unwrap();
    }

    fn save_with_picture(&self, place: &str) {
        self.save(place, vec![self.picture.clone()]);
    }

    /// Send the draft to [`A`] with its picture.
    fn send(&self) {
        let post = SocialChange::Post(SocialPost {
            kind: ContentKind::Chat,
            reply_to: None,
            content: SocialContent {
                attachments: vec![self.picture.clone()],
                ..SocialContent::default()
            },
        });
        let store = &self.social.store;
        store
            .queue_social_draft(ADA, "d1", Some(A), &post, 2)
            .unwrap();
    }

    fn file(&self) -> TrayFile {
        TrayFile {
            account: ADA.into(),
            draft: "d1".into(),
            media: self.picture.clone(),
            place: Some(A.into()),
        }
    }

    async fn ask(&self) {
        let asked = self.social.upload_draft_media(ADA, "d1", &self.picture);
        asked.await.unwrap();
    }

    /// Ask for the picture, saved with the draft for [`A`], and then for
    /// `change`, made before its upload finds where it goes up for; return
    /// as it has found that, and (unless the store's thread was so quick
    /// that the upload went on in the last yield) not gone on from it.
    async fn ask_then(&self, change: impl FnOnce()) {
        self.save_with_picture(A);
        let key = file_key(ADA, "d1", &self.picture);
        let held = self.social.media.files.hold(key).await;
        self.ask().await;
        // Now it waits for the file's lock.
        tokio::task::yield_now().await;
        change();
        drop(held);
        // And now its look at the store is asked for.
        tokio::task::yield_now().await;
        self.store_idle();
    }

    /// Ask for the picture again, and let that run before the upload's
    /// task goes on.
    async fn ask_at_once(&self) {
        let mut asking = pin!(self.ask());
        // Done at once, when the store's thread was that quick.
        if !poll_once(asking.as_mut()).await {
            self.store_idle();
            asking.await;
        }
    }

    /// Wait, letting no task go on, until the store's calls so far ran.
    fn store_idle(&self) {
        let (done, ran) = mpsc::channel();
        tokio::task::spawn_blocking(move || done.send(()).unwrap());
        ran.recv().unwrap();
    }

    fn running(&self) -> usize {
        self.social.media.tray.of_draft(ADA, "d1").len()
    }

    /// Wait until nothing is running for the draft.
    async fn all_done(&self) {
        while self.running() > 0 {
            tokio::task::yield_now().await;
        }
    }

    /// The places the draft's uploads are kept for.
    fn kept_for(&self) -> Vec<Option<String>> {
        let kept = self.social.store.social_draft_uploads("d1").unwrap();
        kept.into_iter().map(|u| u.place).collect()
    }
}

/// Run `test` on the runtime described above.
fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let limit = Duration::from_secs(60);
        tokio::time::timeout(limit, test).await.expect("it ends");
    });
}

/// Run `what` until it first waits; returns whether it was done by then.
async fn poll_once<F: Future>(mut what: Pin<&mut F>) -> bool {
    poll_fn(|cx| Poll::Ready(what.as_mut().poll(cx).is_ready())).await
}

#[test]
fn a_draft_moved_back_as_its_upload_finds_its_place_has_its_file_kept() {
    run(async {
        let w = World::new();
        w.ask_then(|| w.save_with_picture(B)).await;
        w.save_with_picture(A);
        w.ask_at_once().await;
        w.all_done().await;
        assert_eq!(w.kept_for(), [Some(A.to_owned())]);
    });
}

#[test]
fn a_file_added_again_as_its_upload_finds_nothing_to_do_is_uploaded() {
    run(async {
        let w = World::new();
        w.ask_then(|| w.save(A, Vec::new())).await;
        w.save_with_picture(A);
        w.ask_at_once().await;
        w.all_done().await;
        assert_eq!(w.kept_for(), [Some(A.to_owned())]);
    });
}

#[test]
fn an_upload_finding_where_it_goes_up_for_lets_nothing_in_before_that_is_recorded() {
    run(async {
        let w = World::new();
        w.save_with_picture(A);
        let key = file_key(ADA, "d1", &w.picture);
        let held = w.social.media.files.hold(key).await;
        w.ask().await;
        tokio::task::yield_now().await;
        // The store's thread is busy, so the upload's look is under way.
        let (free, busy) = mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || busy.recv());
        drop(held);
        tokio::task::yield_now().await;
        let mut changing = pin!(w.social.media.tray.change());
        let let_in = poll_once(changing.as_mut()).await;
        free.send(()).unwrap();
        assert!(!let_in, "the upload is still finding its place");
        let _changing = changing.await;
        assert_eq!(w.running(), 1);
    });
}

#[test]
fn asking_for_a_file_and_giving_up_on_it_half_way_lets_nothing_in_between() {
    run(async {
        let w = World::new();
        w.save_with_picture(A);
        // The store's thread is busy, so the asking is under way.
        let (free, busy) = mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || busy.recv());
        {
            let mut asking = pin!(w.ask());
            assert!(!poll_once(asking.as_mut()).await);
        }
        let mut changing = pin!(w.social.media.tray.change());
        let let_in = poll_once(changing.as_mut()).await;
        free.send(()).unwrap();
        assert!(!let_in, "the asking still runs");
        let _changing = changing.await;
        assert_eq!(w.running(), 1);
    });
}

#[test]
fn an_upload_the_store_failed_is_told_unless_its_draft_was_sent() {
    run(async {
        let mut w = World::new();
        for sent in [false, true] {
            w.save_with_picture(A);
            if sent {
                w.send();
            }
            let tray = Arc::clone(&w.social.media.tray);
            let mut id = 0;
            tray.start(&Handle::current(), w.file(), |started| {
                id = started;
                std::future::pending()
            });
            let error = "the disk is full".to_owned();
            w.social.tray_upload_failed(w.file(), id, error).await;
            assert_eq!(w.running(), 0);
            match w.events.try_recv() {
                Ok(LiveEvent::DraftUpload(upload)) if !sent => {
                    assert!(matches!(upload.state, DraftUploadState::Failed { .. }));
                }
                Err(TryRecvError::Empty) if sent => {}
                other => panic!("sent: {sent}, told {other:?}"),
            }
        }
    });
}
