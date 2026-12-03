//! The draft a message being written is kept as (docs/ofscp.md "Writing"):
//! saved as the person types once it has one, and back, with its uploads,
//! when its place is written for again after the app was closed.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use postrinch_commands::Commands;
use postrinch_store::{ContentKind, DraftMedia, SocialDraft};
use rinch::prelude::*;

use crate::off_window::off_window;
use crate::social_compose::{Composer, TrayItem, TrayKind, WriteTo, draft_of, uploaded_item};
use crate::social_compose_join::{drawn, look};

/// How long after the last key the draft's text is saved.
const SAVE_AFTER: Duration = Duration::from_millis(500);

impl Composer {
    /// The text changed: kept, and saved soon when it is a draft's. It is
    /// the person's own change, so a Send waiting for a file waits for them
    /// to press it again.
    pub fn typed(self, text: String) {
        if self.text.with(|t| *t == text) {
            return;
        }
        let message = self.message.get();
        batch(|| {
            let emptied = text.is_empty();
            self.text.set(text);
            // Text just pasted comes in late too, and was meant to go.
            if self.pasting.get() == 0 {
                self.send.set(false);
            }
            if emptied {
                self.unpin(message);
            } else if self.place.with(Option::is_none) {
                self.pin(message);
            }
        });
        if self.draft.with(Option::is_none) || self.editing.with(Option::is_some) {
            return;
        }
        save_soon(self.keys, move || self.keep_draft(message));
    }

    /// Save the message numbered `message` as its draft, if it is one;
    /// with nothing left in it, the draft goes.
    pub fn keep_draft(self, message: u64) {
        let Some(held) = self.held_of(message) else {
            return;
        };
        let (Some(id), Some(to)) = (&held.draft, &held.to) else {
            return;
        };
        if held.is_empty() {
            self.change(message, |h| {
                h.draft = None;
                h.to = None;
            });
            self.discard(id, &to.place.account);
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let saved = commands.save_social_draft(&draft_of(
            id,
            to,
            ContentKind::Chat,
            &held.text,
            held.tray.into_iter().map(|i| i.media).collect(),
        ));
        if let Err(e) = saved {
            self.say(message, crate::social_said::said_command(&e));
        }
    }

    /// The draft the message numbered `message` is kept as, started if it
    /// has none.
    pub(crate) fn start_draft(self, commands: &Commands, message: u64) -> Result<String, String> {
        let Some(held) = self.held_of(message) else {
            return Err("That message is no longer being written.".into());
        };
        if let Some(id) = held.draft {
            return Ok(id);
        }
        let Some(to) = held.to else {
            return Err("Choose where it goes first.".into());
        };
        let draft = commands
            .start_social_draft(
                &to.place.account,
                Some(&to.place.id),
                to.reply_to.as_deref(),
                ContentKind::Chat,
            )
            .map_err(|e| crate::social_said::said_command(&e))?;
        self.change(message, |h| h.draft = Some(draft.id.clone()));
        Ok(draft.id)
    }

    /// Nothing is being written to `to` here: a draft kept for it, left
    /// when the app last closed, comes back, and its files not up yet go
    /// up. Asked once for each place.
    pub fn resume(self, to: &WriteTo) {
        if !self.held().is_empty() {
            return;
        }
        let at = (self.key.get(), to.clone());
        if self.resumed.with(|r| r.contains(&at)) {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        self.resumed.update(|r| r.push(at));
        let message = self.message.get();
        let draft = match commands.social_drafts() {
            Ok(drafts) => drafts
                .into_iter()
                .find(|d| goes_to(d, to) && !self.writing(&d.id)),
            Err(e) => {
                self.say(message, crate::social_said::said_command(&e));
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
        self.change(message, |h| {
            h.text = draft.body;
            h.tray = tray;
            h.to = Some(to.clone());
            h.draft = Some(draft.id);
        });
        for media in &media {
            self.upload(message, media);
        }
        self.draw(&commands, message, media);
    }

    /// Show the sizes and pictures of the files of a draft that came back,
    /// looked at off the window's thread.
    fn draw(self, commands: &Commands, message: u64, media: Vec<DraftMedia>) {
        let commands = commands.clone();
        off_window(
            "social-draft-files",
            move || -> Vec<_> {
                media
                    .into_iter()
                    .map(|media| {
                        let seen = seen(&commands, &media);
                        (media, seen)
                    })
                    .collect()
            },
            self.when_here(move |seen| match seen {
                Ok(seen) => self.looked(message, seen),
                Err(error) => tracing::warn!(error, "a draft's files could not be looked at"),
            }),
        );
    }

    /// The files of the message numbered `message` were looked at: their
    /// sizes, and the pictures among them drawn.
    pub(crate) fn looked(self, message: u64, seen: Vec<(DraftMedia, Seen)>) {
        self.change(message, |h| {
            for (media, (size, thumb)) in seen {
                for item in h.tray.iter_mut().filter(|i| i.media == media) {
                    item.size = size.or(item.size);
                    item.thumb = thumb.clone().or(item.thumb.take());
                }
            }
        });
    }
}

/// Save soon: `save` runs on the window's thread once [`SAVE_AFTER`] has
/// passed with no later change counted in `keys`, which counts this one,
/// while what owns `keys` is still there.
pub(crate) fn save_soon(keys: Signal<u64>, save: impl FnOnce() + Send + 'static) {
    let n = keys.get() + 1;
    keys.set(n);
    let timer = thread::Builder::new()
        .name("social-draft-save".into())
        .spawn(move || {
            thread::sleep(SAVE_AFTER);
            rinch::run_on_main_thread(move || {
                if keys.is_alive() && keys.get() == n {
                    save();
                }
            });
        });
    if let Err(e) = timer {
        // Saved when what is written is left or its files change instead.
        tracing::warn!("cannot time saving a draft: {e}");
    }
}

/// A file's size, and how a picture is drawn.
pub(crate) type Seen = (Option<u64>, Option<Arc<str>>);

/// What there is to see of a draft's file. One gone since says so when it
/// is uploaded.
pub(crate) fn seen(commands: &Commands, media: &DraftMedia) -> Seen {
    match media {
        DraftMedia::File { path, .. } => look(path, &media.mime()),
        DraftMedia::Kept { .. } => match commands.social_kept_bytes(media) {
            Ok(Some(bytes)) => (Some(bytes.len() as u64), drawn(&media.mime(), &bytes)),
            Ok(None) => (None, None),
            Err(error) => {
                tracing::warn!(%error, "a draft's kept bytes could not be read");
                (None, None)
            }
        },
        DraftMedia::Uploaded { .. } => (None, None),
    }
}

/// Whether `draft` is a chat message to go to `to`.
fn goes_to(draft: &SocialDraft, to: &WriteTo) -> bool {
    draft.kind == ContentKind::Chat
        && draft.place.as_deref() == Some(to.place.id.as_str())
        && draft.account.eq_ignore_ascii_case(&to.place.account)
        && draft.reply_to == to.reply_to
}

/// A draft's file as the tray shows it, before it is looked at.
pub(crate) fn item_of(media: DraftMedia) -> TrayItem {
    if let DraftMedia::Uploaded { attachment } = media {
        return uploaded_item(attachment);
    }
    TrayItem {
        n: 0,
        kind: TrayKind::of_mime(&media.mime()),
        name: media.file_name().unwrap_or_else(|| "Attachment".into()),
        size: None,
        thumb: None,
        // The draft refers to its kept bytes.
        hold: None,
        media,
    }
}

#[cfg(test)]
#[path = "social_compose_draft_tests.rs"]
mod tests;
