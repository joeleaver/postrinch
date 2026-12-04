use postrinch_model::{EmailAddress, SystemLabel};
use postrinch_store::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("no account {0}")]
    UnknownAccount(EmailAddress),
    /// A social account (by its actor, `handle@domain`) the store does not
    /// have, or this caller does not see.
    #[error("no social account {0}")]
    UnknownSocialAccount(String),
    /// What the person or agent asked for cannot be done as asked: one
    /// sentence saying why.
    #[error("{0}")]
    Invalid(String),
    /// Changes kept for a post published already that can no longer be
    /// edited: deleted, or gone from this computer. One sentence saying
    /// why; the changes were not kept, and those kept before are gone.
    #[error("{0}")]
    NotEditable(String),
    /// A message of the account's own whose time for edits
    /// (`permissions.editUntil`) is over, by this computer's clock: it can
    /// no longer be edited. One sentence saying so. Changes to it being
    /// kept were not, and those kept before are gone.
    #[error("{0}")]
    EditsOver(String),
    #[error("not a colour: {0:?} (expected #rrggbb)")]
    BadColor(String),
    #[error("account {account} has no {label:?} label")]
    NoSystemLabel {
        account: EmailAddress,
        label: SystemLabel,
    },
}

pub type CommandResult<T> = Result<T, CommandError>;
