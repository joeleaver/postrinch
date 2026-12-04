//! A picture shown full size over the window: which of its message's, and
//! whose message that is. It closes when that message is deleted, here or
//! by its author.

use rinch::{Effect, untracked};

use crate::social_media::{Kind, Media};
use crate::state::State;

/// The message a picture is of: its account, place and id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageOf {
    pub account: String,
    pub place: String,
    pub message: String,
}

/// The pictures shown full size.
#[derive(Debug, Clone, PartialEq)]
pub struct Lightbox {
    pub pictures: Vec<Media>,
    pub at: usize,
    /// "Mira · # general · Yesterday 16:02".
    pub caption: String,
}

impl Lightbox {
    /// `media`'s pictures, at the one whose key is `key`; `None` if there
    /// is no such picture.
    pub fn at(media: &[Media], key: &str, caption: String) -> Option<Self> {
        let pictures: Vec<Media> = media
            .iter()
            .filter(|m| m.kind == Kind::Picture)
            .cloned()
            .collect();
        let at = pictures.iter().position(|m| m.key == key)?;
        Some(Self {
            pictures,
            at,
            caption,
        })
    }

    pub fn picture(&self) -> &Media {
        &self.pictures[self.at]
    }

    /// The message its pictures are of; `None` for those still to be sent.
    pub fn message(&self) -> Option<MessageOf> {
        self.picture().posted().map(|posted| MessageOf {
            account: self.picture().account.clone(),
            place: posted.place.clone(),
            message: posted.message.clone(),
        })
    }

    /// "1 of 2"; `None` of one.
    pub fn of(&self) -> Option<String> {
        (self.pictures.len() > 1).then(|| format!("{} of {}", self.at + 1, self.pictures.len()))
    }

    /// The picture `by` from this one, if there is one.
    pub fn step(&self, by: isize) -> Option<Self> {
        let at = self.at.checked_add_signed(by)?;
        (at < self.pictures.len()).then(|| Self { at, ..self.clone() })
    }
}

impl State {
    /// Show `shown` full size, trying again what could not be shown.
    pub fn show_full(self, shown: Lightbox) {
        self.social.pictures.close_full();
        self.social.pictures.again(shown.picture());
        self.social.full.set(Some(shown));
    }

    pub fn step_full(self, by: isize) {
        let next = self.social.full.get().and_then(|f| f.step(by));
        if let Some(next) = next {
            self.show_full(next);
        }
    }

    pub fn close_full(self) {
        self.social.full.set(None);
        self.social.pictures.close_full();
    }

    /// Close full size once the message it shows the pictures of is
    /// deleted or gone: looked at as it opens, and whenever what Social
    /// shows changes.
    pub fn follow_full(self) {
        Effect::new(move || {
            self.revision.get();
            self.social.changed.get();
            let shown = self
                .social
                .full
                .with(|f| f.as_ref().and_then(Lightbox::message));
            if let Some(shown) = shown {
                untracked(|| self.look_at_full(shown));
            }
        });
    }

    /// Read whether the message `of` is still there, and close full size
    /// if it is not.
    fn look_at_full(self, of: MessageOf) {
        let Some(sync) = crate::actions::sync() else {
            return;
        };
        let (store, asked) = (sync.store.clone(), of.clone());
        crate::off_window::off_window(
            "social-full",
            move || store.social_message(&asked.account, &asked.place, &asked.message),
            move |read| match read {
                Ok(Ok(Some(message))) if !message.deleted => {}
                Ok(Ok(_)) => self.full_gone(&of),
                // What could not be read says nothing of it.
                Ok(Err(error)) => {
                    tracing::warn!(%error, "a picture's message was not read");
                }
                Err(_) => {}
            },
        );
    }

    /// The message `of` is deleted or gone: full size closes if it still
    /// shows its pictures.
    pub fn full_gone(self, of: &MessageOf) {
        let shows = self.social.full.with(|f| {
            f.as_ref()
                .and_then(Lightbox::message)
                .is_some_and(|shown| shown == *of)
        });
        if shows {
            self.close_full();
        }
    }

    /// The window's keys while a picture shows full size: `true` when the
    /// key is taken, as all are then.
    pub fn full_key(self, key: &str) -> bool {
        if self.social.full.get().is_none() {
            return false;
        }
        match key {
            "Escape" => self.close_full(),
            "ArrowLeft" | "ArrowUp" | "k" => self.step_full(-1),
            "ArrowRight" | "ArrowDown" | "j" => self.step_full(1),
            _ => {}
        }
        true
    }
}
