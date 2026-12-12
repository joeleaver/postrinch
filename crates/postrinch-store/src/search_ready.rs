//! Searching by words while the full-text index is being built.
//!
//! rhypedb builds a full-text index in the background when it cannot use
//! the one on disk: on the first start after an upgrade that changed how
//! the index is kept (rhypedb 0.3 rebuilt every one), or when the schema
//! adds or changes an `@fulltext` field. Until it is done a search by
//! words cannot be answered, while everything else keeps working. That is
//! not a failure: the store says so with [`StoreError::SearchNotReady`],
//! and [`Store::search_progress`] says how far the build has come, so the
//! window and agents can say search is getting ready and ask again.

use rhypedb_engine::EngineError;
use rhypedb_engine::fulltext::BuildState;

use crate::{Store, StoreError};

/// How far the full-text index's build has come, in objects indexed of
/// those there were when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexProgress {
    pub indexed: u64,
    pub total: u64,
}

impl IndexProgress {
    /// Whole percent done, 0 when the build has nothing counted yet.
    pub fn percent(&self) -> u64 {
        if self.total == 0 {
            return 0;
        }
        (self.indexed.min(self.total) * 100) / self.total
    }
}

impl Store {
    /// `None` when search by words is ready; otherwise how far the build of
    /// the full-text indexes still building has come, summed over them.
    pub fn search_progress(&self) -> Option<IndexProgress> {
        let mut building = self
            .db
            .fulltext_status()
            .into_iter()
            .filter(|field| field.state == BuildState::Building)
            .peekable();
        building.peek()?;
        Some(building.fold(
            IndexProgress {
                indexed: 0,
                total: 0,
            },
            |sum, field| IndexProgress {
                indexed: sum.indexed + field.indexed,
                total: sum.total + field.total,
            },
        ))
    }
}

/// A full-text search's error as the store gives it: an index still being
/// built is [`StoreError::SearchNotReady`], not a database failure.
pub(crate) fn search_error(error: EngineError) -> StoreError {
    match error {
        EngineError::FulltextIndexBuilding { indexed, total, .. } => {
            StoreError::SearchNotReady(IndexProgress { indexed, total })
        }
        other => StoreError::Engine(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_being_built_is_not_a_failure() {
        let building = EngineError::FulltextIndexBuilding {
            type_name: "MessageContent".into(),
            field: "search_text".into(),
            indexed: 41,
            total: 100,
        };
        let error = search_error(building);
        let progress = IndexProgress {
            indexed: 41,
            total: 100,
        };
        assert!(matches!(error, StoreError::SearchNotReady(p) if p == progress));
        assert_eq!(
            error.to_string(),
            "search is getting ready (41% indexed); try again in a moment"
        );
        let other = search_error(EngineError::FulltextQuery("bad".into()));
        assert!(matches!(other, StoreError::Engine(_)));
    }

    #[test]
    fn percent_is_whole_and_never_past_done() {
        let at = |indexed, total| IndexProgress { indexed, total }.percent();
        assert_eq!(at(0, 0), 0);
        assert_eq!(at(1, 3), 33);
        assert_eq!(at(5, 3), 100);
    }

    #[test]
    fn a_new_store_can_search_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.search_progress(), None);
    }
}
