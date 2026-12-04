//! The Social calls an agent makes: groups, channels, posts and private
//! messages of the social (OFSCP) accounts it sees (docs/ofscp.md,
//! "Agents (MCP)").
//!
//! Places are named by `account` (the social account's actor) and `place`
//! (a channel's URI or a conversation's id), and messages by those and
//! their `message` id, as the answers give them.

use serde::{Deserialize, Serialize};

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
}
