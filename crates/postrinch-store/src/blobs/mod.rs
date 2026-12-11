//! A content-addressed directory of blobs: raw messages, kept attachments
//! and pictures, and (in a directory of its own) the social media cache.
//!
//! A blob is named by the SHA-256 of its bytes and kept compressed with zstd
//! (`ab/cdef….zst`): raw mail is text, and attachments in it are base64, so
//! it shrinks by about 40%. Reading a blob checks its hash, so a damaged
//! file is an error rather than a wrong message.
//!
//! A raw message with big attachments is kept instead as a skeleton
//! (`ab/cdef….zsk`) and the attachments' decoded bytes, each a blob of its
//! own, so that a picture quoted down a thread is kept once (skeletons.rs).
//! Reading it puts it back together, and checks the whole against its hash.
//!
//! A file is written to a temporary file, synced, then renamed into place,
//! so a reader never sees a partial file and a crash leaves at most a stray
//! temporary file, which the next open removes.

mod collect;
mod lines;
mod mime;
mod skeletons;
mod split;
#[cfg(test)]
pub(crate) mod test_mail;

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

pub use skeletons::SplitReport;

const TMP_SUFFIX: &str = ".tmp";
/// A blob's bytes.
const WHOLE: &str = ".zst";
/// A raw message's skeleton, whose attachments are blobs of their own.
const SKELETON: &str = ".zsk";
/// zstd's default. Higher levels save under 2% more on real mail, at
/// several times the cost.
const LEVEL: i32 = 3;
/// How deep a skeleton's parts may themselves be skeletons (a message
/// attached to another, which is also kept on its own).
const MAX_DEPTH: usize = 8;
static NEXT_TMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
pub(crate) struct Blobs {
    dir: PathBuf,
    /// While a collection runs: the blobs stored since it began.
    stored: Arc<Mutex<Option<HashSet<String>>>>,
}

impl Blobs {
    pub(crate) fn open(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let blobs = Self {
            dir,
            stored: Arc::default(),
        };
        blobs.remove_stray_temporaries()?;
        Ok(blobs)
    }

    /// Store `bytes`, returning their SHA-256 in hex. Storing the same bytes
    /// twice writes them once.
    pub(crate) fn put(&self, bytes: &[u8]) -> io::Result<String> {
        let hash = hex(&Sha256::digest(bytes));
        // Before looking whether it is there: a collection that has not
        // deleted it yet now leaves it.
        self.mark_stored(&hash);
        if !self.refresh(&hash, 0)? {
            self.write(&hash, WHOLE, bytes)?;
        }
        Ok(hash)
    }

    pub(crate) fn get(&self, hash: &str) -> io::Result<Option<Vec<u8>>> {
        self.read(hash, 0)
    }

