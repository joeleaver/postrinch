//! Deleting the files in the blob stores that nothing refers to any more.
//!
//! A file is stored before what refers to it, so a collection must not
//! take one in between. Three things keep it: a file stored while the
//! collection runs is left (blobs.rs); a message being stored is waited
//! for before it begins ([`Store::collect`]); and a file attached to mail
//! still being written is held, in memory, until the mail is queued.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::{Store, StoreResult, codec, messages};

/// Files attached to mail being written, and by how many attachings.
#[derive(Debug, Clone, Default)]
pub(crate) struct Held(Arc<Mutex<HashMap<String, usize>>>);

impl Held {
    fn files(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn hold(&self, hash: String) {
        *self.files().entry(hash).or_default() += 1;
    }

    /// Mail that attaches it is queued, and refers to it from now.
    pub(crate) fn release(&self, hash: &str) {
        let mut files = self.files();
        if let Some(times) = files.get_mut(hash) {
            *times -= 1;
            if *times == 0 {
                files.remove(hash);
            }
        }
    }
}

impl Store {
    /// Delete raw messages no stored message refers to any more (after a
    /// message is removed), attachments no queued mail refers to, pictures
    /// no social draft or queued social change refers to, and cached
    /// social media no attachment refers to.
    /// Blobs written in the last `grace` are kept, for writers still
    /// between storing a blob and what refers to it, and so is what mail
    /// being written attaches. Returns how many were deleted.
    pub fn collect_garbage(&self, grace: Duration) -> StoreResult<usize> {
        Ok(self.collect(grace)?.0)
    }

    /// [`Store::collect_garbage`], also returning whether a file nothing
    /// refers to was kept for mail being written.
    pub(crate) fn collect(&self, grace: Duration) -> StoreResult<(usize, bool)> {
        let _one = self.collect_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (blobs, cache) = {
            // No message is between its file and what refers to it.
            let _held = self.referring.write().unwrap_or_else(|e| e.into_inner());
            (self.blobs.collecting(), self.media_cache.collecting())
        };
        // Before what is queued is read: what is released after this is
        // still in here, and what was released before it is queued.
        let held: HashSet<String> = self.held.files().keys().cloned().collect();
        let mut referenced: HashSet<String> = self
            .db
            .scan_type_projected(messages::TYPE, &["raw_sha256"])?
            .into_iter()
            .map(|o| codec::Fields::new(messages::TYPE, o))
            .map(|f| f.opt_str("raw_sha256"))
            .filter_map(|r| r.transpose())
            .collect::<StoreResult<_>>()?;
        for outgoing in self.outgoing()? {
            referenced.extend(outgoing.draft.attachments.into_iter().map(|a| a.blob));
        }
        referenced.extend(self.social_draft_blobs()?);
        referenced.extend(self.social_outbox_blobs()?);
        let kept = blobs.retain(|h| referenced.contains(h) || held.contains(h), grace)?;
        let cached: HashSet<String> = self.social_media_blobs()?.into_iter().collect();
        let uncached = cache.retain(|hash| cached.contains(hash), grace)?;
        let spared = held.iter().any(|h| !referenced.contains(h));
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
        assert_eq!(store.collect(Duration::ZERO).unwrap(), (0, true));

        let mut draft = Draft::new(me);
        draft.attachments = vec![DraftAttachment {
            name: "rota.txt".into(),
            mime_type: "text/plain".into(),
            size: 8,
            blob: blob.clone(),
            origin: AttachmentOrigin::Person,
        }];
        let queued = store.queue_outgoing(&draft, OutgoingKind::Send).unwrap();
        assert_eq!(store.collect(Duration::ZERO).unwrap(), (0, false));
        assert!(store.attachment_bytes(&blob).unwrap().is_some());

        store.outgoing_done(queued).unwrap();
        assert_eq!(store.collect(Duration::ZERO).unwrap(), (1, false));
    }
}
