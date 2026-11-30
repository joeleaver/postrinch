//! Uploads from a composer's tray (docs/ofscp.md "Writing"): the message
//! being written is kept as a draft once a file joins, and each file goes
//! up at once, so Send waits only for those still going. Taking a file out
//! stops its upload. A draft left behind when the app closed comes back,
//! with its uploads, when its place is written for again.

use std::thread;
use std::time::Duration;

use postrinch_commands::Commands;
use postrinch_social::{DraftFileUpload, DraftUploadState};
use postrinch_store::{ContentKind, DraftMedia, PlaceRef, SocialDraft, social_account_key};
use rinch::file::LocalFile;
use rinch::prelude::*;

use crate::social_accounts::on_engine;
use crate::social_compose::{
    Composer, THUMB_MAX, TrayItem, TrayKind, data_url, draft_of, uploaded_item,
};
use crate::social_edit::same_place;
use crate::social_upload_heard::{TileUpload, hear, tile_upload, uploading};

/// How long after the last key the draft's text is saved.
const SAVE_AFTER: Duration = Duration::from_millis(500);

/// Where a message being written goes.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteTo {
    pub place: PlaceRef,
    /// The message a thread's composer answers.
    pub reply_to: Option<String>,
}

/// The draft a message being written is kept as: its id, the post's client
/// id once sent, and where it goes.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftAt {
    pub id: String,
    pub to: WriteTo,
}

impl Composer {
    /// Which of the tray's files is going up, of how many.
    pub fn uploading(self) -> Option<(usize, usize)> {
        let draft = self.draft.get()?;
        let tray = self.tray.get();
        self.uploads
            .with(|heard| uploading(heard, &draft.id, &tray))
    }

    /// How a tile's file stands.
    pub fn tile_upload(self, media: &DraftMedia) -> TileUpload {
        match self.draft.get() {
            Some(draft) => self
                .uploads
                .with(|heard| tile_upload(heard, &draft.id, media)),
            None => TileUpload::Quiet,
        }
    }

    /// The text changed: kept, and saved soon when it is a draft's.
    pub fn typed(self, text: String) {
        self.text.set(text);
        if self.draft.with(Option::is_none) || self.editing.with(Option::is_some) {
            return;
        }
        let n = self.keys.get() + 1;
        self.keys.set(n);
        let timer = thread::Builder::new()
            .name("social-draft-save".into())
            .spawn(move || {
                thread::sleep(SAVE_AFTER);
                rinch::run_on_main_thread(move || {
                    if self.keys.get() == n && self.draft.with(Option::is_some) {
                        self.keep_draft(&self.key.get());
                    }
                });
            });
        if let Err(e) = timer {
            // Saved when the place is left or the tray changes instead.
            tracing::warn!("cannot time saving a draft: {e}");
        }
    }