    fn read(&self, hash: &str, depth: usize) -> io::Result<Option<Vec<u8>>> {
        check_hash(hash)?;
        let bytes = match fs::read(self.file(hash, WHOLE)) {
            Ok(compressed) => zstd::decode_all(compressed.as_slice())
                .map_err(|e| damaged(hash, &e.to_string()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                match self.read_skeleton(hash, depth)? {
                    Some(bytes) => bytes,
                    None => return Ok(None),
                }
            }
            Err(e) => return Err(e),
        };
        if hex(&Sha256::digest(&bytes)) != hash {
            return Err(damaged(hash, "its hash differs"));
        }
        Ok(Some(bytes))
    }

    /// Whether the blob `hash` is here (its bytes are not read).
    pub(crate) fn contains(&self, hash: &str) -> bool {
        is_hash(hash)
            && [WHOLE, SKELETON]
                .iter()
                .any(|s| self.file(hash, s).is_file())
    }

    /// Delete the blob `hash`, returning whether it was there. For a
    /// directory whose blobs only one kind of record refers to (the social
    /// media cache), once none does. A skeleton's parts stay until a
    /// collection finds nothing else needs them.
    pub(crate) fn remove(&self, hash: &str) -> io::Result<bool> {
        check_hash(hash)?;
        let mut removed = false;
        for suffix in [WHOLE, SKELETON] {
            removed |= remove_if_there(&self.file(hash, suffix))?;
        }
        Ok(removed)
    }

    /// Mark the blob `hash`, if it is here, as stored now, returning
    /// whether it is here: whole, or a skeleton with all its parts.
    fn refresh(&self, hash: &str, depth: usize) -> io::Result<bool> {
        // As new as if it were written now: a collection's grace spares it
        // from whoever stored it until they refer to it, however long ago
        // the bytes first came. Not there (or deleted in between by a
        // collection that began before): written again by the caller.
        if touch_if_there(&self.file(hash, WHOLE))? {
            return Ok(true);
        }
        let skeleton = self.file(hash, SKELETON);
        if !touch_if_there(&skeleton)? {
            return Ok(false);
        }
        if depth >= MAX_DEPTH {
            return Err(damaged(hash, "its parts nest too deep"));
        }
        let parts = match skeletons::parts_of(&skeleton) {
            Ok(Some(parts)) => parts,
            Ok(None) => return Ok(false),
            // Written again by the caller, from the bytes it has.
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                remove_if_there(&skeleton)?;
                return Ok(false);
            }
            Err(e) => return Err(e),
        };
        for part in parts {
            self.mark_stored(&part);
            if !self.refresh(&part, depth + 1)? {
                // A collection deleted it when nothing needed it, before
                // this marked it. The skeleton cannot be read without it.
                remove_if_there(&skeleton)?;
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// While a collection runs, keep `hash` from it.
    fn mark_stored(&self, hash: &str) {
        if let Some(stored) = self.stored().as_mut() {
            stored.insert(hash.to_owned());
        }
    }

    fn stored(&self) -> MutexGuard<'_, Option<HashSet<String>>> {
        self.stored.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Write `contents`, compressed, as the file of `hash` with `suffix`.
    fn write(&self, hash: &str, suffix: &str, contents: &[u8]) -> io::Result<()> {
        let path = self.file(hash, suffix);
        let parent = path.parent().expect("blob paths have a parent");
        fs::create_dir_all(parent)?;
        // Unique per process and per call, so two writers of the same bytes
        // never share a temporary file.
        let n = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!("{hash}.{}-{n}{TMP_SUFFIX}", std::process::id()));
        {
            // Compressed straight into the file, never whole in memory.
            let mut encoder = zstd::Encoder::new(fs::File::create(&tmp)?, LEVEL)?;
            encoder.write_all(contents)?;
            encoder.finish()?.sync_all()?;
        }
        match fs::rename(&tmp, &path) {
            Ok(()) => {}
            // On Windows, renaming onto a file another writer has open
            // fails. If they stored the same bytes first, theirs is as good
            // as ours.
            Err(_) if path.exists() => {
                fs::remove_file(&tmp)?;
                return Ok(());
            }
            Err(e) => return Err(e),
        }
        sync_dir(parent)
    }

    /// The file of a blob kept whole.
    #[cfg(test)]
    pub(crate) fn path_of(&self, hash: &str) -> PathBuf {
        self.file(hash, WHOLE)
    }

    /// `ab/cdef….zst`: two levels keep any one directory small.
    fn file(&self, hash: &str, suffix: &str) -> PathBuf {
        self.dir
            .join(&hash[..2])
            .join(format!("{}{suffix}", &hash[2..]))
    }

    /// Every file of a blob here: its hash, path and whether it is a
    /// skeleton.
    fn files(&self) -> io::Result<Vec<(String, PathBuf, bool)>> {
        let mut out = Vec::new();
        self.each_file(|hash, path, skeleton| {
            out.push((hash, path, skeleton));
            Ok(())
        })?;
        Ok(out)
    }

    /// Each file of a blob here, as [`Blobs::files`] lists them, handed to
    /// `f` one at a time: a store has hundreds of thousands.
    fn each_file(
        &self,
        mut f: impl FnMut(String, PathBuf, bool) -> io::Result<()>,
    ) -> io::Result<()> {
        for shard in fs::read_dir(&self.dir)? {
            let shard = shard?.path();
            let Some(prefix) = shard.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !shard.is_dir() {
                continue;
            }
            let prefix = prefix.to_owned();
            for entry in fs::read_dir(&shard)? {
                let path = entry?.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let (rest, skeleton) = match name.strip_suffix(WHOLE) {
                    Some(rest) => (rest, false),
                    None => match name.strip_suffix(SKELETON) {
                        Some(rest) => (rest, true),
                        None => continue,
                    },
                };
                let hash = format!("{prefix}{rest}");
                if is_hash(&hash) {
                    f(hash, path, skeleton)?;
                }
            }
        }
        Ok(())
    }

    fn remove_stray_temporaries(&self) -> io::Result<()> {
        for shard in fs::read_dir(&self.dir)? {
            let shard = shard?.path();
            if !shard.is_dir() {
                continue;
            }
            for entry in fs::read_dir(&shard)? {
                let path = entry?.path();
                if is_temporary(&path) {
                    fs::remove_file(&path)?;
                }
            }
        }
        Ok(())
    }
}

/// Mark the file at `path` modified now, without writing it, returning
/// whether it is there.
fn touch_if_there(path: &Path) -> io::Result<bool> {
    let opened = fs::File::options().write(true).open(path);
    match opened.and_then(|f| f.set_modified(SystemTime::now())) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Delete the file at `path`, returning whether it was there.
fn remove_if_there(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Make a rename in `dir` durable. On Unix that takes an fsync of the
/// directory. Windows has no directory fsync, and std's rename there is not
/// write-through, so a power loss just after it can lose the rename: the
/// message then refers to a blob that is not there, which reads as a raw
/// message not yet fetched.
#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

fn is_temporary(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(TMP_SUFFIX))
}

fn check_hash(hash: &str) -> io::Result<()> {
    if is_hash(hash) {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("not a blob hash: {hash:?}"),
    ))
}

/// A blob's hash as its 32 bytes, for holding many of them: a third of the
/// memory of the hex. `None` for anything that is not a blob's hash, which
/// no file here has.
pub(crate) fn hash_bytes(hash: &str) -> Option<[u8; 32]> {
    if !is_hash(hash) {
        return None;
    }
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(hash.as_bytes().chunks(2)) {
        let pair = std::str::from_utf8(pair).ok()?;
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(out)
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn damaged(hash: &str, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("blob {hash} is damaged: {why}"),
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests;
