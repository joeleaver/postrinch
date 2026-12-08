//! Postrinch's domain types.
//!
//! What an account, a message, a thread, a label and a saved view *are*,
//! independent of where they are stored (`postrinch-store`) or where they
//! come from (`postrinch-sync`). Nothing here does I/O.

mod account;
mod address;
mod calendar;
mod calendar_share;
mod change;
mod draft;
mod imap;
mod imap_search;
mod imap_state;
mod label;
mod look_alike;
mod message;
mod mime;
mod safe_name;
mod size;
mod thread;
mod time;
mod view;

pub use account::{Account, AccountState, Provider, SignInReason};
pub use address::{AddressError, EmailAddress, Mailbox};
pub use calendar::{
    Answer, Attendee, CalendarEvent, CalendarInfo, Day, EventChange, EventDraft, EventProposal,
    EventRecord, EventStart, EventWhen, Invitation, InvitationKind, ProposedAnswer,
};
pub use calendar_share::{CalendarRole, CalendarShare, ShareWho};
pub use change::MessageChange;
pub use draft::{
    Answering, AttachmentOrigin, Draft, DraftAttachment, MAX_ATTACHED, NotAnAddress, Proposal,
    format_mailboxes, parse_mailboxes,
};
pub use imap::{FolderRoles, ImapSettings, Security, Server, SignInMethod};
pub use imap_search::{ImapAlternative, ImapSearch, SearchKey};
pub use imap_state::{FolderRole, ImapCopyAttempt, ImapFolder, ImapPlace};
pub use label::{Label, LabelColor, LabelKind, LabelPrefs, LabelVisibility, SystemLabel};
pub use look_alike::names_look_alike;
pub use message::{AttachmentInfo, Flags, Message, MessageHeaders, ProviderMessageId};
pub use mime::mime_for;
pub use safe_name::{name_for_window, plain_name};
pub use size::size_text;
pub use thread::{ProviderThreadId, ThreadSummary, answered, is_draft, is_mine};
pub use time::Timestamp;
pub use view::{ListOrder, SavedView, ViewCount, ViewError, ViewRows};
