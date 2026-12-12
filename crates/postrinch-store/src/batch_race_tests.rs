//! A batch ([`Store::in_one_write`]) never commits over what another writer
//! committed to an object after the batch read it: it runs again, and what
//! the other writer did stays.
//!
//! The other writer here is the real one, on its own thread: it commits
//! its change to the message while the batch is under way, then waits for
//! a lock the batch holds, as it would in the app.

use std::thread;
use std::time::{Duration, Instant};

use postrinch_model::{MessageChange, ProviderMessageId};

use super::tests::{ME, address, message, store};
use crate::keys::scoped;
use crate::messages::{CONTENT, TYPE};
use crate::{Store, StoreError, StoreResult};

/// Wait until `done` says the other writer's change is committed.
fn until(mut done: impl FnMut() -> StoreResult<bool>) {
    let began = Instant::now();
    while !done().unwrap() {
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "the other writer never committed"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn search_text(store: &Store, id: &str) -> String {
    let key = scoped(&address(ME), id);
    let content = store.find(CONTENT, "key", &key).unwrap().unwrap();
    content.str("search_text").unwrap()
}

#[test]
fn a_batch_storing_headers_keeps_a_body_downloaded_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let me = address(ME);
    let headers = message("m1", "t1", "bob@example.org", &[ME], 100, &["INBOX"]);
    store.put_message(&headers, None).unwrap();
    let mut downloaded = headers.clone();
    downloaded.downloaded = true;
    downloaded.body_text = "the whole body".into();
    let mut runs = 0;
    let mut backfill = None;
    store
        .in_one_write(|s| {
            runs += 1;
            s.put_message(&headers, None)?;
            if runs == 1 {
                // Backfill downloads it after the batch read it as headers
                // only, and before the batch commits.
                let other = store.clone();
                let downloaded = downloaded.clone();
                backfill = Some(thread::spawn(move || {
                    other.put_message(&downloaded, Some(b"Subject: x\r\n\r\nthe whole body"))
                }));
                until(|| Ok(search_text(&store, "m1").contains("the whole body")));
            }
            Ok::<_, StoreError>(())
        })
        .unwrap();
    backfill.unwrap().join().unwrap().unwrap();
    assert_eq!(runs, 2, "the batch ran again");
    let m1 = store.message(&me, &ProviderMessageId("m1".into()));
    assert!(m1.unwrap().unwrap().downloaded, "still downloaded");
    assert!(search_text(&store, "m1").contains("the whole body"));
}

#[test]
fn a_batch_storing_a_message_unread_keeps_a_read_mark_made_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let me = address(ME);
    let mut unread = message("m1", "t1", "bob@example.org", &[ME], 100, &["INBOX"]);
    unread.flags.unread = true;
    store.put_message(&unread, None).unwrap();
    let id = ProviderMessageId("m1".into());
    let is_unread = |store: &Store| -> StoreResult<bool> {
        let m1 = store.message_id(&me, &id)?;
        store.get(TYPE, m1)?.bool("unread")
    };
    let mut runs = 0;
    let mut window = None;
    store
        .in_one_write(|s| {
            runs += 1;
            // The provider still says it is unread.
            s.put_message(&unread, None)?;
            if runs == 1 {
                // The person reads it in the window meanwhile.
                let (other, me, id) = (store.clone(), me.clone(), id.clone());
                window = Some(thread::spawn(move || {
                    other.change_messages(&me, &[id], &MessageChange::read())
                }));
                until(|| Ok(!is_unread(&store)?));
            }
            Ok::<_, StoreError>(())
        })
        .unwrap();
    window.unwrap().join().unwrap().unwrap();
    assert_eq!(runs, 2, "the batch ran again");
    assert!(!is_unread(&store).unwrap(), "still read");
}
