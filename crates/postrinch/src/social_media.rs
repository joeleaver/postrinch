//! The pictures and files a message carries, as its place shows them
//! (docs/ofscp.md, "Media"; design/mockups/ofscp-social.html and
//! ofscp-media.html). All of it is the sender's word: a name is made plain
//! before it is shown or written, a type only picks between a picture's
//! box and a file's card, and nothing is opened by it.

use jiff::Timestamp;
use postrinch_commands::{SocialItem, is_program, received_name, size_text};
use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::wire::Attachment;
use postrinch_social::MediaRef;
use postrinch_store::{DraftMedia, social_account_key};

use crate::social_stream_shown::is_mine;

/// The largest picture shown without the person asking for it.
pub const UNASKED: u64 = 10 * 1024 * 1024;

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
    /// Whom loading it tells that it was looked at, when that is another
    /// provider than the one the message is from anyway (§5.3).
    pub tells: Option<String>,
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
        .filter_map(|a| posted(item, &a))
        .collect();
    if let Some(pending) = &item.pending
        && let Some(content) = &pending.content
    {
        let drafts = content.attachments.iter();
        out.extend(drafts.filter_map(|d| draft(&m.account, &pending.client_id, d)));
    }
    out
}

fn posted(item: &SocialItem, a: &Attachment) -> Option<Media> {
    let m = &item.message;
    let author = Actor::canonicalize(&m.author).ok()?;
    let issuer = author.domain().to_string();
    let holder = holder(&m.place).unwrap_or_else(|| domain(&m.account));
    let local = is_mine(m) || issuer == holder;
    let account = social_account_key(&m.account);
    Some(Media {
        key: format!("{account}|{issuer}|{}", a.id),
        account,
        kind: kind(&a.mime, a.filename.as_deref()),
        name: name(a.filename.as_deref(), &a.mime),
        size: Some(a.size),
        from: From::Posted(Box::new(Posted {
            media: MediaRef::attachment(&author, a),
            place: m.place.clone(),
            message: m.id.clone(),
            created: m.created,
            expires: a.expires_at.map(Timestamp::as_millisecond),
            tells: (!local).then_some(issuer),
        })),
    })
}

fn draft(account: &str, client_id: &str, media: &DraftMedia) -> Option<Media> {
    let (file, mime, at) = match media {
        // Among the message's own already.
        DraftMedia::Uploaded { .. } => return None,
        DraftMedia::File { path, mime } => {
            let file = path.file_name()?.to_string_lossy().into_owned();
            (file, mime, path.to_string_lossy().into_owned())
        }
        DraftMedia::Kept { blob, name, mime } => (name.clone(), mime, blob.clone()),
    };
    let mime = mime.as_deref().unwrap_or_default();
    let account = social_account_key(account);
    Some(Media {
        key: format!("{account}|draft|{at}"),
        account,
        name: name(Some(&file), mime),
        size: None,
        kind: kind(mime, Some(&file)),
        from: From::Draft {
            media: media.clone(),
            client_id: client_id.to_owned(),
        },
    })
}

/// The provider holding `place`'s messages; `None` for a private
/// conversation, whose messages each side's own provider holds.
fn holder(place: &str) -> Option<String> {
    let rest = place.strip_prefix("https://")?;
    Some(rest.split('/').next().unwrap_or(rest).to_ascii_lowercase())
}

fn domain(actor: &str) -> String {
    let domain = actor.rsplit_once('@').map_or(actor, |(_, domain)| domain);
    domain.to_ascii_lowercase()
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
