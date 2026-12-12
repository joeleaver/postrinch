//! Searching by words while the full-text index is being built.
//!
//! rhypedb builds a full-text index in the background when it cannot use
//! the one on disk: on the first start after an upgrade that changed how
//! the index is kept (rhypedb 0.3 rebuilt every one), or when the schema
//! adds or changes an `@fulltext` field. Until it is done a search by
//! words cannot be answered, while everything else keeps working. That is
//! not a failure: the store says so with [`StoreError::SearchNotReady`],
//! and [`Store::search_state`] says how far the build has come, so the
//! window and agents can say search is getting ready and ask again.
//!
//! A build can also fail (rhypedb logs why). The index then stays
//! unfinished until the store is next opened, when rhypedb builds it again:
//! a search by words fails with [`StoreError::SearchFailed`] meanwhile.

use rhypedb_engine::EngineError;
use rhypedb_engine::fulltext::{BuildState, FulltextIndexStatus};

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

/// Whether search by words can be answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchState {
    #[default]
    Ready,
    /// The full-text indexes are being built, this far.
    Building(IndexProgress),
    /// Building one failed: search by words is unavailable until the store
    /// is next opened, when the build runs again.
    Failed,
}

impl Store {
    /// Whether search by words is ready, being built (and how far it has
    /// come, summed over the indexes still building), or failed to build.
    pub fn search_state(&self) -> SearchState {
        state_of(&self.db.fulltext_status(), self.db.fulltext_tasks_failed())
    }

    /// A full-text search's error as the store gives it: an index still
    /// being built is [`StoreError::SearchNotReady`], one whose build
    /// failed [`StoreError::SearchFailed`], not a database failure.
    pub(crate) fn search_error(&self, error: EngineError) -> StoreError {
        search_error(error, self.db.fulltext_tasks_failed())
    }
}

/// [`Store::search_state`] from the indexes' status and how many of the
/// builder's tasks failed. rhypedb runs every build before any sweep of
/// old rows, one at a time, so a failed task while an index is still
/// building means a build failed: that index stays unfinished until the
/// next open, and search by words with it. A failed sweep alone leaves
/// every index built, and search works. rhypedb does not say which build
/// failed: while one index's build has failed and another's still runs,
/// a search with the one still running is said to have failed too, until
/// that build is done.
fn state_of(status: &[FulltextIndexStatus], failed: usize) -> SearchState {
    let mut building = status
        .iter()
        .filter(|field| field.state == BuildState::Building)
        .peekable();
    if building.peek().is_none() {
        return SearchState::Ready;
    }
    if failed > 0 {
        return SearchState::Failed;
    }
    SearchState::Building(building.fold(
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

/// [`Store::search_error`], given how many of the builder's tasks failed.
fn search_error(error: EngineError, failed: usize) -> StoreError {
    match error {
        EngineError::FulltextIndexBuilding { .. } if failed > 0 => StoreError::SearchFailed,
        EngineError::FulltextIndexBuilding { indexed, total, .. } => {
            StoreError::SearchNotReady(IndexProgress { indexed, total })
        }
        other => StoreError::Engine(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn building(indexed: u64, total: u64) -> EngineError {
        EngineError::FulltextIndexBuilding {
            type_name: "MessageContent".into(),
            field: "search_text".into(),
            indexed,
            total,
        }
    }

    fn field(name: &str, state: BuildState, indexed: u64, total: u64) -> FulltextIndexStatus {
        FulltextIndexStatus {
            name: name.into(),
            state,
            generation: 1,
            documents: indexed,
            indexed,
            total,
        }
    }

    #[test]
    fn an_index_being_built_is_not_a_failure() {
        let error = search_error(building(41, 100), 0);
        let progress = IndexProgress {
            indexed: 41,
            total: 100,
        };
        assert!(matches!(error, StoreError::SearchNotReady(p) if p == progress));
        assert_eq!(
            error.to_string(),
            "search is getting ready (41% indexed); try again in a moment"
        );
        let other = search_error(EngineError::FulltextQuery("bad".into()), 0);
        assert!(matches!(other, StoreError::Engine(_)));
    }

    #[test]
    fn a_build_that_failed_says_so_and_when_it_is_tried_again() {
        let error = search_error(building(41, 100), 1);
        assert!(matches!(error, StoreError::SearchFailed));
        assert_eq!(
            error.to_string(),
            "search by words is unavailable: building its index failed; \
             it is built again the next time the mail store is opened"
        );
    }

    #[test]
    fn the_state_sums_the_indexes_still_building() {
        let mail = field("MessageContent.search_text", BuildState::Building, 30, 80);
        let social = field("SocialContent.search_text", BuildState::Building, 11, 20);
        let built = field("Other.text", BuildState::Built, 5, 5);
        let dropping = field("Other.field#3", BuildState::Dropping, 0, 0);
        assert_eq!(
            state_of(&[mail.clone(), social, built.clone()], 0),
            SearchState::Building(IndexProgress {
                indexed: 41,
                total: 100,
            })
        );
        // A sweep of old rows does not hold search up.
        assert_eq!(
            state_of(&[built.clone(), dropping.clone()], 0),
            SearchState::Ready
        );
        // A failed task while an index builds: that build failed.
        assert_eq!(state_of(&[mail, built.clone()], 1), SearchState::Failed);
        // Only a sweep failed: every index is built, and search works.
        assert_eq!(state_of(&[built, dropping], 1), SearchState::Ready);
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
        assert_eq!(store.search_state(), SearchState::Ready);
    }
}
