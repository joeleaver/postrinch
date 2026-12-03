//! Raw messages kept as a skeleton and their big attachments (split.rs), so
//! an attachment many messages carry is kept once.
//!
//! A skeleton is written after its parts and read back before the whole
//! message it replaces is deleted, so a crash at any point leaves a message
//! that reads: whole, or as a skeleton whose parts are all there.

use std::fs;
use std::io;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::split::{self, Split};
use super::{Blobs, MAX_DEPTH, SKELETON, WHOLE, damaged, hex, remove_if_there};

/// Written once every message here that was kept whole has been looked at,
/// and split if it has big attachments.
const SPLIT_DONE: &str = "split-1";

/// What splitting the messages kept whole did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SplitReport {
    /// Messages now kept as skeletons.
    pub split: usize,
    /// Messages whose file could not be read, left as they are.
    pub unreadable: usize,
}

impl Blobs {
    /// Store the raw message `raw`, returning its SHA-256 in hex: as a
    /// skeleton and its attachments if it has big ones that come back
    /// exactly, otherwise whole. Storing the same message twice writes it
    /// once, and an attachment it shares with another is kept once.
    pub(crate) fn put_message(&self, raw: &[u8]) -> io::Result<String> {
        let hash = hex(&Sha256::digest(raw));
        self.mark_stored(&hash);
        if self.refresh(&hash, 0)? {
            return Ok(hash);
        }
        match split::split(raw, sha256) {
            Some(split) => self.write_split(&hash, &split)?,
            None => self.write(&hash, WHOLE, raw)?,
        }
        Ok(hash)
    }

    /// Write `split`'s parts, then its skeleton as the file of `hash`.
    fn write_split(&self, hash: &str, split: &Split) -> io::Result<()> {
        for part in &split.parts {
            self.put(part)?;
        }
        let file = split::encode_file(&split.cuts, &split.skeleton);
        self.write(hash, SKELETON, &file)
    }

    /// The message whose skeleton is `hash`'s, put back together, or `None`
    /// if there is no skeleton. Its hash is checked by the caller.
    pub(super) fn read_skeleton(&self, hash: &str, depth: usize) -> io::Result<Option<Vec<u8>>> {
        let compressed = match fs::read(self.file(hash, SKELETON)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if depth >= MAX_DEPTH {
            return Err(damaged(hash, "its parts nest too deep"));
        }
        let file =
            zstd::decode_all(compressed.as_slice()).map_err(|e| damaged(hash, &e.to_string()))?;
        let mut rest = file.as_slice();
        let cuts = split::read_cuts(&mut rest).map_err(|e| damaged(hash, &e.to_string()))?;
        let message = split::rebuild(&cuts, rest, |i| {
            let part = hex(&cuts[i].sha256);
            self.read(&part, depth + 1)?
                .ok_or_else(|| damaged(hash, &format!("its part {part} is not here")))
        })?;
        Ok(Some(message))
    }

    /// Split every message here that is kept whole and has big
    /// attachments, once: they were all kept whole before skeletons.
    ///
    /// `hold()` is held while each message is split, and must keep a
    /// collection from beginning meanwhile, as storing a message does: one
    /// that began in between would list neither its skeleton nor what its
    /// parts are needed for, and delete them.
    pub(crate) fn split_whole_messages<G>(&self, hold: impl Fn() -> G) -> io::Result<SplitReport> {
        let done = self.dir.join(SPLIT_DONE);
        let mut report = SplitReport::default();
        if done.exists() {
            return Ok(report);
        }
        for (hash, path, skeleton) in self.files()? {
            if skeleton {
                continue;
            }
            let held = hold();
            let split = self.split_whole(&hash, &path);
            drop(held);
            match split {
                Ok(true) => report.split += 1,
                Ok(false) => {}
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    tracing::warn!("leaving a message as it is: {e}");
                    report.unreadable += 1;
                }
                Err(e) => return Err(e),
            }
        }
        fs::write(&done, b"")?;
        super::sync_dir(&self.dir)?;
        Ok(report)
    }

    /// Keep the whole message `hash` (at `path`) as a skeleton instead, if
    /// it has big attachments; returns whether it now is one.
    fn split_whole(&self, hash: &str, path: &Path) -> io::Result<bool> {
        let compressed = match fs::read(path) {
            Ok(bytes) => bytes,
            // Collected since it was listed.
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let raw =
            zstd::decode_all(compressed.as_slice()).map_err(|e| damaged(hash, &e.to_string()))?;
        if hex(&Sha256::digest(&raw)) != hash {
            return Err(damaged(hash, "its hash differs"));
        }
        // A collection running meanwhile leaves both, and what they need.
        self.mark_stored(hash);
        let skeleton = self.file(hash, SKELETON);
        // Left by a run that stopped before deleting the whole message, or
        // a skeleton that lost a part: written again.
        if self.read_skeleton(hash, 0).ok().flatten().as_deref() != Some(&raw[..]) {
            remove_if_there(&skeleton)?;
            let Some(split) = split::split(&raw, sha256) else {
                return Ok(false);
            };
            self.write_split(hash, &split)?;
            // Read back from the disk before the whole message goes.
            if self.read_skeleton(hash, 0)?.as_deref() != Some(&raw[..]) {
                remove_if_there(&skeleton)?;
                return Err(damaged(hash, "its skeleton did not read back"));
            }
        }
        remove_if_there(path)?;
        Ok(true)
    }
}

/// The parts the skeleton at `path` needs, by hash, or `None` if it is not
/// there. Reads only the head of the file.
pub(super) fn parts_of(path: &Path) -> io::Result<Option<Vec<String>>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut decoder = zstd::Decoder::new(file)?;
    let cuts = split::read_cuts(&mut decoder).map_err(|e| {
        // Cut short, not zstd (the zstd crate reports that as `Other`), or
        // not a skeleton: damaged. Errors from the system have kinds of
        // their own.
        let kind = match e.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::Other => io::ErrorKind::InvalidData,
            kind => kind,
        };
        io::Error::new(kind, format!("skeleton {} is damaged: {e}", path.display()))
    })?;
    Ok(Some(cuts.iter().map(|c| hex(&c.sha256)).collect()))
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[cfg(test)]
#[path = "skeletons_tests.rs"]
mod tests;
