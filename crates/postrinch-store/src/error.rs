use postrinch_model::EmailAddress;
use rhypedb_engine::EngineError;

pub type StoreResult<T> = Result<T, StoreError>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the store schema does not parse: {0}")]
    Schema(String),
    #[error("database: {0}")]
    Engine(#[from] EngineError),
    #[error("blob store: {0}")]
    Io(#[from] std::io::Error),
    #[error("no account {0} in the store")]
    UnknownAccount(EmailAddress),
    /// The account is being removed, and cannot be added again before that
    /// is done.
    #[error("{0} is still being removed from this computer")]
    BeingRemoved(EmailAddress),
    #[error("no message {id} in account {account}")]
    UnknownMessage { account: EmailAddress, id: String },
    /// A message carries a label the store does not have: put labels before
    /// the messages that use them.
    #[error("no label {id} in account {account}")]
    UnknownLabel { account: EmailAddress, id: String },
    /// A place names an IMAP folder the store does not have: put folders
    /// before the places in them.
    #[error("no IMAP folder {id} in account {account}")]
    UnknownImapFolder { account: EmailAddress, id: String },
    /// The store was written in a format too old to upgrade (see
    /// `format.rs`). The fix is to delete `dir` and add the accounts again.
    #[error(
        "the store at {} was written by another build of Postrinch ({found}); \
         delete that directory and add your accounts again (raw messages are kept)",
        dir.display()
    )]
    OldFormat {
        dir: std::path::PathBuf,
        found: String,
    },
    /// The store was written by a newer Postrinch, in a format this one
    /// does not know. It is left as it is: the newer Postrinch opens it.
    #[error(
        "the store at {} was written by a newer Postrinch (format {found}; this one \
         reads format {current} and older): update Postrinch to open it",
        dir.display()
    )]
    NewerFormat {
        dir: std::path::PathBuf,
        found: u32,
        current: u32,
    },
    /// Upgrading the store from an older format failed part-way. What was
    /// done stays done, and opening the store again carries on from there.
    #[error("upgrading the store at {} from format {from} failed: {cause}", dir.display())]
    Upgrade {
        dir: std::path::PathBuf,
        from: u32,
        cause: Box<StoreError>,
    },
    /// Something asked of a store inside [`crate::Store::in_one_write`]
    /// that a batch cannot do: a deletion, a read that would not see the
    /// batch's own writes, or a write after the batch ended. A bug.
    #[error("{0} cannot be done inside one write with others")]
    NotInOneWrite(&'static str),
    /// A search by words while the full-text index is still being built
    /// (search_ready.rs). Not a failure: the same search works once it is.
    #[error("{}", not_ready_text(.0))]
    SearchNotReady(crate::IndexProgress),
    /// A search by words after the full-text index's build failed
    /// (search_ready.rs): it is unavailable until the store is next opened,
    /// when the build runs again.
    #[error(
        "search by words is unavailable: building its index failed; \
         it is built again the next time the mail store is opened"
    )]
    SearchFailed,
    /// A stored object does not decode to what the schema promises: a bug,
    /// or a database written by a different version of Postrinch.
    #[error("stored {type_name} {object_id} is malformed: {detail}")]
    Corrupt {
        type_name: &'static str,
        object_id: u64,
        detail: String,
    },
}

fn not_ready_text(progress: &crate::IndexProgress) -> String {
    match progress.total {
        0 => "search is getting ready; try again in a moment".to_string(),
        _ => format!(
            "search is getting ready ({}% indexed); try again in a moment",
            progress.percent()
        ),
    }
}

impl StoreError {
    pub(crate) fn corrupt(type_name: &'static str, object_id: u64, detail: impl ToString) -> Self {
        Self::Corrupt {
            type_name,
            object_id,
            detail: detail.to_string(),
        }
    }
}
