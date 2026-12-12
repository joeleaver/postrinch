//! Postrinch's local store.
//!
//! Every read and write of the rhypedb database lives here, behind [`Store`];
//! no other crate names a rhypedb type. The one place the schema shows
//! through is a saved view's query, which is written in rhypedb's query
//! language against the `Message` type in `schema.rhype`. Raw messages are kept beside
//! the database in a content-addressed blob directory, because a message
//! with attachments can run to megabytes and has no business in the LSM tree.

mod accounts;
mod answered;
mod answers;
mod backfill;
mod batch;
mod blobs;
mod bodies_once;
mod calendars;
mod codec;
mod duplicates;
mod error;
#[cfg(any(test, feature = "faults"))]
mod faults;
mod find;
mod format;
mod garbage;
mod gate;
mod imap_attempts;
mod imap_state;
mod keys;
mod labels;
mod leftovers;
mod mailboxes;
mod messages;
mod objects;
mod outbox;
mod outbox_cache;
mod outgoing;
mod outgoing_put_off;
mod people;
mod people_written;
mod removal;
mod removal_record;
mod rules;
mod search_ready;
mod search_terms;
mod seen;
mod sent_filing;
mod social;
mod staged;
mod staging;
mod threads;
mod upkeep;
mod views;
mod written;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use rhypedb_engine::database::Database;

pub use blobs::SplitReport;
pub use error::{StoreError, StoreResult};
pub use find::{Find, Found};
pub use garbage::KeptHold;
pub use mailboxes::{LabelStats, MessageEntry, ThreadEntry};
pub use outbox::OutboxEntry;
pub use outgoing::{Outgoing, OutgoingKind, SendStage};
pub use outgoing_put_off::PutOff;
pub use people::PersonEntry;
pub use removal::Removed;
pub use removal_record::person_mark;
pub use search_ready::{IndexProgress, SearchState};
pub use search_terms::{SearchToken, search_tokens, server_texts};
pub use sent_filing::SentBackOff;
pub use social::*;
pub use written::MessageCounts;

/// Label stats by account key, each with the write count it was read at.
/// Undownloaded messages by account key, and when they were counted.
type KeptCounts = (std::time::Instant, HashMap<String, usize>);
type KeptStats = HashMap<String, (u64, HashMap<String, LabelStats>)>;

const SCHEMA: &str = include_str!("schema.rhype");

