//! Deleting the blobs nothing refers to.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::{Blobs, remove_if_there, skeletons};

/// A collection under way: what is stored after it began, even a blob that
/// was already there, is not deleted by it.
pub(crate) struct Collecting<'a>(&'a Blobs);

impl Collecting<'_> {
    /// Delete every blob whose hash `keep` rejects, except blobs modified
    /// within `grace` (a writer stores the blob before the message that
    /// refers to it, and must not lose it in between) and the parts of the
    /// skeletons that stay. Returns how many were deleted.
    pub(crate) fn retain(&self, keep: impl Fn(&str) -> bool, grace: Duration) -> io::Result<usize> {
        self.0.retain(keep, grace)
    }
}

impl Drop for Collecting<'_> {
    fn drop(&mut self) {
        *self.0.stored() = None;
    }
}

impl Blobs {
    /// Begin a collection, before reading what refers to the blobs. One at
    /// a time.
    pub(crate) fn collecting(&self) -> Collecting<'_> {
        *self.stored() = Some(HashSet::new());
        Collecting(self)
    }

    fn retain(&self, keep: impl Fn(&str) -> bool, grace: Duration) -> io::Result<usize> {
        let doomed = self.doomed(keep, grace)?;
        self.delete(doomed)
    }

    /// The files that go: those `keep` rejects, not modified within
    /// `grace`, not stored since the collection began, and not a part a
    /// skeleton that stays needs. Only those are held: the files that stay
    /// are looked at one at a time as the directory is read, twice when
    /// some go (once to choose, once for the parts the staying skeletons
    /// need).
    fn doomed(
        &self,
        keep: impl Fn(&str) -> bool,
        grace: Duration,
    ) -> io::Result<Vec<(String, PathBuf)>> {
        let now = SystemTime::now();
        let mut going: Going = HashMap::new();
        self.each_file(|hash, path, skeleton| {
            let stays = keep(&hash)
                || match path.metadata().and_then(|m| m.modified()) {
                    Ok(modified) => now.duration_since(modified).unwrap_or_default() < grace,
                    // Gone since it was listed.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                    Err(e) => return Err(e),
                }
                || self.stored().as_ref().is_some_and(|s| s.contains(&hash));
            if !stays {
                going.insert((hash, skeleton), path);
            }
            Ok(())
        })?;
        if going.is_empty() {
            return Ok(Vec::new());
        }
        let needed = self.needed(&going)?;
        Ok(going
            .into_iter()
            .filter(|((hash, _), _)| !needed.contains(hash))
            .map(|((hash, _), path)| (hash, path))
            .collect())
    }

    /// Delete the `doomed` files but those stored since they were chosen
    /// (a skeleton stored again marks its parts stored too), returning how
    /// many were deleted.
    fn delete(&self, doomed: Vec<(String, PathBuf)>) -> io::Result<usize> {
        let mut deleted = 0;
        for (hash, path) in doomed {
            // Held while it is deleted: one stored from now on stays, and
            // one stored before is written again by whoever stores it.
            let stored = self.stored();
            if stored.as_ref().is_some_and(|s| s.contains(&hash)) {
                continue;
            }
            if remove_if_there(&path)? {
                deleted += 1;
            }
        }
        Ok(deleted)
    }

    /// Of the `going` files' hashes, those a staying skeleton needs as a
    /// part, and the parts those need in turn when they are skeletons too.
    /// A skeleton stays when it is not going; its message's whole file may
    /// be going all the same (a split interrupted leaves both).
    fn needed(&self, going: &Going) -> io::Result<HashSet<String>> {
        let mut needed = HashSet::new();
        let mut to_read: Vec<PathBuf> = Vec::new();
        let mut read = |skeleton: &PathBuf, to_read: &mut Vec<PathBuf>| -> io::Result<()> {
            let parts = match skeletons::parts_of(skeleton) {
                Ok(Some(parts)) => parts,
                Ok(None) => return Ok(()),
                // Its message reads as damaged whatever stays; the rest of
                // the collection goes on.
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    tracing::warn!("{e}");
                    return Ok(());
                }
                Err(e) => return Err(e),
            };
            for part in parts {
                // Only a part that was going matters, and stays (its whole
                // file and its skeleton both), with its skeleton's own parts.
                let key = (part, true);
                let whole = going.contains_key(&(key.0.clone(), false));
                let skeleton = going.get(&key);
                if !whole && skeleton.is_none() {
                    continue;
                }
                if needed.insert(key.0)
                    && let Some(path) = skeleton
                {
                    to_read.push(path.clone());
                }
            }
            Ok(())
        };
        self.each_file(|hash, path, skeleton| {
            if skeleton && !going.contains_key(&(hash, true)) {
                read(&path, &mut to_read)?;
            }
            Ok(())
        })?;
        while let Some(skeleton) = to_read.pop() {
            read(&skeleton, &mut to_read)?;
        }
        Ok(needed)
    }
}

/// The files that would go, by hash and whether each is a skeleton: a
/// message can have both its whole file and its skeleton at once.
type Going = HashMap<(String, bool), PathBuf>;

#[cfg(test)]
#[path = "collect_tests.rs"]
mod tests;
