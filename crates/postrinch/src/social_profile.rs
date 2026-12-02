//! The profile dialog's state (design/mockups/ofscp-authoring.html,
//! "Profile and avatar"): the account's name, about line and picture. A new
//! picture is cropped to a square here and goes to the provider through
//! the outbox, uploaded first; the profile shows changed at once. The
//! window part is `ui/social_profile`, the cropping `social_crop`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ::image::RgbaImage;
use ::image::imageops::FilterType;
use base64::Engine as _;
use postrinch_commands::{CommandResult, Commands};
use postrinch_store::{AvatarChange, ProfileChange};
use rinch::prelude::*;

use crate::notice_object::Object;
use crate::social_accounts::SocialAccountRow;
use crate::social_crop::{self, Crop, FRAME, MAX_ZOOM};
use crate::state::State;

/// The next picture's id.
static PICTURES: AtomicU64 = AtomicU64::new(0);

/// A new picture, decoded, and a smaller copy the frame shows.
#[derive(Debug, Clone)]
pub struct Picture {
    /// Which picture this is, of all read since the window opened: the
    /// frame's key.
    pub id: u64,
    pub image: Arc<RgbaImage>,
    /// What the frame shows, as a `data:` URL: at most as large as the
    /// frame shows it at the slider's end.
    pub shown: String,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image, &other.image)
    }
}

/// The dialog's state. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct ProfileUi {
    /// The account whose profile is open; none when the dialog is closed.
    pub actor: Signal<Option<String>>,
    pub name: Signal<String>,
    pub about: Signal<String>,
    /// The name and about line as they were when the dialog opened.
    pub was: Signal<(String, String)>,
    /// A new picture, once chosen, dropped or pasted.
    pub picture: Signal<Option<Picture>>,
    /// Where the new picture sits in the frame.
    pub crop: Signal<Option<Crop>>,
    /// The zoom slider, 0 to 100.
    pub zoom: Signal<f64>,
    /// Reading a picture.
    pub reading: Signal<bool>,
    /// How many pastes are waiting on the clipboard.
    pub pasting: Signal<u32>,
    /// Save is cropping the picture: nothing more is taken.
    pub saving: Signal<bool>,
    /// The refused change (its client id) the account's page showed when
    /// the dialog opened, which saving gives up.
    pub refused: Signal<Option<String>>,
    /// A file is dragged over the frame.
    pub over: Signal<bool>,
    pub error: Signal<Option<String>>,
    /// Bumped whenever the dialog opens or closes or is given a picture,
    /// so one read for an earlier dialog, or given before a later one, is
    /// not shown.
    pub generation: Signal<u64>,
}

impl ProfileUi {
    pub fn new() -> Self {
        Self {
            actor: Signal::new(None),
            name: Signal::new(String::new()),
            about: Signal::new(String::new()),
            was: Signal::new((String::new(), String::new())),
            picture: Signal::new(None),
            crop: Signal::new(None),
            zoom: Signal::new(0.0),
            reading: Signal::new(false),
            pasting: Signal::new(0),
            saving: Signal::new(false),
            refused: Signal::new(None),
            over: Signal::new(false),
            error: Signal::new(None),
            generation: Signal::new(0),
        }
    }

    /// "Profile…" on an account's page.
    pub fn open(self, row: &SocialAccountRow) {
        let name = row.info.display_name.clone().unwrap_or_default();
        let about = row.info.bio.clone().unwrap_or_default();
        self.was.set((name.clone(), about.clone()));
        self.name.set(name);
        self.about.set(about);
        self.clear_picture();
        self.error.set(None);
        self.generation.update(|g| *g += 1);
        // The row is what the account's page shows: a change refused since
        // it was read, or behind a later one, has not been seen.
        let pending = row.info.pending.as_ref();
        self.refused
            .set(pending.filter(|p| p.refused).map(|p| p.client_id.clone()));
        self.actor.set(Some(row.info.actor.clone()));
    }

    pub fn close(self) {
        self.actor.set(None);
        self.clear_picture();
        self.generation.update(|g| *g += 1);
    }

    fn clear_picture(self) {
        self.picture.set(None);
        self.crop.set(None);
        self.zoom.set(0.0);
        self.reading.set(false);
        self.saving.set(false);
        self.over.set(false);
    }

    /// A picture is being given (a file chosen or dropped, a paste): it
    /// replaces any given before it, and Save waits for it. What comes of
    /// it goes to [`Self::take`] or [`Self::not_taken`] with the
    /// generation this returns: none while Save is at work.
    pub fn giving(self) -> Option<u64> {
        if self.saving.get() {
            return None;
        }
        self.generation.update(|g| *g += 1);
        self.reading.set(true);
        self.error.set(None);
        Some(self.generation.get())
    }

    /// Whether Save waits: a picture is being read, or it is at work.
    pub fn busy(self) -> bool {
        self.reading.get() || self.pasting.get() > 0 || self.saving.get()
    }

    /// Make the picture being given with `image`, off the window's
    /// thread: a large one takes a moment.
    pub fn take(
        self,
        generation: u64,
        image: impl FnOnce() -> Result<RgbaImage, String> + Send + 'static,
    ) {
        std::thread::spawn(move || {
            let read = image().and_then(|image| {
                let shown = shown_url(&image)?;
                Ok(Picture {
                    id: PICTURES.fetch_add(1, Ordering::Relaxed),
                    image: Arc::new(image),
                    shown,
                })
            });
            rinch::run_on_main_thread(move || self.read(generation, read));
        });
    }

    /// The picture being given could not be had.
    pub fn not_taken(self, generation: u64, error: String) {
        self.read(generation, Err(error));
    }

