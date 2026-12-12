//! Keeping the database's files in shape: one rewrite of old links and a
//! full compaction after an upgrade of the engine that changed how it
//! writes them.
//!
//! rhypedb writes its newer files with what opening needs to know about
//! them; files from before are read in full at every open until a
//! compaction rewrites them. The background compaction rewrites a store's
//! biggest file only rarely, so the first open after such an upgrade
//! compacts everything once, and says so in the store.
//!
//! Raw messages stored before attachments were kept apart are split once
//! too, so an attachment many of them carry is kept once (blobs/).

use std::time::Duration;

use rhypedb_engine::EngineError;
use rhypedb_engine::object::Value;

use crate::codec::{Fields, FieldsBuilder};
use crate::{SplitReport, Store, StoreResult};

const INFO: &str = "StoreInfo";
const COMPACTED_KEY: &str = "compacted";
/// The file layout the last full compaction wrote. Raise it when an engine
/// upgrade needs one more: 1, the files that say what opening needs
/// (rhypedb 2d53f5f); 2, the files that list the objects they hold, so
/// opening reads no object data (rhypedb ab8a3ed); 3, links without the
/// whole-object copies older engines wrote into them, which lists read
/// (rhypedb 122fd73, rewritten by `rewrite_covers` before the compaction);
/// 4, links whose copies of a message's thread and other to-one peers are
/// right, which older engines could leave stale (rhypedb v0.2.0, repaired by
/// the same rewrite); 5, full-text indexes in rhypedb 0.3's shorter key
/// layout (rhypedb#110), which it rebuilds in the background at the first
/// open: the rows it writes and the old ones it sweeps after stay spread
/// over the files, and lists and searches take nearly twice the CPU time,
/// until a compaction after the sweep rewrites them.
const LAYOUT: u32 = 5;
/// How long [`Store::compact_once`] waits for rhypedb's full-text builds
/// and sweeps: a couple of minutes on a big store, so past an hour one is
/// stuck, and the compaction is left for the next start.
const FULLTEXT_WAIT: Duration = Duration::from_secs(60 * 60);
/// How many times the link rewrite runs when it loses a write to a
/// concurrent writer; each run carries on where the last stopped.
const REWRITE_ATTEMPTS: usize = 5;

impl Store {
    /// Whether the store has not yet had the full compaction its files need,
    /// or its links' copies of their peers are not yet trusted.
    pub fn needs_compaction(&self) -> StoreResult<bool> {
        let key = Value::String(COMPACTED_KEY.into());
        Ok(match self.db.find_by_unique(INFO, "key", &key)? {
            Some(info) => Fields::new(INFO, info).u32("version")? < LAYOUT,
            None => true,
        } || !self.db.cover_peers_sound())
    }

    /// Compact the whole database once, if it has not been since the
    /// engine changed how it writes its files, then give the memory it took
    /// back to the system. Returns whether it compacted. Takes a while on a
    /// big store: run it off the window's thread.
    pub fn compact_once(&self) -> StoreResult<bool> {
        if !self.needs_compaction()? {
            return Ok(false);
        }
        // After the full-text indexes' rebuild and the sweep of their old
        // rows (search_ready.rs), or the compaction keeps those rows. A
        // build that failed runs again at the next open, and so does this.
        if !self.db.wait_for_fulltext_builds(FULLTEXT_WAIT) {
            tracing::warn!("full-text indexes not built: compacting at the next start");
            return Ok(false);
        }
        let mut attempt = 1;
        loop {
            match self.db.rewrite_covers() {
                Ok(stats) => {
                    tracing::info!(
                        "rewrote {} links and {} index entries",
                        stats.rev_edges_rewritten,
                        stats.index_entries_rewritten
                    );
                    break;
                }
                Err(EngineError::WriteConflict) if attempt < REWRITE_ATTEMPTS => attempt += 1,
                Err(e) => return Err(e.into()),
            }
        }
        self.db.storage().compact().map_err(EngineError::from)?;
        let fields = || {
            FieldsBuilder::new()
                .str("key", COMPACTED_KEY)
                .u32("version", LAYOUT)
        };
        self.upsert(
            INFO,
            "key",
            COMPACTED_KEY,
            fields().build(),
            fields().build(),
        )?;
        self.release_memory();
        Ok(true)
    }

    /// Have the next [`Store::compact_once`] compact the whole database
    /// again: after an upgrade that rewrote much of it, whose old copies go
    /// only when the files holding them are rewritten. The links are
    /// rewritten again too, as [`Store::compact_once`] always does first:
    /// minutes more on a big store, once.
    pub(crate) fn compact_again(&self) -> StoreResult<()> {
        let fields = || {
            FieldsBuilder::new()
                .str("key", COMPACTED_KEY)
                .u32("version", 0)
        };
        self.upsert(
            INFO,
            "key",
            COMPACTED_KEY,
            fields().build(),
            fields().build(),
        )?;
        Ok(())
    }

    /// Keep each raw message stored whole that has big attachments as a
    /// skeleton and its attachments instead, once: messages are stored so
    /// from the start now. Reads every raw message, so it takes a while on
    /// a big store: run it off the window's thread. Each message stays
    /// readable throughout, and a run stopped part way is finished by the
    /// next.
    pub fn split_raw_messages(&self) -> StoreResult<SplitReport> {
        // As a message being stored does, so that a collection either ends
        // before a message is split or sees all it stores.
        let hold = || self.referring.read().unwrap_or_else(|e| e.into_inner());
        Ok(self.blobs.split_whole_messages(hold)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(store.needs_compaction().unwrap());
        assert!(store.compact_once().unwrap());
        assert!(!store.needs_compaction().unwrap());
        assert!(!store.compact_once().unwrap());
        store.compact_again().unwrap();
        assert!(store.needs_compaction().unwrap());
        assert!(store.compact_once().unwrap());
        assert!(!store.needs_compaction().unwrap());
    }

    #[test]
    fn messages_are_split_only_where_no_collection_can_begin() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let picture = crate::blobs::test_mail::picture(100_000, 1);
        let raw = crate::blobs::test_mail::mail_with(&picture, "the picture");
        store.blobs.put(&raw).unwrap();
        let (done, finished) = std::sync::mpsc::channel();
        // As a collection beginning does.
        let beginning = store.referring.write().unwrap();
        let splitting = store.clone();
        let split = std::thread::spawn(move || {
            let report = splitting.split_raw_messages().unwrap();
            done.send(()).unwrap();
            report
        });
        let wait = std::time::Duration::from_millis(300);
        assert!(finished.recv_timeout(wait).is_err(), "split while held");
        drop(beginning);
        assert_eq!(split.join().unwrap().split, 1);
    }
}
