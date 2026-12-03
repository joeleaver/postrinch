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
    /// skeleton that stays needs.
    fn doomed(
        &self,
        keep: impl Fn(&str) -> bool,
        grace: Duration,
    ) -> io::Result<Vec<(String, PathBuf)>> {
        let now = SystemTime::now();
        // What stays of itself, then what those that stay need.
        let mut staying = Vec::new();
        let mut going = Vec::new();
        for (hash, path, skeleton) in self.files()? {
            let stays = keep(&hash)
                || match path.metadata().and_then(|m| m.modified()) {
                    Ok(modified) => now.duration_since(modified).unwrap_or_default() < grace,
                    // Gone since it was listed.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e),
                }
                || self.stored().as_ref().is_some_and(|s| s.contains(&hash));
            if stays {
                staying.push((hash, path, skeleton));
            } else {
                going.push((hash, path, skeleton));
            }
        }
        let needed = self.needed(&staying, &going)?;
        Ok(going
            .into_iter()
            .filter(|(hash, ..)| !needed.contains(hash))
            .map(|(hash, path, _)| (hash, path))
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

    /// The parts the staying skeletons need, and the parts those need in
    /// turn when they are skeletons too.
    fn needed(
        &self,
        staying: &[(String, PathBuf, bool)],
        going: &[(String, PathBuf, bool)],
    ) -> io::Result<HashSet<String>> {
        let going_skeletons: HashMap<&str, &PathBuf> = going
            .iter()
            .filter(|(.., skeleton)| *skeleton)
            .map(|(hash, path, _)| (hash.as_str(), path))
            .collect();
        let mut needed = HashSet::new();
        let mut to_read: Vec<PathBuf> = staying
            .iter()
            .filter(|(.., skeleton)| *skeleton)
            .map(|(_, path, _)| path.clone())
            .collect();
        while let Some(skeleton) = to_read.pop() {
            let parts = match skeletons::parts_of(&skeleton) {
                Ok(Some(parts)) => parts,
                Ok(None) => continue,
                // Its message reads as damaged whatever stays; the rest of
                // the collection goes on.
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    tracing::warn!("{e}");
                    continue;
                }
                Err(e) => return Err(e),
            };
            for part in parts {
                if !needed.insert(part.clone()) {
                    continue;
                }
                // A part that was going stays, and so do its own parts.
                if let Some(path) = going_skeletons.get(part.as_str()) {
                    to_read.push((*path).clone());
                }
            }
        }
        Ok(needed)
    }
}

#[cfg(test)]
#[path = "collect_tests.rs"]
mod tests;
