//! The drafts the store keeps for social (OFSCP) accounts: posts,
//! replies and messages being written, the changes to a published post
//! not yet saved, and the files of each, uploaded as they join.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ContentKind;
#[cfg(doc)]
use super::SocialOutboxEntry;

/// A picture, video or file on a draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "from")]
pub enum DraftMedia {
    /// A file on this computer, picked or dropped, not yet uploaded.
    File { path: PathBuf, mime: Option<String> },
    /// Bytes kept in the blob store (a pasted picture), not yet uploaded.
    Kept {
        blob: String,
        name: String,
        mime: Option<String>,
    },
    /// Uploaded: the Attachment object the provider gave back, whole.
    Uploaded { attachment: Value },
}

/// A post, reply or message being written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SocialDraft {
    pub id: String,
    /// The account's actor.
    pub account: String,
    /// The place it goes to; `None` until chosen.
    pub place: Option<String>,
    /// The message it answers, in that place.
    pub reply_to: Option<String>,
    pub updated: i64,
    pub kind: ContentKind,
    pub title: Option<String>,
    /// The body, in Markdown.
    pub body: String,
    pub tags: Vec<String>,
    pub cover: Option<DraftMedia>,
    pub attachments: Vec<DraftMedia>,
    /// The account's own article or memo, published already in `place`,
    /// whose changes this holds until they are saved as an edit of it;
    /// `None` for something new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits: Option<String>,
    /// The agent that wrote it for the person, and why: it goes only when
    /// the person publishes or sends it, as an agent's mail does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<SocialProposal>,
}

/// An agent's proposal: a draft it wrote for the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocialProposal {
    /// The agent's name, as Settings › Agents shows it.
    pub agent: String,
    /// Why it wrote it, in its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The person has saved it since: what it says is theirs now, and no
    /// agent changes or discards it. It still names the agent that began it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taken_over: bool,
}

impl SocialProposal {
    /// A proposal of `agent`'s, the person not having saved it yet.
    pub fn new(agent: &str, reason: Option<String>) -> Self {
        Self {
            agent: agent.to_owned(),
            reason,
            taken_over: false,
        }
    }
}

/// A file of a draft, uploaded as it joined the draft's tray, before the
/// draft is sent; or why it could not be. Kept while the draft carries the
/// file: sending the draft hands an upload to its queued change
/// ([`SocialOutboxEntry::uploads`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SocialDraftUpload {
    /// The account's actor.
    pub account: String,
    /// The draft's id.
    pub draft: String,
    /// The file as the draft carries it.
    pub media: DraftMedia,
    /// The place it was uploaded for, which says the upload's `target`;
    /// `None` when the draft had none yet. An upload for another place
    /// than the draft goes to is not used.
    pub place: Option<String>,
    /// When it was uploaded, or failed.
    pub at: i64,
    pub result: DraftUploadResult,
}

/// What came of uploading a draft's file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum DraftUploadResult {
    /// It is up: the Attachment its provider gave back, whole.
    Uploaded { attachment: Value },
    /// It could not be uploaded, and why; `refused` when it never will be
    /// as it is (the file is gone, or the provider refused it).
    Failed { error: String, refused: bool },
}
