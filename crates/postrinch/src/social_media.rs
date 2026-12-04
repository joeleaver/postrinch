//! The pictures and files a message carries, as its place shows them
//! (docs/ofscp.md, "Media"; design/mockups/ofscp-social.html and
//! ofscp-media.html). All of it is the sender's word: a name is made plain
//! before it is shown or written, a type only picks between a picture's
//! box and a file's card, and nothing is opened by it.

use jiff::Timestamp;
use postrinch_commands::{SocialItem, is_program, received_name, size_text};
use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::wire::{Attachment, Thumbnail};
use postrinch_social::MediaRef;
use postrinch_store::{DraftMedia, SocialMessage, social_account_key};

/// The types the window draws.
const PICTURES: [&str; 5] = [
    "image/png",
    "image/jpeg",
    "image/jpg",
    "image/gif",
    "image/webp",
];

/// What a file is shown as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Video,
    File,
    /// Only saved, never opened.
    Program,
}

/// Where its bytes are.
#[derive(Debug, Clone, PartialEq)]
pub enum From {
    /// With a provider, or the cache.
    Posted(Box<Posted>),
    /// On this computer, still to be uploaded by the change `client_id`.
    Draft {
        media: DraftMedia,
        client_id: String,
    },
}

/// A file a message carries, at the provider its author uploaded it to.
#[derive(Debug, Clone, PartialEq)]
pub struct Posted {
    pub media: MediaRef,
    /// The message: read again when the file's address is no longer good.
    pub place: String,
    pub message: String,
    pub created: i64,
    /// When the address stops being good, in milliseconds since the epoch.
    pub expires: Option<i64>,
}

/// One picture or file of a message.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// The account's actor, lower-cased.
    pub account: String,
    /// Which file this is, wherever the account sees it.
    pub key: String,
    pub name: String,
    pub size: Option<u64>,
    pub kind: Kind,
    pub from: From,
    /// A video's poster: the picture its message gives as its thumbnail.
    pub poster: Option<Box<Media>>,
}

impl Media {
    pub fn posted(&self) -> Option<&Posted> {
        match &self.from {
            From::Posted(posted) => Some(posted),
            From::Draft { .. } => None,
        }
    }

    /// Its extension as a card's mark says it: "PDF".
    pub fn mark(&self) -> String {
        match self.name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && (1..=4).contains(&ext.chars().count()) => {
                ext.to_uppercase()
            }
            _ => "FILE".into(),
        }
    }

    /// What a card says under the name: its size, and what it is when that
    /// changes what can be done with it.
    pub fn about(&self) -> String {
        let size = self.size.map(size_text);
        let what = match self.kind {
            Kind::Program => Some("a program, so it can only be saved"),
            Kind::Video => Some("video"),
            Kind::Picture | Kind::File => None,
        };
        size.iter()
            .map(String::as_str)
            .chain(what)
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }

    /// Its name and size: "stage.jpg · 840 KB".
    pub fn line(&self) -> String {
        match self.size {
            Some(size) => format!("{} \u{b7} {}", self.name, size_text(size)),
            None => self.name.clone(),
        }
    }
}

/// What `item` carries, in the sender's order: the files its provider
/// has, then those still to be uploaded.
pub fn media_of(item: &SocialItem) -> Vec<Media> {
    let m = &item.message;
    if m.deleted {
        return Vec::new();
    }
    let listed = m.message.get("attachments").and_then(|a| a.as_array());
    let mut out: Vec<Media> = listed
        .into_iter()
        .flatten()
        .filter_map(|a| serde_json::from_value::<Attachment>(a.clone()).ok())
        .filter_map(|a| posted(m, &a))
        .collect();
    if let Some(pending) = &item.pending
        && let Some(content) = &pending.content
    {
        let drafts = content.attachments.iter();
        out.extend(drafts.filter_map(|d| draft(&m.account, &pending.client_id, d)));
    }
    out
}

pub(crate) fn posted(m: &SocialMessage, a: &Attachment) -> Option<Media> {
    let author = Actor::canonicalize(&m.author).ok()?;
    let issuer = author.domain().to_string();
    let account = social_account_key(&m.account);
    let kind = kind(&a.mime, a.filename.as_deref());
    let poster = a
        .thumbnail
        .as_ref()
        .filter(|_| kind == Kind::Video)
        .and_then(|t| poster(m, &author, &account, t))
        .map(Box::new);
    Some(Media {
        key: posted_key(&account, m, &issuer, a.id.as_str(), a.hash.as_deref()),
        kind,
        name: name(a.filename.as_deref(), &a.mime),
        size: Some(a.size),
        from: From::Posted(Box::new(Posted {
            media: MediaRef::attachment(&author, a),
            place: m.place.clone(),
            message: m.id.clone(),
            created: m.created,
            expires: a.expires_at.map(Timestamp::as_millisecond),
        })),
        account,
        poster,
    })
}

