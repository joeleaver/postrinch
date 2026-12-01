//! A picture shown full size over the window: which of its message's, and
//! whose message that is.

use crate::social_media::{Kind, Media};
use crate::state::State;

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
