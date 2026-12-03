//! Each message's body kept once, at the end of its search text, where
//! format 5 kept it there and again in `body_text` (see schema.rhype).
//!
//! Messages are stored so from format 6 on. Those stored before are kept
//! once in the background, after the store opens ([`Store::keep_bodies_once`]):
//! it is one write per message, and on a big store that takes minutes.
//! Until then a message reads its body from `body_text` (messages.rs).

use postrinch_model::MessageHeaders;
use rhypedb_engine::EngineError;
use rhypedb_engine::object::FieldMap;

use crate::codec::{Fields, FieldsBuilder};
use crate::messages::{CONTENT, search_text};
use crate::{Store, StoreError, StoreResult};

const INFO: &str = "StoreInfo";
/// Recorded once every message's body is kept once.
const DONE_KEY: &str = "bodies kept once";
/// How many contents are looked at a time.
const CHUNK: usize = 1024;

impl Store {
    /// Keep the body of each message stored before format 6 once, if that
    /// is not done yet, and have the next [`Store::compact_once`] give the
    /// space its old copies take back. Returns how many it kept once.
    ///
    /// Each message stays readable throughout, and what search finds stays
    /// the same: the search text is left as it is. A run stopped part way
    /// is finished by the next. Takes a while on a big store: run it off
    /// the window's thread.
    pub fn keep_bodies_once(&self) -> StoreResult<usize> {
        if self.find(INFO, "key", DONE_KEY)?.is_some() {
            return Ok(0);
        }
        let mut cursor = 0;
        let mut kept = 0;
        let mut compacting = false;
        loop {
            // Each chunk as the store is now: rhypedb does not hold a
            // snapshot taken earlier against its compaction. Each content is
            // read again before it is written, and every content written
            // meanwhile is kept once already.
            let snapshot = self.db.storage().read_snapshot();
            let chunk =
                self.db
                    .scan_chunk_projected(CONTENT, snapshot, cursor, CHUNK, &["body_start"])?;
            for object in chunk.objects {
                let content = Fields::new(CONTENT, object);
                // A body_start of another type is read again, and passed
                // over, by keep_body_once.
                if matches!(content.opt_u64("body_start"), Ok(Some(_))) {
                    continue;
                }
                // Before the first is kept once, so that a run stopped
                // after the last still has its old copies compacted away.
                if !compacting {
                    self.compact_again()?;
                    compacting = true;
                }
                if self.keep_body_once(content.id())? {
                    kept += 1;
                }
            }
            match chunk.next_cursor {
                Some(next) if chunk.more => cursor = next,
                _ => break,
            }
        }
        let done = || FieldsBuilder::new().str("key", DONE_KEY).u32("version", 1);
        self.upsert(INFO, "key", DONE_KEY, done().build(), done().build())?;
        Ok(kept)
    }

    /// Keep one content's body once, as it is now: a message stored again
    /// since it was looked at is stored so already. Whether it was kept
    /// once here; not when it is gone.
    pub(crate) fn keep_body_once(&self, id: u64) -> StoreResult<bool> {
        // No message's content is written meanwhile (see put_message).
        let _content = self.content_lock.write().unwrap_or_else(|e| e.into_inner());
        let content = match self.db.get(CONTENT, id) {
            Ok(object) => Fields::new(CONTENT, object),
            Err(EngineError::ObjectNotFound { .. }) => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let fields = match kept_once(&content) {
            Ok(Some(fields)) => fields,
            Ok(None) => return Ok(false),
            // A content whose fields do not read is left as it is: its
            // message did not read before either, and the rest are kept once.
            Err(error) => {
                tracing::warn!(content = id, %error, "a message's content does not read; it is left as it is");
                return Ok(false);
            }
        };
        match self.db_update(CONTENT, id, fields) {
            Ok(()) => Ok(true),
            // Its message was removed meanwhile.
            Err(StoreError::Engine(EngineError::ObjectNotFound { .. })) => Ok(false),
            Err(e) => Err(e),
        }
    }
}

/// The update that keeps a content's body once; `None` when it is kept so
/// already.
fn kept_once(content: &Fields) -> StoreResult<Option<FieldMap>> {
    if content.opt_u64("body_start")?.is_some() {
        return Ok(None);
    }
    let body = content.opt_str("body_text")?.unwrap_or_default();
    let text = content.opt_str("search_text")?.unwrap_or_default();
    let fields = FieldsBuilder::new().null("body_text");
    // Format 5 wrote the body at the end of the search text, so this is
    // every content it wrote.
    if text.ends_with(&body) {
        let start = (text.len() - body.len()) as u64;
        return Ok(Some(fields.u64("body_start", start).build()));
    }
    // Written some other way: the search text is written again, as it is
    // written now.
    let (text, start) = match content.json::<MessageHeaders>("headers") {
        Ok(headers) => search_text(&headers, &body),
        Err(error) => {
            // Its headers do not read, so neither does the message; its
            // body is still kept, after what search found it by.
            tracing::warn!(
                content = content.id(),
                %error,
                "a message's headers do not read; its body is kept after its search text"
            );
            let text = format!("{text}\n");
            let start = text.len() as u64;
            (text + &body, start)
        }
    };
    Ok(Some(
        fields
            .str("search_text", text)
            .u64("body_start", start)
            .build(),
    ))
}

#[cfg(test)]
#[path = "bodies_once_tests.rs"]
mod tests;
