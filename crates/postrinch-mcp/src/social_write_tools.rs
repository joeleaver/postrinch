//! The Social tools that change something here: drafts proposed to the
//! person, read markers, and the person's views (docs/ofscp.md, "Agents
//! (MCP)"). None publishes, sends or answers anyone: a draft goes only when
//! the person presses Publish or Send.

use postrinch_agents::SocialCall;
use postrinch_agents::social_view_shape::SocialViewShape;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::tools::Postrinch;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveSocialDraftArgs {
    /// To change a draft you proposed: its `draft` id, as
    /// list_social_drafts gives it. Leave it out to write a new one, which
    /// needs an `account`.
    #[serde(default)]
    pub draft: Option<String>,
    /// A new draft's social account, as list_social_accounts gives it.
    #[serde(default)]
    pub account: Option<String>,
    /// Where a new draft goes: a channel or conversation, by its `place` as
    /// list_social_places gives it. A message needs one; for a memo or
    /// article, leave it out for the person to choose.
    #[serde(default)]
    pub place: Option<String>,
    /// The message a new draft answers there, by its `message` id.
    #[serde(default)]
    pub reply_to: Option<String>,
    /// A new draft's kind: `chat` (a line in a channel or conversation, the
    /// default), `memo` (a short post) or `article` (a titled post written
    /// in Markdown).
    #[serde(default)]
    pub kind: Option<String>,
    /// An article's title.
    #[serde(default)]
    pub title: Option<String>,
    /// What it says: plain text, or Markdown for an article.
    #[serde(default)]
    pub body: Option<String>,
    /// Its tags, without `#`.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Why you wrote it, shown to the person beside it.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SocialDraftArgs {
    /// The draft's `draft` id, as list_social_drafts gives it.
    pub draft: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MarkSocialReadArgs {
    /// The social account, as the place's `account`.
    pub account: String,
    /// The channel or conversation, as its `place`.
    pub place: String,
    /// Mark read up to this message (its `message` id) and what came
    /// before it; leave it out for all of the place.
    #[serde(default)]
    pub up_to: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveSocialViewArgs {
    /// To change a view: its `view` key or its name, as list_social_views
    /// gives them. Leave it out to make a new view, which needs a `name`.
    #[serde(default)]
    pub view: Option<String>,
    /// What to set. Only what is given changes.
    #[serde(flatten)]
    pub change: SocialViewShape,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SocialViewArgs {
    /// The view's `view` key or its name, as list_social_views gives them.
    pub view: String,
}

#[tool_router(router = social_write_router, vis = "pub(crate)")]
impl Postrinch {
    /// The drafts of the accounts, the most recently changed first: the
    /// person's own and those agents proposed (`proposal` names the agent
    /// and its reason, and whether the person has taken it over).
    #[tool(name = "list_social_drafts")]
    async fn list_social_drafts(&self) -> Result<String, String> {
        self.social(SocialCall::Drafts).await
    }

    /// Write a post, reply or message for the person: a draft that waits
    /// in Social › Drafts with your reason beside it, and goes only if they
    /// press Publish or Send (they may change it or discard it). You cannot
    /// publish or send yourself. You may change or discard only your own
    /// proposals, until the person saves one: from then it is theirs.
    #[tool(name = "save_social_draft")]
    async fn save_social_draft(
        &self,
        Parameters(args): Parameters<SaveSocialDraftArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::SaveDraft {
            draft: args.draft,
            account: args.account,
            place: args.place,
            reply_to: args.reply_to,
            kind: args.kind,
            title: args.title,
            body: args.body,
            tags: args.tags,
            reason: args.reason,
        })
        .await
    }

    /// Discard a draft you proposed, while the person has not saved it.
    #[tool(name = "discard_social_draft")]
    async fn discard_social_draft(
        &self,
        Parameters(args): Parameters<SocialDraftArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::DiscardDraft { draft: args.draft })
            .await
    }

    /// Mark a channel or conversation read, as the person does by reading
    /// it: up to a message, or all of it. The same channel in the person's
    /// other accounts is marked too, and providers that keep read markers
    /// are told.
    #[tool(name = "mark_social_read")]
    async fn mark_social_read(
        &self,
        Parameters(args): Parameters<MarkSocialReadArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::MarkRead {
            account: args.account,
            place: args.place,
            up_to: args.up_to,
        })
        .await
    }

    /// Make a view in Social's sidebar, or change one, as the person does
    /// in its panel: the places and groups it shows, the kinds of message,
    /// a search, how it reads and what it counts. Make one when the person
    /// asks for it, not to do your own work: list_social_messages and
    /// search_social do that.
    #[tool(name = "save_social_view")]
    async fn save_social_view(
        &self,
        Parameters(args): Parameters<SaveSocialViewArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::SaveView {
            view: args.view,
            change: args.change,
        })
        .await
    }

    /// Delete one of the person's views, or put a built-in view back as it
    /// was.
    #[tool(name = "delete_social_view")]
    async fn delete_social_view(
        &self,
        Parameters(args): Parameters<SocialViewArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::DeleteView { view: args.view })
            .await
    }
}
