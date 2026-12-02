//! The player: every use of rinch-video is here, so that a player in a
//! process of its own can take its place (DESIGN.md, "Video").
//!
//! What it plays was written by a stranger, and decoding it can take
//! gigabytes of memory however small the file (rinch#3121). So nothing here
//! runs before the person clicks Play on that video: the library is loaded
//! ([`load`]) and the player made ([`player`]) only after it, from the one
//! file the media cache fetched and checked, by its absolute path, never a
//! URL. The player is rinch's untrusted one: software decoders, that file
//! and no other, no scripts or settings. It plays once, with no loop, and
//! goes when its component does.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use rinch::Effect;
use rinch::prelude::*;
use rinch::video::{
    PlaybackState, PlayerOptions, UntrustedOptions, VideoControls, VideoViewport,
    try_use_video_player_with,
};

use crate::social_video::Resume;

/// Load the library at `path`, after the click on Play. A library once
/// loaded stays for the life of the process; loading it again is nothing.
pub fn load(path: &Path) -> Result<(), String> {
    rinch::video::load_from(path).map_err(|e| e.to_string())
}

/// What a player is made with.
fn options() -> PlayerOptions {
    PlayerOptions::new().untrusted(UntrustedOptions::new())
}

/// The video `file` playing, with rinch's controls under it. Rendered only
/// once the person clicked Play and [`load`] succeeded. It starts where
/// `resume` says, when its box was drawn again while an earlier player
/// played; `heard` hears where it is, and `failed` why it cannot play.
#[component]
pub fn player(
    file: String,
    resume: Option<Resume>,
    heard: Rc<dyn Fn(Resume)>,
    failed: Rc<dyn Fn(String)>,
) -> NodeHandle {
    let paused = resume.is_some_and(|r| r.paused);
    let player = match try_use_video_player_with(&file, &options().paused(paused)) {
        Ok(player) => player,
        Err(e) => {
            failed(e.to_string());
            return rsx! { div {} };
        }
    };
    // What goes wrong while it plays: a damaged file, a picture too large.
    let state = player.state;
    Effect::new(move || {
        if let PlaybackState::Error(why) = state.get() {
            failed(why);
        }
    });
    // Where the earlier player was, once this one has the file open.
    let (duration, position) = (player.duration, player.position);
    let sought = Rc::new(Cell::new(resume.is_none()));
    let (seeker, seeking) = (player.clone(), sought.clone());
    Effect::new(move || {
        if duration.get() > 0.0 && !seeking.get() {
            seeking.set(true);
            if let Some(r) = resume {
                seeker.seek(r.at);
            }
        }
    });
    // Where it is, said only once it has got back to where the earlier
    // player was: until then that place stands, so that a box drawn again
    // meanwhile still starts there, not from the beginning.
    let back = Cell::new(resume.is_none());
    Effect::new(move || {
        let (state, at) = (state.get(), position.get());
        if !back.get() {
            let there = resume.is_some_and(|r| (at - r.at).abs() < 1.0);
            let over = matches!(state, PlaybackState::Ended | PlaybackState::Error(_));
            if !(sought.get() && there) && !over {
                return;
            }
            back.set(true);
        }
        heard(Resume {
            at,
            paused: state == PlaybackState::Paused,
        });
    });
    rsx! {
        div { class: "svid-player",
            VideoViewport { player: player.clone(), style: "flex: 1; min-height: 0;" }
            VideoControls { player: player.clone() }
        }
    }
}

#[cfg(test)]
#[path = "video_player_tests.rs"]
mod tests;
