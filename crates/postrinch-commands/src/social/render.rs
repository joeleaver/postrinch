//! A message's body ready to show, cleaned as mail is (`postrinch-render`'s
//! `social`), its pictures from the blob store once fetched.

use base64::Engine as _;
use postrinch_render::social::{Attachment, Body, Options, Post, Rendered, render_post};
use postrinch_store::{PlaceKind, SocialMessage, social_account_key};
use serde_json::Value;

use super::{actor_domain, str_at, uri_domain};
use crate::{CommandError, CommandResult, Commands};

impl Commands {
    /// `message`'s body (as a page or thread gives it) ready to show, with
    /// pictures from their addresses only when `pictures` (§5.3: once the
    /// person asks, or a setting of theirs says so). A picture already
    /// fetched is shown either way.
    pub fn render_social(
        &self,
        message: &SocialMessage,
        pictures: bool,
    ) -> CommandResult<Rendered> {
        self.render_social_with(message, pictures, |actor, attachment, mime| {
            self.picture(actor, attachment, mime)
        })
    }

    /// `message`'s body ready to show where its pictures and files show
    /// beside it, each by its `attachment:<id>`: the body has none of them.
    pub fn render_social_body(&self, message: &SocialMessage) -> CommandResult<Rendered> {
        self.render_social_with(message, false, |_, _, _| Ok(None))
    }

    /// An article's or memo's body (a message's, or a draft's shown as
    /// one) ready for its reader: cut where it shows its attachments, which
    /// the window shows in boxes of their own (`render_post`). An article
    /// with no `title` takes its leading level-1 heading as one (§5.3
    /// *Article fields*).
    pub fn render_social_post(&self, message: &SocialMessage) -> CommandResult<Post> {
        let object = &message.message;
        let titled = object
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|t| !t.trim().is_empty());
        let title_from_body = message.kind == "article" && !titled;
        self.with_body(
            message,
            |_, _, _| Ok(None),
            |body| render_post(body, options(message, false), title_from_body),
        )
    }

    fn render_social_with(
        &self,
        message: &SocialMessage,
        pictures: bool,
        picture_of: impl Fn(&str, &Value, &str) -> CommandResult<Option<String>>,
    ) -> CommandResult<Rendered> {
        self.with_body(message, picture_of, |body| {
            postrinch_render::social::render(body, options(message, pictures))
        })
    }

    /// `message`'s body as `render` takes it, its attachments' pictures
    /// from `picture_of`.
    fn with_body<T>(
        &self,
        message: &SocialMessage,
        picture_of: impl Fn(&str, &Value, &str) -> CommandResult<Option<String>>,
        render: impl FnOnce(&Body) -> T,
    ) -> CommandResult<T> {
        let account = self.check_social(&message.account)?;
        let Some(place) = self.store.social_place(&account.actor, &message.place)? else {
            return Err(CommandError::Invalid(format!(
                "{} knows no place {}.",
                account.actor, message.place
            )));
        };
        let object = &message.message;
        let listed = object.get("attachments").and_then(Value::as_array);
        let mut kept: Vec<(String, String, Option<String>, Option<String>)> = Vec::new();
        for attachment in listed.into_iter().flatten() {
            let Some(id) = str_at(attachment, "id") else {
                continue;
            };
            let mime = str_at(attachment, "mime").unwrap_or_default().to_owned();
            let picture = picture_of(&account.actor, attachment, &mime)?;
            let name = str_at(attachment, "filename").map(str::to_owned);
            kept.push((id.to_owned(), mime, name, picture));
        }
        let attachments: Vec<Attachment> = kept
            .iter()
            .map(|(id, mime, name, picture)| Attachment {
                id,
                mime,
                name: name.as_deref(),
                picture: picture.as_deref(),
            })
            .collect();
        let mentions: Option<Vec<String>> =
            object.get("mentions").and_then(Value::as_array).map(|m| {
                m.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            });
        // Whom a bare @handle names: the channel's provider, or in a
        // conversation (held on both sides) the author's own.
        let domain = match place.kind {
            PlaceKind::Channel => {
                uri_domain(&place.id).unwrap_or_else(|| actor_domain(&account.actor))
            }
            PlaceKind::Conversation => actor_domain(&message.author),
        };
        let content = object.get("content").unwrap_or(&Value::Null);
        let body = Body {
            mime: str_at(content, "mime").unwrap_or("text/plain"),
            text: str_at(content, "text").unwrap_or_default(),
            attachments: &attachments,
            mentions: mentions.as_deref(),
            domain: &domain,
        };
        Ok(render(&body))
    }

    /// Where an attachment's picture can be loaded from: a `data:` URL of
    /// the copy fetched into the blob store, or else its own address. `None`
    /// for what is not a picture.
    fn picture(
        &self,
        actor: &str,
        attachment: &Value,
        mime: &str,
    ) -> CommandResult<Option<String>> {
        if !mime.starts_with("image/") {
            return Ok(None);
        }
        let Some(url) = str_at(attachment, "url") else {
            return Ok(None);
        };
        let key = social_account_key(actor);
        let fetched = self
            .store
            .social_media_at(url)?
            .into_iter()
            .filter(|m| social_account_key(&m.account) == key)
            .find_map(|m| m.blob.map(|blob| (blob, m.mime)));
        if let Some((blob, kept_mime)) = fetched
            && let Some(bytes) = self.store.cached_social_media_bytes(&blob)?
        {
            let mime = kept_mime.as_deref().unwrap_or(mime);
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            return Ok(Some(format!("data:{mime};base64,{data}")));
        }
        Ok(Some(url.to_owned()))
    }
}

/// How `message`'s body is shown: its line breaks kept in chat.
fn options(message: &SocialMessage, pictures: bool) -> Options {
    Options {
        pictures,
        line_breaks: message.kind == "message",
    }
}