    fn read(self, generation: u64, read: Result<Picture, String>) {
        if self.generation.get() != generation || self.actor.get().is_none() {
            return;
        }
        self.reading.set(false);
        match read {
            Ok(picture) => {
                self.crop.set(Some(Crop::new(
                    picture.image.width(),
                    picture.image.height(),
                )));
                self.zoom.set(0.0);
                // Such as a paste's, tried while this one was read.
                self.error.set(None);
                self.picture.set(Some(picture));
            }
            Err(e) => self.error.set(Some(e)),
        }
    }

    /// The slider moved, to `percent` of the way from no zoom to the most.
    pub fn zoom_to(self, percent: f64) {
        if self.saving.get() {
            return;
        }
        self.zoom.set(percent);
        let zoom = 1.0 + (MAX_ZOOM - 1.0) * (percent.clamp(0.0, 100.0) as f32 / 100.0);
        self.crop.update(|c| {
            if let Some(crop) = c {
                *crop = crop.zoomed(zoom);
            }
        });
    }

    /// Drag the picture in the frame by the mouse having moved from where
    /// it went down: `from` is the picture's place then.
    pub fn drag(self, from: (f32, f32), moved: (f32, f32)) {
        // A drag begun before Save was pressed goes on while it crops.
        if self.saving.get() {
            return;
        }
        self.crop.update(|c| {
            if let Some(crop) = c {
                *crop = crop.moved_to(from.0 + moved.0, from.1 + moved.1);
            }
        });
    }

    /// The name and about line Save sends: those that changed.
    fn words(self) -> ProfileChange {
        let (was_name, was_about) = self.was.get();
        let (name, about) = (self.name.get(), self.about.get());
        ProfileChange {
            display_name: (name.trim() != was_name.trim()).then(|| name.trim().to_owned()),
            bio: (about.trim() != was_about.trim()).then(|| about.trim().to_owned()),
            avatar: None,
        }
    }

    /// Save: the change is queued and the provider told, and the dialog
    /// closes. A new picture is cropped first, off the window's thread.
    pub fn save(self, state: State) {
        if self.actor.get().is_none() || self.busy() {
            return;
        }
        let words = self.words();
        let (Some(picture), Some(crop)) = (self.picture.get(), self.crop.get()) else {
            return self.queue(state, words, None);
        };
        self.error.set(None);
        self.saving.set(true);
        let generation = self.generation.get();
        std::thread::spawn(move || {
            let png = social_crop::cropped_png(&picture.image, &crop);
            rinch::run_on_main_thread(move || {
                if self.generation.get() != generation {
                    return;
                }
                self.saving.set(false);
                match png {
                    Ok(png) => self.queue(state, words, Some(png)),
                    Err(e) => self.error.set(Some(e)),
                }
            });
        });
    }

    /// Queue what Save sends, and close.
    fn queue(self, state: State, words: ProfileChange, png: Option<Vec<u8>>) {
        let (Some(actor), Some(commands)) = (self.actor.get(), crate::actions::commands()) else {
            return self.error.set(Some("Postrinch is still starting.".into()));
        };
        let attempt = state
            .notice
            .start("give up a refused profile", Object::social_account(&actor));
        let giving_up = self.refused.with(Option::is_some);
        match self.put(&commands, &actor, words, png) {
            Ok(given_up) => {
                crate::social_engine::nudge_outbox(&actor);
                state.social.accounts.changed(state);
                self.close();
                // Saved all the same: the dialog must not offer it again.
                if giving_up {
                    attempt.ended(given_up.map_err(|e| {
                        format!(
                            "The refused profile change could not be given up. {}",
                            crate::social_said::said_command(&e)
                        )
                    }));
                }
            }
            Err(e) => self.error.set(Some(crate::social_said::said_command(&e))),
        }
    }

    /// Put `words` and the picture `png` in the outbox, when there is
    /// anything new in them, and give up the refused change the account's
    /// page showed when the dialog opened: the inner result.
    fn put(
        self,
        commands: &Commands,
        actor: &str,
        words: ProfileChange,
        png: Option<Vec<u8>>,
    ) -> CommandResult<CommandResult<()>> {
        let mut change = words;
        let mut hold = None;
        if let Some(png) = png {
            let kept = commands.keep_social_picture(&png, "avatar.png")?;
            change.avatar = Some(AvatarChange::Set {
                media: kept.media.clone(),
            });
            // Held until the queued change refers to it.
            hold = Some(kept.hold);
        }
        if change != ProfileChange::default() {
            commands.change_social_profile(actor, &change)?;
        }
        drop(hold);
        Ok(match self.refused.get() {
            Some(refused) => commands.give_up_social_change(actor, &refused).map(|_| ()),
            None => Ok(()),
        })
    }
}

/// `image` as the frame shows it at most, as a PNG `data:` URL.
fn shown_url(image: &RgbaImage) -> Result<String, String> {
    let most = (FRAME * MAX_ZOOM) as u32;
    let short = image.width().min(image.height());
    let png = if short > most {
        let by = most as f32 / short as f32;
        let (w, h) = (
            ((image.width() as f32 * by).round() as u32).max(1),
            ((image.height() as f32 * by).round() as u32).max(1),
        );
        social_crop::png(&::image::imageops::resize(
            image,
            w,
            h,
            FilterType::Triangle,
        ))?
    } else {
        social_crop::png(image)?
    };
    Ok(data_url("image/png", &png))
}

/// Bytes as a `data:` URL an `img` shows.
pub fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

#[cfg(test)]
#[path = "social_profile_tests.rs"]
mod tests;