/// The store: one rhypedb database and two blob directories under a root:
/// one for what must be kept, one for the social media cache.
///
/// Cheap to clone; clones share the open database. Every method is a
/// complete operation the caller can retry: none leaves the store in a
/// state a repeat of the same call does not repair.
#[derive(Clone)]
pub struct Store {
    db: Arc<Database>,
    blobs: blobs::Blobs,
    /// The social media cache: fetched pictures, videos and files, kept
    /// up to a size and evicted least recently used first
    /// (social/media_cache.rs). Only [`SocialMedia`] records refer to its
    /// blobs, so it is apart from `blobs`, whose blobs are never evicted.
    media_cache: blobs::Blobs,
    root: PathBuf,
    /// Held while an outbox entry takes the next sequence number.
    outbox_lock: Arc<Mutex<()>>,
    /// The order of the social places whose pages were read
    /// (social/timeline.rs).
    timelines: Arc<social::Timelines>,
    /// The outbox in memory, once read (outbox_cache.rs).
    outbox_cache: Arc<Mutex<Option<outbox_cache::OutboxCache>>>,
    /// Held while a thread's latest activity is read and written, as sync
    /// stores several messages of one thread at once. Taken after
    /// `content_lock`, before `people_lock`.
    thread_lock: Arc<Mutex<()>>,
    /// Held while a message the person sent is added to how much its
    /// people were written to, and while that is worked out again
    /// (people_written.rs). Taken after `thread_lock`, before `gate`.
    people_lock: Arc<Mutex<()>>,
    /// Held while an account's rules are read and written back.
    rules_lock: Arc<Mutex<()>>,
    /// Held while an account is added or its removal begins or ends, and
    /// while its IMAP settings are written, or read and written back
    /// (sent_filing.rs). Taken before `outbox_lock` and `referring`.
    account_lock: Arc<Mutex<()>>,
    /// Held while an account's sync cursor is read, changed and written
    /// back ([`Store::update_sync_cursor`]), as several connections of one
    /// account change it.
    cursor_lock: Arc<Mutex<()>>,
    /// Held while a social object is read, changed and written back, and
    /// while a social change takes the next sequence number (social/).
    social_lock: Arc<Mutex<()>>,
    /// How many writes have gone through since the store opened.
    writes: Arc<AtomicU64>,
    /// Each account's label stats, with [`Store::writes`] as it was when
    /// they were read: good until the next write.
    stats: Arc<Mutex<KeptStats>>,
    /// How many messages each account has not downloaded, and when that
    /// was counted (see backfill.rs).
    undownloaded: Arc<Mutex<Option<KeptCounts>>>,
    /// Which accounts are here (gate.rs): held only to look or change it,
    /// so it can be asked any time. Taken last.
    here: Arc<RwLock<gate::Here>>,
    /// Read during every write; written while an account's removal begins
    /// and each time a removal deletes something, when no write may be
    /// under way. Taken before `here`.
    gate: Arc<RwLock<()>>,
    /// The account this store writes for, if it is bound to one
    /// ([`Store::bound_to`]): its key and its number in `here`.
    bound: Option<(String, u64)>,
    /// Read while something is stored that refers to a file, a person or
    /// an account by what was read before; written to wait until none is
    /// being. Taken before `gate`, after `account_lock`.
    referring: Arc<RwLock<()>>,
    /// Read while a message's content is written; written while one
    /// stored before format 6 has its body kept once (bodies_once.rs).
    /// Taken after `referring`, before `thread_lock`.
    content_lock: Arc<RwLock<()>>,
    /// Held while a removed account's data is deleted (removal.rs).
    erase_lock: Arc<Mutex<()>>,
    /// Held while unused files are deleted (garbage.rs).
    collect_lock: Arc<Mutex<()>>,
    /// The files attached to mail or posts since the store opened (garbage.rs).
    held: garbage::Held,
    /// Write failures a test programmed (faults.rs).
    #[cfg(any(test, feature = "faults"))]
    faults: Arc<faults::Faults>,
    /// The writes staged so far, for a store that is a batch's
    /// ([`Store::in_one_write`]): it holds `referring`, `content_lock`,
    /// `thread_lock` and `people_lock` until it commits.
    batch: Option<Arc<Mutex<staging::Staging>>>,
}

impl Store {
    /// Where this person's store lives: `postrinch` in the local data
    /// folder, `~/.local/share/postrinch` on Linux and
    /// `%LOCALAPPDATA%\postrinch` on Windows. Local, never roaming: a
    /// Windows roaming profile would copy gigabytes of mail to every machine
    /// the person signs in to, while the keychain keeps its secrets on this
    /// one (`postrinch_sync_core::Keychain`). `None` on a system with no such
    /// folder.
    pub fn default_root() -> Option<PathBuf> {
        dirs::data_local_dir().map(|dir| dir.join("postrinch"))
    }

    /// Open the store under `root`, creating it if it does not exist. A
    /// store in another format is refused ([`StoreError::OldFormat`]).
    pub fn open(root: impl AsRef<Path>) -> StoreResult<Self> {
        let root = root.as_ref();
        std::fs::create_dir_all(root)?;
        format::open(root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Give memory back to the system: the heap freed since the last time
    /// (the allocator keeps what loading lists and threads let go of) and
    /// the database files' pages mapped in by reads, which come back from
    /// the page cache when next read. Until then the process looks that
    /// much bigger.
    pub fn release_memory(&self) {
        self.db.release_free_memory();
        self.db.release_file_pages();
    }

    /// How many writes have gone through since the store opened: what was
    /// read when it had one value is out of date once it has another.
    pub fn writes(&self) -> u64 {
        self.writes.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_parses() {
        rhypedb_schema::parser::parse_schema(SCHEMA).expect("schema.rhype parses");
    }

    #[test]
    fn opens_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        drop(Store::open(dir.path()).unwrap());
        Store::open(dir.path()).unwrap();
    }
}
