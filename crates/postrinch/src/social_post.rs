//! An article or memo as its reader shows it (docs/ofscp.md "Reading", the
//! Social mockup's "Articles, list and reader", OFSCP §5.3): what kind it
//! is and where, its cover, title, author, when, how long it takes to
//! read, its tags, its body with the attachments it shows in place, and
//! after the body the attachments it doesn't place. Pure, so it is tested
//! without a window (social_post_tests.rs).
//!
//! A post sent and a draft being previewed are shown alike: a draft is
//! made the message it will be first (social_post_draft.rs), so Preview is
//! what readers will see.

use postrinch_commands::SocialItem;
use postrinch_model::name_for_window;
use postrinch_ofscp::ofscp_core::wire::Attachment;
use postrinch_render::social::{Piece, Post, minutes_to_read};
use serde_json::Value;

use crate::social_media::Media;

/// What kind of post it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostKind {
    Article,
    Memo,
}

impl PostKind {
    /// From a message's `type`; `None` for what is not a post.
    pub fn of(kind: &str) -> Option<Self> {
        match kind {
            "article" => Some(Self::Article),
            "memo" => Some(Self::Memo),
            _ => None,
        }
    }

    /// "Article", as the kind line says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Article => "Article",
            Self::Memo => "Memo",
        }
    }
}

/// A piece of a post's body.
#[derive(Debug, Clone, PartialEq)]
pub enum PostPiece {
    /// HTML, cleaned (postrinch-render's social `render_post`).
    Html(String),
    /// One of its attachments, in a box of its own, with the caption the
    /// body gave it.
    Media { media: Box<Media>, caption: String },
}

/// A post as its reader shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownPost {
    pub kind: PostKind,
    /// Where it is: "Synth Makers › ▤ blog".
    pub place: String,
    /// Its author's actor.
    pub author: String,
    /// When it was written; `None` for a draft.
    pub created: Option<i64>,
    /// An article's title: its own, or its body's leading heading (§5.3).
    pub title: Option<String>,
    /// An article's `summary`, for its row in a stream.
    pub summary: Option<String>,
    /// An article's tags, without `#`.
    pub tags: Vec<String>,
    /// An article's cover picture.
    pub cover: Option<Media>,
    pub body: Vec<PostPiece>,
    /// What the body doesn't place, the cover apart, in order (§5.3).
    pub after: Vec<Media>,
    /// Every file it carries, by the id its body names it with: what a
    /// link to one in the body opens.
    pub files: Vec<(String, Media)>,
    /// "N min read".
    pub minutes: usize,
}

impl ShownPost {
    /// `item` as its reader shows it, from its body rendered as `post`
    /// (`Commands::render_social_post`), in the place called `place`, its
    /// files by id as `media` gives them ([`media_by_id`]). `None` for
    /// what is not a post, and for one deleted.
    pub fn of(
        item: &SocialItem,
        post: Post,
        place: String,
        media: &[(String, Media)],
    ) -> Option<Self> {
        let m = &item.message;
        let kind = PostKind::of(&m.kind).filter(|_| !m.deleted)?;
        let object = &m.message;
        let article = kind == PostKind::Article;
        let field = |name: &str| {
            let text = object.get(name).and_then(Value::as_str)?.trim();
            (article && !text.is_empty()).then(|| name_for_window(text))
        };
        let title = field("title").or_else(|| post.title.as_deref().map(name_for_window));
        let cover_id = object
            .get("cover")
            .and_then(Value::as_str)
            .filter(|_| article);
        let find = |id: &str| media.iter().find(|(i, _)| i == id).map(|(_, m)| m);
        let body = post
            .pieces
            .into_iter()
            .map(|piece| match piece {
                Piece::Html(html) => PostPiece::Html(html),
                Piece::Attachment { id, caption } => match find(&id) {
                    Some(media) => PostPiece::Media {
                        media: Box::new(media.clone()),
                        caption: name_for_window(&caption),
                    },
                    None => PostPiece::Html(caption_html(&caption)),
                },
            })
            .collect();
        let after = media
            .iter()
            .filter(|(id, _)| Some(id.as_str()) != cover_id && !post.placed.contains(id))
            .map(|(_, m)| m.clone())
            .collect();
        Some(Self {
            kind,
            place,
            author: m.author.clone(),
            created: item.posted.then_some(m.created),
            title,
            summary: field("summary"),
            tags: if article { tags_of(object) } else { Vec::new() },
            cover: cover_id.and_then(find).cloned(),
            body,
            after,
            files: media.to_vec(),
            minutes: minutes_to_read(post.words),
        })
    }
}

/// What `item` carries, each by the id its body names it with, in the
/// order of its `attachments`: those its provider has, and those of a post
/// still being sent or written (`drafts`, social_post_draft.rs), which are
/// shown from this computer.
pub fn media_by_id(item: &SocialItem, drafts: &[(String, Media)]) -> Vec<(String, Media)> {
    let m = &item.message;
    let listed = m.message.get("attachments").and_then(Value::as_array);
    let mut out: Vec<(String, Media)> = Vec::new();
    for entry in listed.into_iter().flatten() {
        let Some(id) = entry.get("id").and_then(Value::as_str) else {
            continue;
        };
        if out.iter().any(|(seen, _)| seen == id) {
            continue;
        }
        let media = match drafts.iter().find(|(d, _)| d == id) {
            Some((_, media)) => Some(media.clone()),
            None => serde_json::from_value::<Attachment>(entry.clone())
                .ok()
                .and_then(|a| crate::social_media::posted(m, &a)),
        };
        if let Some(media) = media {
            out.push((id.to_owned(), media));
        }
    }
    out
}

/// An article's tags, as words: `#rust` is `rust`.
fn tags_of(object: &Value) -> Vec<String> {
    let listed = object.get("tags").and_then(Value::as_array);
    let mut tags: Vec<String> = Vec::new();
    for tag in listed.into_iter().flatten().filter_map(Value::as_str) {
        let tag = tag.trim().trim_start_matches('#').trim();
        if !tag.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            tags.push(tag.to_owned());
        }
    }
    tags.iter().map(|t| name_for_window(t)).collect()
}

/// The caption of an attachment that can't be shown, as a paragraph.
fn caption_html(caption: &str) -> String {
    let mut out = String::from("<p>");
    for c in caption.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out.push_str("</p>");
    out
}

impl ShownPost {
    /// Every picture it shows, in order: what full size steps through.
    pub fn pictures(&self) -> Vec<Media> {
        let body = self.body.iter().filter_map(|p| match p {
            PostPiece::Media { media, .. } => Some(&**media),
            PostPiece::Html(_) => None,
        });
        (self.cover.iter().chain(body).chain(&self.after))
            .filter(|m| m.kind == crate::social_media::Kind::Picture)
            .cloned()
            .collect()
    }

    /// The file a link in its body names, after `attachment:`.
    pub fn file(&self, id: &str) -> Option<&Media> {
        self.files.iter().find(|(i, _)| i == id).map(|(_, m)| m)
    }
}

#[cfg(test)]
#[path = "social_post_tests.rs"]
mod tests;
