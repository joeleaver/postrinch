//! What the Social window tells the person when something fails: plain
//! sentences, as `postrinch_social::said` gives them for the engine's
//! errors, for the commands' errors and for files on this computer too.
//! The error itself goes to the log.

use postrinch_commands::CommandError;
pub use postrinch_social::{said, sentence};

/// What the person is told when engine work stopped without an answer (it
/// panicked, or the runtime shut down).
pub const STOPPED: &str =
    "Postrinch stopped partway through this. Try again; if it keeps happening, the log says why.";

/// What the person is told of a command that failed.
pub fn said_command(error: &CommandError) -> String {
    match error {
        CommandError::UnknownSocialAccount(actor) => {
            format!("@{actor} is no longer on this computer.")
        }
        // Already one sentence for the person.
        CommandError::Invalid(why)
        | CommandError::NotEditable(why)
        | CommandError::EditsOver(why) => sentence(why),
        other => {
            tracing::warn!(error = %other, "a Social command failed");
            "Postrinch could not do this on this computer. Try again; if it keeps happening, \
             the log says why."
                .to_owned()
        }
    }
}

/// `sentence`, for the person, of an error of this computer's own (the
/// clipboard, a picture library, the browser); the error goes to the log.
pub fn logged(error: &dyn std::fmt::Display, sentence: &str) -> String {
    tracing::warn!(%error, "{sentence}");
    sentence.to_owned()
}

/// Why a file on this computer could not be read or written, as the end
/// of a sentence that names it ("… could not be read: {why}").
pub fn said_of_io(error: &std::io::Error) -> &'static str {
    use std::io::ErrorKind::{
        AlreadyExists, IsADirectory, NotFound, PermissionDenied, ReadOnlyFilesystem, StorageFull,
    };
    match error.kind() {
        NotFound => "it is no longer there",
        PermissionDenied => "Postrinch is not allowed to use it",
        IsADirectory => "it is a folder",
        StorageFull => "the disk is full",
        ReadOnlyFilesystem => "that place cannot be written to",
        AlreadyExists => "there is a file of that name already",
        _ => "this computer would not allow it",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_account_is_said_plainly() {
        let gone = CommandError::UnknownSocialAccount("ada@home.example".into());
        assert_eq!(
            said_command(&gone),
            "@ada@home.example is no longer on this computer."
        );
    }

    #[test]
    fn an_invalid_request_keeps_its_sentence() {
        let invalid = CommandError::Invalid("write something first".into());
        assert_eq!(said_command(&invalid), "Write something first.");
    }

    #[test]
    fn a_logged_error_says_only_the_sentence() {
        let error = std::io::Error::other("X11 selection owner gone");
        assert_eq!(
            logged(&error, "The link was not copied."),
            "The link was not copied."
        );
    }

    #[test]
    fn a_file_error_says_no_os_code() {
        let gone = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(said_of_io(&gone), "it is no longer there");
        let other = std::io::Error::other("os error 5");
        assert!(!said_of_io(&other).contains("os error"));
    }
}
