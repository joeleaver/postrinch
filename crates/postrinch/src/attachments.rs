//! A message's attachments in the window, after the attachments mockup:
//! opened in the app the system has for them, saved where the person says,
//! and pictures shown small. A program or script is never opened from here,
//! only saved: mail from strangers carries them to be run.

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::{DynamicImage, ImageFormat};
use postrinch_commands::{Commands, Part, Thread, is_program, received_name};
use postrinch_model::{AttachmentInfo, Message, ProviderMessageId};

use crate::actions::commands;
use crate::notice_board::Attempt;
use crate::notice_object::{Object, Thing};
use crate::state::State;

/// Pictures larger than this show as an icon, not a thumbnail.
const MAX_THUMBNAIL: u64 = 8 * 1024 * 1024;

/// The key of a message's attachment among the thumbnails.
pub fn key(message: &ProviderMessageId, index: usize) -> String {
    format!("{}#{index}", message.0)
}

/// Whether the window can draw a picture of this type.
pub fn is_picture(info: &AttachmentInfo) -> bool {
    matches!(
        info.mime_type.as_str(),
        "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp"
    )
}

/// The box a thumbnail is drawn in (`.attachment-picture` in
/// ui/attachment_cards.rs: 216 by 92), for a screen of twice the pixels.
const THUMBNAIL_BOX: (u32, u32) = (432, 184);

/// The thread's attached pictures drawn small, as `data:` URLs, by [`key`].
/// Run on the loader thread, as decoding them takes a moment.
pub fn thumbnails(commands: &Commands, thread: &Thread) -> HashMap<String, String> {
    let account = &thread.summary.account;
    let mut out = HashMap::new();
    for message in thread.messages.iter().filter(|m| m.downloaded) {
        for (index, info) in message.attachments.iter().enumerate() {
            if info.inline || !is_picture(info) || info.size > MAX_THUMBNAIL {
                continue;
            }
            if let Ok(Some(part)) = commands.attachment(account, &message.id, index)
                && let Some(url) = thumbnail(&part.bytes)
            {
                out.insert(key(&message.id, index), url);
            }
        }
    }
    out
}

/// An attached picture as its card shows it: made to fit the card's box
/// and given as a PNG `data:` URL. The window decodes what it is given and
/// keeps those pixels while the card shows, so the whole picture is never
/// handed over: a phone's 4032 by 3024 photo is 46.5 MiB of pixels, its
/// thumbnail at most 0.3 MiB. `None` for bytes that are no picture the window draws.
fn thumbnail(bytes: &[u8]) -> Option<String> {
    let pixels = crate::social_media_decode::fitted(bytes, THUMBNAIL_BOX)?;
    let mut png = Cursor::new(Vec::new());
    DynamicImage::from(pixels)
        .write_to(&mut png, ImageFormat::Png)
        .ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(png.into_inner())
    ))
}

/// The name an attachment is saved under.
pub fn name_of(info: &AttachmentInfo) -> String {
    received_name(info.filename.as_deref().unwrap_or("attachment"))
}

/// Saving an attachment, alone or with a message's others: what its
/// notices are about.
const SAVE: &str = "save an attachment";

impl State {
    fn attachment_part(
        self,
        commands: &Commands,
        message: &Message,
        index: usize,
    ) -> Result<Part, String> {
        commands
            .attachment(&message.account, &message.id, index)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "That attachment is not on this computer yet.".to_owned())
    }

    /// The person starts `action` on one of `message`'s attachments.
    fn start_on(self, action: &'static str, message: &Message, index: usize) -> Attempt {
        let object = format!("{} {} {index}", message.account, message.id.0);
        self.error.start(
            action,
            Object::new(object).of(Thing::account(&message.account)),
        )
    }

    /// Open a message's attachment in the system's app for it, from a copy
    /// in Postrinch's cache ([`postrinch_commands::Opened`]). Programs are saved instead.
    pub fn open_attachment(self, message: &Message, index: usize) {
        let Some(info) = message.attachments.get(index) else {
            return;
        };
        let name = name_of(info);
        if is_program(&name, &info.mime_type) {
            self.save_attachment(message, index);
            return;
        }
        let Some(commands) = commands() else {
            return;
        };
        let attempt = self.start_on("open an attachment", message, index);
        let part = match self.attachment_part(&commands, message, index) {
            Ok(part) => part,
            Err(e) => return attempt.failed(e),
        };
        let opened = commands
            .opened()
            .and_then(|o| o.keep(&message.account, &message.id, &name, &part.bytes))
            .and_then(open::that_detached);
        attempt.ended(opened.map_err(|e| format!("{name} would not open: {e}")));
    }

    /// Save a message's attachment where the person picks.
    pub fn save_attachment(self, message: &Message, index: usize) {
        let Some(info) = message.attachments.get(index) else {
            return;
        };
        let name = name_of(info);
        let Some(path) = rinch::dialogs::save_file().set_file_name(&name).save() else {
            return;
        };
        let Some(commands) = commands() else {
            return;
        };
        let attempt = self.start_on(SAVE, message, index);
        let part = self.attachment_part(&commands, message, index);
        attempt.ended(part.and_then(|part| {
            fs::write(&path, &part.bytes).map_err(|e| format!("{name} was not saved: {e}"))
        }));
    }

    /// Save every file a message carries into a folder the person picks,
    /// next to what is there rather than over it.
    pub fn save_attachments(self, message: &Message) {
        let Some(folder) = rinch::dialogs::pick_folder().pick() else {
            return;
        };
        let Some(commands) = commands() else {
            return;
        };
        for (index, info) in message.attachments.iter().enumerate() {
            if !info.is_file() {
                continue;
            }
            let attempt = self.start_on(SAVE, message, index);
            let part = self.attachment_part(&commands, message, index);
            let saved = part.and_then(|part| {
                let path = free_path(&folder, &name_of(info));
                fs::write(&path, &part.bytes)
                    .map_err(|e| format!("{} was not saved: {e}", name_of(info)))
            });
            if attempt.ended(saved).is_none() {
                return;
            }
        }
    }
}

/// `name` in `folder`, numbered (`a (2).pdf`) when that is taken.
fn free_path(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| folder.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("some number is free")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_next_to_a_file_numbers_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(free_path(dir.path(), "a.pdf"), dir.path().join("a.pdf"));
        fs::write(dir.path().join("a.pdf"), b"x").unwrap();
        assert_eq!(free_path(dir.path(), "a.pdf"), dir.path().join("a (2).pdf"));
        fs::write(dir.path().join("notes"), b"x").unwrap();
        assert_eq!(free_path(dir.path(), "notes"), dir.path().join("notes (2)"));
    }

    #[test]
    fn a_thumbnail_is_the_picture_made_to_fit_its_card() {
        let photo = image::RgbImage::from_pixel(1600, 1200, image::Rgb([30, 90, 160]));
        let mut jpeg = Cursor::new(Vec::new());
        DynamicImage::from(photo)
            .write_to(&mut jpeg, ImageFormat::Jpeg)
            .unwrap();
        let url = thumbnail(&jpeg.into_inner()).unwrap();
        let png = url.strip_prefix("data:image/png;base64,").unwrap();
        let drawn = image::load_from_memory(&STANDARD.decode(png).unwrap()).unwrap();
        // 4:3 in a box 432 by 184: as tall as the box.
        assert_eq!((drawn.width(), drawn.height()), (245, 184));
        assert!(thumbnail(b"%PDF-1.7 not a picture").is_none());
    }
}