    /// Save what is written for `key` as its draft, if it is one; with
    /// nothing left in it, the draft goes.
    pub fn keep_draft(self, key: &str) {
        let held = self.held_for(key);
        let Some(draft) = held.draft.as_ref() else {
            return;
        };
        if held.editing.is_some() {
            return;
        }
        if held.is_empty() {
            self.set_draft(key, None);
            self.discard(draft);
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let saved = commands.save_social_draft(&draft_of(
            &draft.id,
            &draft.to.place,
            draft.to.reply_to.as_deref(),
            ContentKind::Chat,
            &held.text,
            held.tray.into_iter().map(|i| i.media).collect(),
        ));
        if let Err(e) = saved {
            self.error.set(Some(e.to_string()));
        }
    }

    /// A file joined what is written for `key`, to go to `to`: keep it as
    /// a draft and upload the file. One joining a message being edited
    /// uploads when that is saved.
    pub(crate) fn joined(self, key: &str, to: Option<WriteTo>, media: &DraftMedia) {
        let held = self.held_for(key);
        if held.editing.is_some() {
            return;
        }
        if held.draft.is_none() {
            let (Some(to), Some(commands)) = (to, crate::actions::commands()) else {
                return;
            };
            match self.start_draft(&commands, &to) {
                Ok(draft) => self.set_draft(key, Some(draft)),
                Err(e) => {
                    self.error.set(Some(e));
                    return;
                }
            }
        }
        self.keep_draft(key);
        self.upload(key, media);
    }

    /// A new draft to go to `to`.
    pub fn start_draft(self, commands: &Commands, to: &WriteTo) -> Result<DraftAt, String> {
        commands
            .start_social_draft(
                &to.place.account,
                Some(&to.place.id),
                to.reply_to.as_deref(),
                ContentKind::Chat,
            )
            .map(|draft| DraftAt {
                id: draft.id,
                to: to.clone(),
            })
            .map_err(|e| e.to_string())
    }

    /// Upload `media` for what is written for `key`. With sync off it goes
    /// up once sent.
    fn upload(self, key: &str, media: &DraftMedia) {
        let Some(draft) = self.held_for(key).draft else {
            return;
        };
        if matches!(media, DraftMedia::Uploaded { .. }) {
            return;
        }
        let account = social_account_key(&draft.to.place.account);
        let known = DraftFileUpload {
            account: account.clone(),
            draft: draft.id.clone(),
            media: media.clone(),
            state: DraftUploadState::Uploading { sent: 0, total: 0 },
        };
        let (uploads, mut failed) = (self.uploads, known.clone());
        let (id, file) = (draft.id.clone(), media.clone());
        let started = on_engine(
            move |social| async move {
                social
                    .upload_draft_media(&account, &id, &file)
                    .await
                    .map_err(|e| e.to_string())?;
                // One up already tells nothing.
                social
                    .draft_uploads(&account, &id)
                    .map_err(|e| e.to_string())
            },
            move |answer: Result<Result<Vec<DraftFileUpload>, String>, String>| match answer
                .and_then(|a| a)
            {
                Ok(told) => uploads.update(|heard| told.into_iter().for_each(|t| hear(heard, t))),
                Err(error) => {
                    failed.state = DraftUploadState::Failed {
                        error,
                        refused: false,
                    };
                    uploads.update(|heard| hear(heard, failed));
                }
            },
        );
        if started {
            self.uploads.update(|heard| {
                heard.retain(|u| !(u.draft == known.draft && u.media == known.media));
                heard.push(known);
            });
        }
    }

    /// ✕ took `media` out of what is written for `key`: save it so, and
    /// stop the upload, unless the file is in the tray twice.
    pub(crate) fn taken_out(self, key: &str, media: &DraftMedia) {
        let held = self.held_for(key);
        let Some(draft) = held.draft.clone() else {
            return;
        };
        if held.has(media) || held.editing.is_some() {
            return;
        }
        // With nothing left in it the draft goes, and its uploads too.
        self.keep_draft(key);
        self.forget(|u| u.draft == draft.id && u.media == *media);
        if held.is_empty() {
            return;
        }
        let (key, file) = (key.to_owned(), media.clone());
        let (account, media) = (draft.to.place.account, media.clone());
        on_engine(
            move |social| async move {
                social
                    .cancel_draft_upload(&account, &draft.id, &media)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |answer: Result<Result<bool, String>, String>| {
                if let Err(error) = answer.and_then(|a| a) {
                    tracing::warn!(error, "an upload could not be stopped");
                }
                // Added again meanwhile: that upload may have been stopped.
                if self.held_for(&key).has(&file) {
                    self.upload(&key, &file);
                }
            },
        );
    }

    /// Remove `draft`, stopping its uploads.
    fn discard(self, draft: &DraftAt) {
        self.forget(|u| u.draft == draft.id);
        if let Some(commands) = crate::actions::commands()
            && let Err(e) = commands.remove_social_draft(&draft.id)
        {
            self.error.set(Some(e.to_string()));
        }
        self.stop_uploads(draft);
    }

    /// Stop every upload of `draft`.
    fn stop_uploads(self, draft: &DraftAt) {
        let (account, id) = (draft.to.place.account.clone(), draft.id.clone());
        on_engine(
            move |social| async move {
                social
                    .cancel_draft_uploads(&account, &id)
                    .await
                    .map_err(|e| e.to_string())
            },
            |answer: Result<Result<(), String>, String>| {
                if let Err(error) = answer.and_then(|a| a) {
                    tracing::warn!(error, "a draft's uploads could not be stopped");
                }
            },
        );
    }

    /// What the uploads `which` names came to is no longer shown.
    pub fn forget(self, which: impl Fn(&DraftFileUpload) -> bool) {
        self.uploads.update(|heard| heard.retain(|u| !which(u)));
    }

    /// "Posting to ▾" chose another place: the draft goes there, and its
    /// files are uploaded for it.
    pub fn move_to(self, place: &PlaceRef) {
        let Some(draft) = self.draft.get() else {
            return;
        };
        if same_place(&draft.to.place, place) || self.editing.with(Option::is_some) {
            return;
        }
        if !draft.to.place.account.eq_ignore_ascii_case(&place.account) {
            self.stop_uploads(&draft);
        }
        let key = self.key.get();
        self.set_draft(
            &key,
            Some(DraftAt {
                id: draft.id,
                to: WriteTo {
                    place: place.clone(),
                    reply_to: draft.to.reply_to,
                },
            }),
        );
        self.keep_draft(&key);
        for media in self.attachments() {
            self.upload(&key, &media);
        }
    }

    /// Nothing is being written to `to` here: a draft kept for it, left
    /// when the app last closed, comes back, and its files not up yet go
    /// up. Asked once for each place.
    pub fn resume(self, to: &WriteTo) {
        let key = self.key.get();
        if !self.held().is_empty() || self.editing.with(Option::is_some) {
            return;
        }
        let at = (key.clone(), to.clone());
        if self.resumed.with(|r| r.contains(&at)) {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        self.resumed.update(|r| r.push(at));
        let draft = match commands.social_drafts() {
            Ok(drafts) => drafts
                .into_iter()
                .find(|d| goes_to(d, to) && !self.writing(&d.id)),
            Err(e) => {
                self.error.set(Some(e.to_string()));
                return;
            }
        };
        let Some(draft) = draft else {
            return;
        };
        let media = draft.attachments.clone();
        let tray = draft
            .attachments
            .into_iter()
            .map(|m| self.numbered(item_of(m)))
            .collect();
        batch(|| {
            self.text.set(draft.body);
            self.tray.set(tray);
            self.draft.set(Some(DraftAt {
                id: draft.id,
                to: to.clone(),
            }));
        });
        for media in &media {
            self.draw(&commands, &key, media);
            self.upload(&key, media);
        }
    }

    /// Draw a picture of a draft that came back.
    fn draw(self, commands: &Commands, key: &str, media: &DraftMedia) {
        let mime = media.mime();
        if TrayKind::of_mime(&mime) != TrayKind::Picture {
            return;
        }
        let (key, of) = (key.to_owned(), media.clone());
        let show = move |bytes: Vec<u8>| {
            if bytes.len() as u64 > THUMB_MAX {
                return;
            }
            self.with_tray(&key, |tray| {
                for item in tray.iter_mut().filter(|i| i.media == of) {
                    item.size = Some(bytes.len() as u64);
                    item.thumb = Some(data_url(&mime, &bytes));
                }
            });
        };
        match media {
            DraftMedia::File { path, .. } => {
                // One gone since says so when it is uploaded.
                if let Ok(file) = LocalFile::from_path(path)
                    && file.size() <= THUMB_MAX
                {
                    file.read(move |bytes| {
                        if let Ok(bytes) = bytes {
                            show(bytes);
                        }
                    });
                }
            }
            DraftMedia::Kept { .. } => match commands.social_kept_bytes(media) {
                Ok(Some(bytes)) => show(bytes),
                Ok(None) => {}
                Err(e) => self.error.set(Some(e.to_string())),
            },
            DraftMedia::Uploaded { .. } => {}
        }
    }
}

/// Whether `draft` is a chat message to go to `to`.
fn goes_to(draft: &SocialDraft, to: &WriteTo) -> bool {
    draft.kind == ContentKind::Chat
        && draft.place.as_deref() == Some(to.place.id.as_str())
        && draft.account.eq_ignore_ascii_case(&to.place.account)
        && draft.reply_to == to.reply_to
}

/// A draft's file as the tray shows it, before a picture is drawn.
fn item_of(media: DraftMedia) -> TrayItem {
    if let DraftMedia::Uploaded { attachment } = media {
        return uploaded_item(attachment);
    }
    let size = match &media {
        DraftMedia::File { path, .. } => std::fs::metadata(path).ok().map(|m| m.len()),
        _ => None,
    };
    TrayItem {
        n: 0,
        kind: TrayKind::of_mime(&media.mime()),
        name: media.file_name().unwrap_or_else(|| "Attachment".into()),
        size,
        thumb: None,
        media,
    }
}

#[cfg(test)]
#[path = "social_compose_upload_tests.rs"]
mod tests;
