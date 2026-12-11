//! Deleting the files in the blob stores that nothing refers to any more.
//!
//! A file is stored before what refers to it, so a collection must not
//! take one in between. Three things keep it: a file stored while the
//! collection runs is left (blobs.rs); a message being stored is waited
//! for before it begins ([`Store::collect`]); and a file attached to mail
//! or a post is held, in memory, until Postrinch closes. A picture pasted
//! for a post is also held for as long as something open has it (a
//! composer's tray, an edit of a sent message among them): a [`KeptHold`].

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::blobs::hash_bytes;
use crate::{Store, StoreResult, messages};

/// Files something being written holds, which nothing stored refers to
/// yet. They are held until Postrinch closes: which of what is written with
/// the same file took it, and whether it is still open, is not known.
#[derive(Debug, Clone, Default)]
pub(crate) struct Held(Arc<Mutex<Holds>>);

#[derive(Debug, Default)]
struct Holds {
    /// Attached to mail.
    mail: HashSet<String>,
    /// Picked for a social post or profile.
    social: HashSet<String>,
    /// Kept for something open, with how many [`KeptHold`]s keep each.
    open: HashMap<String, usize>,
}

impl Held {
    fn holds(&self) -> MutexGuard<'_, Holds> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn hold_for_mail(&self, hash: String) {
        self.holds().mail.insert(hash);
    }

    pub(crate) fn hold_for_social(&self, hash: String) {
        self.holds().social.insert(hash);
    }

    /// Hold `hash` until the hold returned, and every clone of it, is
    /// dropped.
    pub(crate) fn hold_open(&self, hash: String) -> KeptHold {
        *self.holds().open.entry(hash.clone()).or_default() += 1;
        KeptHold {
            held: self.clone(),
            hash,
        }
    }
}

/// Bytes kept in the blob store (a pasted picture) that no collection
/// takes while this, or a clone of it, is alive, whether or not a draft
/// or a queued change refers to them yet. Whatever shows the bytes as
/// still to be sent keeps one: an edit of a sent message has no draft to
/// refer to them.
pub struct KeptHold {
    held: Held,
    hash: String,
}

impl KeptHold {
    /// The SHA-256 the bytes are kept under.
    pub fn blob(&self) -> &str {
        &self.hash
    }
}

/// A clone is a hold of its own, counted under the store's lock of holds.
impl Clone for KeptHold {
    fn clone(&self) -> Self {
        self.held.hold_open(self.hash.clone())
    }
}

impl Drop for KeptHold {
    fn drop(&mut self) {
        let mut holds = self.held.holds();
        if let Some(count) = holds.open.get_mut(&self.hash) {
            *count -= 1;
            if *count == 0 {
                holds.open.remove(&self.hash);
            }
        }
    }
}

impl fmt::Debug for KeptHold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("KeptHold").field(&self.hash).finish()
    }
}

/// Two holds are alike when they keep the same bytes.
impl PartialEq for KeptHold {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash
    }
}

impl Store {
    /// The files held now: mail's, what is open's, and with `social`,
    /// what social posts being written have picked.
    fn held_now(&self, social: bool) -> HashSet<String> {
        let holds = self.held.holds();
        let social = social.then_some(&holds.social);
        holds
            .mail
            .iter()
            .chain(social.into_iter().flatten())
            .chain(holds.open.keys())
            .cloned()
            .collect()
    }

    /// Delete raw messages no stored message refers to any more (after a
    /// message is removed), attachments no queued mail refers to, pictures
    /// no social draft or queued social change refers to and nothing open
    /// holds ([`KeptHold`]), and cached social media no attachment refers
    /// to.
    /// Blobs written in the last `grace` are kept, for writers still
    /// between storing a blob and what refers to it, and so is what mail
    /// being written attaches. Returns how many were deleted.
    pub fn collect_garbage(&self, grace: Duration) -> StoreResult<usize> {
        Ok(self.collect(Some(grace))?.0)
    }

    /// [`Store::collect_garbage`] after a removal: of mail's files alone,
    /// however new, but none something social being written may hold.
    /// Also returns whether a file nothing refers to was kept for something
    /// being written.
    pub(crate) fn collect_unused(&self) -> StoreResult<(usize, bool)> {
        self.collect(None)
    }

    /// After a removal, if there is no `grace`.
    fn collect(&self, grace: Option<Duration>) -> StoreResult<(usize, bool)> {
        let _one = self.collect_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (blobs, cache) = {
            // Nothing is between its file and what refers to it, or its hold.
            let _held = self.referring.write().unwrap_or_else(|e| e.into_inner());
            (self.blobs.collecting(), self.media_cache.collecting())
        };
        // Held before what refers to them is read, for a hold let go once
        // something refers to it (a post sent from a tray)...
        let mut held = self.held_now(grace.is_none());
        #[cfg(test)]
        self.faults.collecting();
        // Every message's raw blob is referenced: held as 32 bytes each, not
        // as hex, for a store's tens of thousands.
        let mut referenced: HashSet<[u8; 32]> = HashSet::new();
        self.each_projected(messages::TYPE, &["raw_sha256"], |message| {
            referenced.extend(
                message
                    .opt_str("raw_sha256")?
                    .as_deref()
                    .and_then(hash_bytes),
            );
            Ok(true)
        })?;
        let others = self
            .outgoing()?
            .into_iter()
            .flat_map(|outgoing| outgoing.draft.attachments.into_iter().map(|a| a.blob))
            .chain(self.social_draft_blobs()?)
            .chain(self.social_outbox_blobs()?);
        referenced.extend(others.filter_map(|blob| hash_bytes(&blob)));
        let referenced = |h: &str| hash_bytes(h).is_some_and(|h| referenced.contains(&h));
        // ...and after, for a hold taken while something referred to it,
        // that has stopped since (a picture taken out of a draft opened).
        held.extend(self.held_now(grace.is_none()));
        let kept = blobs.retain(
            |h| referenced(h) || held.contains(h),
            grace.unwrap_or_default(),
        )?;
        let spared = held.iter().any(|h| !referenced(h));
        let Some(grace) = grace else {
            return Ok((kept, spared));
        };
        let cached: HashSet<String> = self.social_media_blobs()?.into_iter().collect();
        let uncached = cache.retain(|hash| cached.contains(hash), grace)?;
        Ok((kept + uncached, spared))
    }
}

