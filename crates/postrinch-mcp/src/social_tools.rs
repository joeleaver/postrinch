//! The Social tools: groups, channels, posts and private messages of the
//! person's social (OFSCP) accounts (docs/ofscp.md, "Agents (MCP)").

use postrinch_agents::{Call, SocialCall};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::tools::Postrinch;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SocialPageArgs {
    /// A view, by its `view` key or its name as list_social_views gives
    /// them: what it shows, newest first. With `account` and `place`, that
    /// one of its places alone.
    #[serde(default)]
    pub view: Option<String>,
    /// A social account, as list_social_accounts gives it: with `place`,
    /// that place's threads, newest first.
    #[serde(default)]
    pub account: Option<String>,
    /// A channel or conversation, by its `place` as list_social_places
    /// gives it.
    #[serde(default)]
    pub place: Option<String>,
    /// The `older` the previous page gave, for the page after it.
    #[serde(default)]
    pub before: Option<String>,
    /// At most this many messages (default 25, at most 100).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SocialMessageArgs {
    /// The social account, as the message's `account`.
    pub account: String,
    /// Its channel or conversation, as the message's `place`.
    pub place: String,
    /// The message's id, as its `message`.
    pub message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SocialSearchArgs {
    /// Words, `from:someone@provider` and `tag:something`, as Social's
    /// search box takes them.
    pub query: String,
    /// At most this many messages (default 25, at most 100).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[tool_router(router = social_router, vis = "pub(crate)")]
impl Postrinch {
    /// The social (OFSCP) accounts you may see: each one's `account`
    /// (`handle@provider`), whether it is connected (`state`), and the
    /// person's own profile.
    #[tool(name = "list_social_accounts")]
    async fn list_social_accounts(&self) -> Result<String, String> {
        self.social(SocialCall::Accounts).await
    }

    /// The views in Social's sidebar, in its order: Home (posts of the
    /// channels the person follows), Mentions, Messages (private
    /// conversations), Drafts, the person's own views (places and groups
    /// they chose, maybe filtered by kind or search), then All channels.
    /// Each with its `view` key, its places and groups, and its unread and
    /// mention counts.
    #[tool(name = "list_social_views")]
    async fn list_social_views(&self) -> Result<String, String> {
        self.social(SocialCall::Views).await
    }

    /// Every channel and private conversation of the accounts: each one's
    /// `account` and `place` (which name it to the other tools), its kind,
    /// group, unread and mention counts, and what the account may post
    /// there.
    #[tool(name = "list_social_places")]
    async fn list_social_places(&self) -> Result<String, String> {
        self.social(SocialCall::Places).await
    }

    /// The private conversations, the one something was last said in
    /// first, with how the last message starts.
    #[tool(name = "list_social_conversations")]
    async fn list_social_conversations(&self) -> Result<String, String> {
        self.social(SocialCall::Conversations).await
    }

    /// A page of messages, newest first: what a view shows, or the
    /// threads of one place (what begins each, with how many replies are
    /// under it). `older` is where the next page starts; read_social_thread
    /// gives a thread's replies.
    #[tool(name = "list_social_messages")]
    async fn list_social_messages(
        &self,
        Parameters(args): Parameters<SocialPageArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::Page {
            view: args.view,
            account: args.account,
            place: args.place,
            before: args.before,
            limit: args.limit.unwrap_or(25),
        })
        .await
    }

    /// The thread a message is in: the message that begins it (a post,
    /// article or memo, or a chat line) and every reply under it, oldest
    /// first, each with its body.
    #[tool(name = "read_social_thread")]
    async fn read_social_thread(
        &self,
        Parameters(args): Parameters<SocialMessageArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::Thread {
            account: args.account,
            place: args.place,
            message: args.message,
        })
        .await
    }

    /// Search the messages of every place, best match first; with no
    /// words, the newest that `from:` and `tag:` name. Only what Postrinch
    /// has kept is searched.
    #[tool(name = "search_social")]
    async fn search_social(
        &self,
        Parameters(args): Parameters<SocialSearchArgs>,
    ) -> Result<String, String> {
        self.social(SocialCall::Search {
            query: args.query,
            limit: args.limit.unwrap_or(25),
        })
        .await
    }
}

impl Postrinch {
    pub(crate) async fn social(&self, call: SocialCall) -> Result<String, String> {
        self.call(Call::Social(call)).await
    }
}