/// A video's thumbnail `t`, as the picture shown until it plays; `None`
/// when it is not a picture the window draws.
fn poster(m: &SocialMessage, author: &Actor, account: &str, t: &Thumbnail) -> Option<Media> {
    let mime = t.mime.split(';').next().unwrap_or_default().trim();
    let mime = mime.to_ascii_lowercase();
    if !PICTURES.contains(&mime.as_str()) {
        return None;
    }
    Some(Media {
        account: account.to_owned(),
        key: posted_key(
            account,
            m,
            &author.domain().to_string(),
            t.id.as_str(),
            t.hash.as_deref(),
        ),
        name: name(None, &mime),
        size: Some(t.size),
        kind: Kind::Picture,
        from: From::Posted(Box::new(Posted {
            media: MediaRef::thumbnail(author, t),
            place: m.place.clone(),
            message: m.id.clone(),
            created: m.created,
            expires: t.expires_at.map(Timestamp::as_millisecond),
        })),
        poster: None,
    })
}

/// The [`Media::key`] of the file `issuer` knows as `id`, which message
/// `m` carries. Its provider's word alone is not what says it is the same
/// file as another: its `hash` is, and without one it is only the same as
/// what the same message carries under that id.
fn posted_key(
    account: &str,
    m: &SocialMessage,
    issuer: &str,
    id: &str,
    hash: Option<&str>,
) -> String {
    match hash {
        Some(hash) => format!("{account}|{issuer}|{id}|{hash}"),
        None => format!("{account}|{issuer}|{id}|@{}\u{1f}{}", m.place, m.id),
    }
}

pub(crate) fn draft(account: &str, client_id: &str, media: &DraftMedia) -> Option<Media> {
    let (file, mime) = match media {
        // Among the message's own already.
        DraftMedia::Uploaded { .. } => return None,
        DraftMedia::File { path, mime } => {
            let file = path.file_name()?.to_string_lossy().into_owned();
            (file, mime)
        }
        DraftMedia::Kept { name, mime, .. } => (name.clone(), mime),
    };
    let mime = mime.as_deref().unwrap_or_default();
    let account = social_account_key(account);
    Some(Media {
        key: draft_key(&account, client_id, media),
        account,
        name: name(Some(&file), mime),
        size: None,
        kind: kind(mime, Some(&file)),
        from: From::Draft {
            media: media.clone(),
            client_id: client_id.to_owned(),
        },
        poster: None,
    })
}

/// The [`Media::key`] of a file the change `client_id` of `account`
/// uploads.
pub fn draft_key(account: &str, client_id: &str, media: &DraftMedia) -> String {
    let at = match media {
        DraftMedia::File { path, .. } => path.to_string_lossy().into_owned(),
        DraftMedia::Kept { blob, .. } => blob.clone(),
        DraftMedia::Uploaded { .. } => String::new(),
    };
    format!("{}{at}", draft_keys(account, client_id))
}

/// What the keys of the files that change uploads begin with.
pub fn draft_keys(account: &str, client_id: &str) -> String {
    format!("{}|draft|{client_id}|", social_account_key(account))
}

/// What a file that says it is `mime` and is named `name` is shown as.
fn kind(mime: &str, name: Option<&str>) -> Kind {
    let mime = mime.split(';').next().unwrap_or(mime).trim();
    let mime = mime.to_ascii_lowercase();
    let name = name.map(received_name).unwrap_or_default();
    // What has no extension the system tells by looking into it.
    let plain = name
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && !ext.is_empty());
    // A picture is drawn from what its bytes are found to be, whatever its
    // name; but it may be saved, under a name that says what opens it.
    if PICTURES.contains(&mime.as_str()) && !is_program(&name, &mime) {
        Kind::Picture
    } else if is_program(&name, &mime) || !plain {
        Kind::Program
    } else if mime.starts_with("video/") {
        Kind::Video
    } else {
        Kind::File
    }
}

/// The name a file is shown, saved and opened under.
fn name(name: Option<&str>, mime: &str) -> String {
    match name {
        Some(name) => received_name(name),
        None => match mime.split_once('/') {
            Some(("image", "png")) => "picture.png".into(),
            Some(("image", "jpeg" | "jpg")) => "picture.jpg".into(),
            Some(("image", "gif")) => "picture.gif".into(),
            Some(("image", "webp")) => "picture.webp".into(),
            _ => "attachment".into(),
        },
    }
}

#[cfg(test)]
#[path = "social_media_tests.rs"]
mod tests;
