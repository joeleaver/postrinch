//! People's faces: the picture each person's profile names (§6.3), drawn at
//! the size a face is shown, for every place the window shows someone
//! beside what they wrote or who they are (`ui/social_face.rs`). The engine
//! reads it through its media cache (docs/ofscp.md, "Media"), as one of the
//! accounts here sees it ([`Social::fetch_avatar_seen`]).
//!
//! A person's face is read once a place showing them is made, and kept:
//! one face is at most 152 by 152 pixels (about 90 KB), and the people a
//! window shows are few beside the pictures of messages. It is read again
//! when a place showing them is made after [`FRESH`] (their picture may
//! have changed), the one shown staying until the new one is here; and
//! after [`AGAIN`] when it could not be read.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use postrinch_social::Social;
use postrinch_store::social_account_key;
use rinch::image::{register_rgba, unregister_rgba};
use rinch::prelude::*;
use rinch::untracked;

use crate::social_accounts::on_engine;
use crate::social_media_decode::{Shape, drawn_in};
use crate::social_media_turn::Turn;

/// How long a face read is kept before it is read again: the engine's
/// `avatar_ttl`, past which it reads the profile again.
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// How long after a face failed to load it is asked for again.
const AGAIN: Duration = Duration::from_secs(5 * 60);

/// A person's face.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// Their picture, while there is one.
    pub picture: Option<Picture>,
    pub stands: Stands,
}

/// A picture drawn as a face: its image source, and the name it is
/// registered under.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub src: String,
    pub name: String,
}

/// Where reading a face stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stands {
    /// On its way: the read of that number.
    Reading(u64),
    /// Read then: the picture, or that there is none.
    Read(Instant),
    /// Not read then; the picture, if any, is the one read before.
    Failed(Instant),
}

impl Stands {
    /// Whether a place made now reads the face again.
    fn stale(self) -> bool {
        match self {
            Stands::Reading(_) => false,
            Stands::Read(at) => at.elapsed() >= FRESH,
            Stands::Failed(at) => at.elapsed() >= AGAIN,
        }
    }
}

/// Everyone's faces, by their actor's key. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct FacesUi {
    pub faces: Signal<HashMap<String, Face>>,
    /// The reads started, numbered so that a picture read is registered
    /// under a name of its own (a new source, drawn anew) and so that only
    /// the last read of a face answers.
    reads: Signal<u64>,
}

impl FacesUi {
    pub fn new() -> Self {
        Self {
            faces: Signal::new(HashMap::new()),
            reads: Signal::new(0),
        }
    }

    /// The source of `user`'s picture, once here; tracked.
    pub fn src(self, user: &str) -> Option<String> {
        let key = social_account_key(user);
        self.faces
            .with(|f| Some(f.get(&key)?.picture.as_ref()?.src.clone()))
    }

    /// Read `user`'s face unless it is on its way or read lately enough.
    /// Not tracked: a place asks as it is made.
    pub fn want(self, user: &str) {
        let key = social_account_key(user);
        let had = untracked(|| self.faces.with(|f| f.get(&key).cloned()));
        if had.as_ref().is_some_and(|face| !face.stands.stale()) {
            return;
        }
        self.read(key, user, had.and_then(|face| face.picture));
    }

    /// Read the face of `user` (keyed `key`) now, showing `picture`, the one
    /// read before, until the new one is here.
    fn read(self, key: String, user: &str, picture: Option<Picture>) {
        let n = untracked(|| self.reads.get()) + 1;
        self.reads.set(n);
        self.set(&key, picture, Stands::Reading(n));
        let (user, name) = (user.to_owned(), format!("face|{key}|{n}"));
        let answered = key.clone();
        let started = on_engine(
            move |social: Social| read(social, user, name),
            move |answer| self.answered(answered, n, answer.and_then(|read| read)),
        );
        if !started {
            // No engine: asked for again by the next place made.
            self.drop_face(&key);
        }
    }

    /// Read `n` of `key`'s face answered.
    fn answered(self, key: String, n: u64, answer: Result<Option<Picture>, String>) {
        let had = untracked(|| self.faces.with(|f| f.get(&key).cloned()));
        let Some(had) = had.filter(|face| face.stands == Stands::Reading(n)) else {
            // Forgotten, or read again, meanwhile.
            if let Ok(Some(picture)) = answer {
                unregister_rgba(&picture.name);
            }
            return;
        };
        let now = Instant::now();
        let (picture, stands) = match answer {
            Ok(picture) => {
                if let Some(old) = had.picture {
                    unregister_rgba(&old.name);
                }
                (picture, Stands::Read(now))
            }
            Err(error) => {
                tracing::debug!(%key, %error, "a face was not read");
                (had.picture, Stands::Failed(now))
            }
        };
        self.set(&key, picture, stands);
    }

    /// `user`'s picture changed: a face of theirs read before is read again
    /// now, the places showing it keeping the old picture until the new one
    /// is here.
    pub fn forget(self, user: &str) {
        let key = social_account_key(user);
        let had = untracked(|| self.faces.with(|f| f.get(&key).cloned()));
        if let Some(had) = had {
            self.read(key, user, had.picture);
        }
    }

    /// Let go of `key`'s face and its picture.
    fn drop_face(self, key: &str) {
        let gone = untracked(|| self.faces.with(|f| f.get(key).cloned()));
        if let Some(picture) = gone.and_then(|face| face.picture) {
            unregister_rgba(&picture.name);
        }
        self.faces.update(|f| {
            f.remove(key);
        });
    }

    fn set(self, key: &str, picture: Option<Picture>, stands: Stands) {
        self.faces.update(|f| {
            f.insert(key.to_owned(), Face { picture, stands });
        });
    }
}

/// `user`'s picture read, drawn as a face and registered as `name`; `None`
/// when there is no picture, or none the window draws.
async fn read(social: Social, user: String, name: String) -> Result<Option<Picture>, String> {
    let fetched = social.fetch_avatar_seen(&user).await;
    let Some(fetched) = fetched.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let turn = Turn::soon().await;
    tokio::task::spawn_blocking(move || {
        let Some(made) = drawn_in(turn, &fetched.bytes, Shape::Face) else {
            return Ok(None);
        };
        let (width, height) = made.pixels.dimensions();
        let src = register_rgba(&name, width, height, made.pixels.into_raw())
            .map_err(|e| e.to_string())?;
        Ok(Some(Picture { src, name }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
#[path = "social_faces_tests.rs"]
pub(crate) mod tests;
