//! The Social calls an agent makes: groups, channels, posts and private
//! messages of the social (OFSCP) accounts it sees (docs/ofscp.md,
//! "Agents (MCP)").
//!
//! Places are named by `account` (the social account's actor) and `place`
//! (a channel's URI or a conversation's id), and messages by those and
//! their `message` id, as the answers give them.

use serde::{Deserialize, Serialize};

use crate::social_view_shape::SocialViewShape;

/// One Social call, as an agent asks for it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "social", rename_all = "snake_case")]
pub enum SocialCall {
    /// The social accounts the agent sees.
    Accounts,
    /// The views of Social's sidebar, in its order, each with its counts.
    Views,
    /// Every channel and private conversation the accounts have.
    Places,
    /// The private conversations, the one something was last said in
    /// first.
    Conversations,
    /// A page of messages, newest first: what a view shows (by id or
    /// name), or the threads of one place.
    Page {
        #[serde(default)]
        view: Option<String>,
        #[serde(default)]
        account: Option<String>,
        #[serde(default)]
        place: Option<String>,
        /// Where the page starts: the `older` an earlier page gave.
        #[serde(default)]
        before: Option<String>,
        limit: usize,
    },
    /// The thread a message is in: what begins it and every reply.
    Thread {
        account: String,
        place: String,
        message: String,
    },
    /// Messages in every place, by words, `from:` and `tag:`.
    Search { query: String, limit: usize },
    /// The drafts of the accounts, the most recently changed first.
    Drafts,
    /// Write a draft for the person: a new one (`draft` none), or one
    /// already kept, its title, body or tags changed. It is the agent's
    /// proposal: nothing goes until the person publishes or sends it.
    SaveDraft {
        #[serde(default)]
        draft: Option<String>,
        /// A new draft's account, place, the message it answers there,
        /// and kind (`chat`, `memo`, `article`).
        #[serde(default)]
        account: Option<String>,
        #[serde(default)]
        place: Option<String>,
        #[serde(default)]
        reply_to: Option<String>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        body: Option<String>,
        #[serde(default)]
        tags: Option<Vec<String>>,
        /// Why, in the agent's words, shown to the person beside it.
        #[serde(default)]
        reason: Option<String>,
    },
    /// Delete a draft.
    DiscardDraft { draft: String },
    /// Mark a place read, up to a message or all of it.
    MarkRead {
        account: String,
        place: String,
        #[serde(default)]
        up_to: Option<String>,
    },
    /// Make a view (`view` none) or change one, by id or name.
    SaveView {
        #[serde(default)]
        view: Option<String>,
        change: SocialViewShape,
    },
    /// Delete one of the person's views, or put a built-in one back.
    DeleteView { view: String },
}

impl SocialCall {
    /// Whether the call changes Social, and for which account the engine
    /// has something to send.
    pub fn changes(&self) -> Option<Option<String>> {
        match self {
            SocialCall::MarkRead { account, .. } => Some(Some(account.clone())),
            SocialCall::SaveDraft { .. }
            | SocialCall::DiscardDraft { .. }
            | SocialCall::SaveView { .. }
            | SocialCall::DeleteView { .. } => Some(None),
            _ => None,
        }
    }
}
