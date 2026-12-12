//! The command layer: every action Postrinch offers, for the window and for
//! agents alike.
//!
//! Each command takes plain arguments and returns plain results that
//! serialize, so the MCP server can expose the same commands the window
//! calls. Reading, and changing mail in ways that can be undone and stay in
//! the account ([`ThreadAction`]); sending, and the person's confirmation
//! it needs, come later. Social accounts' commands are in `social/`.

mod accounts;
mod actions;
mod arrived;
mod attachments;
mod bulk;
mod calendar;
mod calendar_times;
mod error;
mod event_proposals;
mod filters;
mod folders;
mod imap_search;
mod invitations;
mod labels;
mod made;
mod messages;
mod opened;
mod query;
mod query_or;
mod received_name;
mod reminders;
mod rules;
mod rules_proposed;
mod rules_run;
mod scope;
mod search;
mod search_find;
mod search_remote;
mod social;
mod system_labels;
mod threads;
mod views;
mod views_accounts;
mod views_counts;
mod views_labelled;
mod writing;

use postrinch_store::Store;

pub use accounts::AccountInfo;
pub use actions::{LabelChoice, ThreadAction, ThreadRef};
pub use arrived::{Arrived, Watched};
pub use attachments::{file_name, is_program, mime_for};
pub use calendar::{FreeTime, Happening, Hours};
pub use error::{CommandError, CommandResult};
pub use filters::{Archived, CATEGORY_NAMES, Filters, LabelPick};
pub use folders::{AccountFolders, Folder, FolderEntry, Sidebar};
pub use invitations::{may_invite, may_share_calendar};
pub use labels::{AppLabels, Chip, LabelNode, LabelRole, LabelTree, app_of, label_term, role};
pub use made::Made;
pub use messages::{Grouping, MessageRef};
pub use opened::Opened;
pub use postrinch_model::size_text;
pub use postrinch_render::Part;
pub use postrinch_render::Rendered;
pub use postrinch_render::SharedCalendar;
pub use postrinch_store::{IndexProgress, PersonEntry, SearchState};
pub use query::{LabelName, Last, Query, label_matches};
pub use received_name::received_name;
pub use reminders::{Due, ReminderRules};
pub use rules::{AlreadyHere, Matched, RulesPage};
pub use rules_proposed::{AgentEdit, RuleProposal};
pub use rules_run::{AgentAsk, Ran};
pub use search::{Excerpt, Remote, SearchResults};
pub use social::*;
pub use threads::{CATEGORIES, ListOrder, Thread, ThreadPage, ThreadRow};
pub use views::{EVERYTHING_ELSE, Place, ViewEntry, ViewTally};
pub use views_accounts::{built_in_holds, followed};
pub use views_counts::{Uncounted, ViewCounts};
pub use writing::{Queued, Start};

/// The commands, over one store. Cheap to clone.
#[derive(Clone)]
pub struct Commands {
    store: Store,
    /// The accounts this caller sees; `None` for all of them.
    only: scope::Only,
}

impl Commands {
    /// Commands that see every account, as the window does.
    pub fn new(store: Store) -> Self {
        Self { store, only: None }
    }

    /// Give the memory the store's reads took back to the system.
    pub fn release_memory(&self) {
        self.store.release_memory();
    }
}