#[cfg(test)]
mod tests {
    use postrinch_model::{
        Account, AttachmentOrigin, Draft, DraftAttachment, EmailAddress, Provider,
    };

    use super::*;
    use crate::OutgoingKind;

    #[test]
    fn a_file_attached_to_mail_being_written_is_not_collected() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let me = EmailAddress::parse("me@example.org").unwrap();
        store
            .put_account(&Account::new(me.clone(), Provider::Google))
            .unwrap();
        let blob = store.put_attachment(b"the rota").unwrap();
        assert_eq!(store.collect_unused().unwrap(), (0, true));

        let mut draft = Draft::new(me);
        draft.attachments = vec![DraftAttachment {
            name: "rota.txt".into(),
            mime_type: "text/plain".into(),
            size: 8,
            blob: blob.clone(),
            origin: AttachmentOrigin::Person,
        }];
        let queued = store.queue_outgoing(&draft, OutgoingKind::Send).unwrap();
        assert_eq!(store.collect_unused().unwrap(), (0, false));
        assert!(store.attachment_bytes(&blob).unwrap().is_some());

        // Another message may hold the same file.
        store.outgoing_done(queued).unwrap();
        assert_eq!(store.collect_unused().unwrap(), (0, true));
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.collect_unused().unwrap(), (1, false));
    }

    /// Make the blob `hash` look written `ago`.
    fn age(store: &Store, hash: &str, ago: Duration) {
        let file = std::fs::File::options()
            .write(true)
            .open(store.blobs.path_of(hash))
            .unwrap();
        file.set_modified(std::time::SystemTime::now() - ago)
            .unwrap();
    }

    #[test]
    fn a_grace_spares_new_files_and_not_old_ones() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let old = store.blobs.put(b"a raw message, deleted since").unwrap();
        let new = store.blobs.put(b"a raw message, being stored").unwrap();
        age(&store, &old, Duration::from_secs(2 * 60 * 60));

        assert_eq!(
            store.collect_garbage(Duration::from_secs(60 * 60)).unwrap(),
            1
        );
        assert!(!store.blobs.contains(&old));
        assert!(store.blobs.contains(&new));
    }

    #[test]
    fn a_grace_leaves_an_old_file_picked_again_for_a_post() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let first = store.blobs.put(b"a picture").unwrap();
        age(&store, &first, Duration::from_secs(2 * 60 * 60));
        // The same bytes picked now: the file is not written again, but it
        // is as new as if it were.
        let picked = store.put_social_kept_bytes(b"a picture").unwrap();
        assert_eq!(picked, first);

        assert_eq!(
            store.collect_garbage(Duration::from_secs(60 * 60)).unwrap(),
            0
        );
        assert!(store.social_kept_bytes(&picked).unwrap().is_some());
    }

    #[test]
    fn a_removal_leaves_what_is_picked_for_a_social_post() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let blob = store.put_social_kept_bytes(b"a picture").unwrap();
        store.collect_unused().unwrap();
        assert!(store.social_kept_bytes(&blob).unwrap().is_some());
    }

    #[test]
    fn bytes_held_open_outlive_every_collection_until_the_last_hold_goes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        // No draft refers to it: the picture of an edit of a sent message.
        let hold = store.put_held_social_bytes(b"pasted into an edit").unwrap();
        let blob = hold.blob().to_owned();
        let shown_elsewhere = hold.clone();
        // As removing another account collects, with no grace.
        store.collect_garbage(Duration::ZERO).unwrap();
        assert!(store.social_kept_bytes(&blob).unwrap().is_some());

        drop(hold);
        store.collect_garbage(Duration::ZERO).unwrap();
        assert!(store.social_kept_bytes(&blob).unwrap().is_some());

        drop(shown_elsewhere);
        assert_eq!(store.collect_garbage(Duration::ZERO).unwrap(), 1);
        assert!(store.social_kept_bytes(&blob).unwrap().is_none());
    }

    #[test]
    fn kept_bytes_held_again_stay_once_nothing_refers_to_them() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        // Kept for a draft that has since been opened again, and held there.
        let blob = store
            .put_social_kept_bytes(b"a picture in an article")
            .unwrap();
        let hold = store.hold_social_kept(&blob);
        // Taken out of the article: no draft refers to it.
        store.collect_garbage(Duration::ZERO).unwrap();
        assert!(store.social_kept_bytes(&blob).unwrap().is_some());

        drop(hold);
        assert_eq!(store.collect_garbage(Duration::ZERO).unwrap(), 1);
        assert!(store.social_kept_bytes(&blob).unwrap().is_none());
    }
}
