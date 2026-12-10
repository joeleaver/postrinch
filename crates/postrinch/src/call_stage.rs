//! The call screen's stage, after the calls mockup's "Voice call", "Video,
//! grid" and "Video, many: speaker" (`design/mockups/ofscp-calls.html`):
//! who is on it, in what layout, worked out from the call ([`Seen`]) in plain
//! Rust so a test can check it without a window.
//!
//! - **Voice**: nobody's camera is on. A picture each, in a grid of fixed
//!   tiles, the speaker ringed.
//! - **Grid**: someone's camera is on, and up to six people (or the
//!   person chose it): everyone shares the stage evenly.
//! - **Speaker**: from seven people (or chosen): one fills the stage, the
//!   one pinned, else who speaks now, else who spoke last; the rest are a
//!   strip below, with "+N" for those it has no room for.
//!
//! Oneself is always last, as "You".

use postrinch_calls::{CallView, CameraState, Line, Link, MediaTrack, Notice, SelfView};
use postrinch_ofscp::ofscp_core::wire::CallTopology;

/// The most people that share the stage evenly before the speaker takes
/// it.
pub const GRID_MOST: usize = 6;
/// The most tiles in the speaker view's strip; past it, "+N".
pub const STRIP_MOST: usize = 5;

/// How the stage is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Voice,
    Grid,
    Speaker,
}

/// A video to show on a tile, by its track's id: the tracks themselves
/// stay on the window's thread (`call_join::track`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Video {
    pub id: String,
    /// One's own camera reads as a mirror.
    pub mirrored: bool,
}

/// A track's id, if it is one.
pub fn track_id(track: &MediaTrack) -> Option<String> {
    match track {
        MediaTrack::None => None,
        MediaTrack::Local(t) => Some(t.id()),
        MediaTrack::Remote(t) => Some(t.id()),
    }
}

/// Someone else in the call, as the stage needs them.
#[derive(Debug, Clone, PartialEq)]
pub struct Other {
    pub session: String,
    pub user: String,
    pub muted: bool,
    pub deafened: bool,
    pub server_muted: bool,
    pub server_deafened: bool,
    pub speaking: bool,
    pub camera: bool,
    /// Their camera's track, once it arrives.
    pub video: Option<String>,
    /// Their own link is lost and being brought back (`mesh` only: in
    /// `sfu` everyone's media comes over the one link with the forwarding
    /// unit, so one person's drop can't be told apart).
    pub reconnecting: bool,
}

/// The call as the screen shows it: a [`CallView`] without its tracks,
/// so it can sit in the window's signals.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub me: SelfView,
    pub others: Vec<Other>,
    pub notices: Vec<Notice>,
    /// One's own line to the host dropped: the call stays on the stage,
    /// faded, while it comes back.
    pub down: bool,
}

impl Seen {
    /// `view` as the screen shows it, and its tracks by id.
    pub fn of(view: &CallView) -> (Self, Vec<(String, MediaTrack)>) {
        let mut tracks = Vec::new();
        let others = view
            .participants
            .iter()
            .map(|p| {
                let video = p.video.as_ref().and_then(|t| {
                    let id = track_id(t)?;
                    tracks.push((id.clone(), t.clone()));
                    Some(id)
                });
                Other {
                    session: p.session.as_str().to_owned(),
                    user: p.user.to_string(),
                    muted: p.muted,
                    deafened: p.deafened,
                    server_muted: p.server_muted,
                    server_deafened: p.server_deafened,
                    speaking: p.speaking,
                    camera: p.camera,
                    video,
                    reconnecting: view.topology == CallTopology::Mesh
                        && p.link == Link::Reconnecting,
                }
            })
            .collect();
        let seen = Self {
            me: view.me.clone(),
            others,
            notices: view.notices.clone(),
            down: view.line == Line::Down,
        };
        (seen, tracks)
    }
}

/// One person on the stage.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tile {
    /// Their session in the call: the tile's identity.
    pub key: String,
    /// Who, by address; empty for oneself.
    pub user: String,
    /// Oneself.
    pub me: bool,
    /// Not heard: by their own choice or a moderator's.
    pub muted: bool,
    /// Hearing no one: by their own choice or a moderator's.
    pub deafened: bool,
    /// Muted for everyone by a moderator.
    pub server_muted: bool,
    /// Deafened for everyone by a moderator.
    pub server_deafened: bool,
    pub speaking: bool,
    /// Their camera is on, as they say.
    pub camera: bool,
    /// Their camera's picture, once frames arrive.
    pub video: Option<Video>,
    /// Their link is being brought back: the tile dims and says so.
    pub reconnecting: bool,
}

/// The stage as laid out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stage {
    pub layout: Layout,
    /// Everyone, oneself last.
    pub tiles: Vec<Tile>,
    /// The grid's columns (voice and grid).
    pub columns: usize,
    /// In the speaker view: who fills the stage.
    pub focus: Option<String>,
    /// In the speaker view: who is in the strip, in order.
    pub strip: Vec<String>,
    /// In the speaker view: who the strip has no room for, behind "+N".
    pub more: Vec<String>,
}

impl Stage {
    /// The tile of `key`, if it is on the stage.
    pub fn tile(&self, key: &str) -> Option<Tile> {
        self.tiles.iter().find(|t| t.key == key).cloned()
    }

    /// The keys of everyone, in order.
    pub fn keys(&self) -> Vec<String> {
        self.tiles.iter().map(|t| t.key.clone()).collect()
    }
}

/// What lays the stage out besides the call itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choices {
    /// One's own camera, while it is open (its preview).
    pub own_video: Option<Video>,
    /// The layout the person chose with the layout button, if any.
    pub chosen: Option<Layout>,
    /// Who the person pinned to the stage.
    pub pinned: Option<String>,
    /// Who spoke last.
    pub last_spoke: Option<String>,
}

/// Lay out `seen`.
pub fn stage(seen: &Seen, choices: &Choices) -> Stage {
    let mut tiles: Vec<Tile> = seen
        .others
        .iter()
        .map(|p| Tile {
            key: p.session.clone(),
            user: p.user.clone(),
            me: false,
            muted: p.muted || p.server_muted,
            deafened: p.deafened || p.server_deafened,
            server_muted: p.server_muted,
            server_deafened: p.server_deafened,
            speaking: p.speaking && !p.reconnecting,
            camera: p.camera,
            video: p.video.clone().map(|id| Video {
                id,
                mirrored: false,
            }),
            reconnecting: p.reconnecting,
        })
        .collect();
    let me = &seen.me;
    let my_camera = me.camera != CameraState::Off;
    tiles.push(Tile {
        key: me.session.as_str().to_owned(),
        user: String::new(),
        me: true,
        muted: me.muted || me.server_muted,
        deafened: me.deafened || me.server_deafened,
        server_muted: me.server_muted,
        server_deafened: me.server_deafened,
        speaking: me.speaking,
        camera: my_camera,
        video: choices.own_video.clone().filter(|_| my_camera),
        reconnecting: false,
    });
    let video = tiles.iter().any(|t| t.camera || t.video.is_some());
    let layout = match (video, choices.chosen) {
        (false, _) => Layout::Voice,
        (true, Some(Layout::Grid)) => Layout::Grid,
        (true, Some(Layout::Speaker)) => Layout::Speaker,
        (true, _) if tiles.len() > GRID_MOST => Layout::Speaker,
        (true, _) => Layout::Grid,
    };
    let mut stage = Stage {
        layout,
        columns: columns(layout, tiles.len()),
        tiles,
        ..Stage::default()
    };
    if layout == Layout::Speaker {
        speaker(&mut stage, choices);
    }
    stage
}

/// The grid's columns for `n` people: as near square as it goes, voice
/// tiles at most four across.
fn columns(layout: Layout, n: usize) -> usize {
    let square = (1..=n.max(1)).find(|c| c * c >= n).unwrap_or(1);
    match layout {
        Layout::Voice => square.min(4),
        Layout::Grid => square,
        Layout::Speaker => 0,
    }
}

/// Fill the speaker view: the one pinned, else another speaking now,
/// else who spoke last, else the first other person; the rest in the
/// strip, in order, as many as it holds, oneself always last in it.
fn speaker(stage: &mut Stage, choices: &Choices) {
    let on = |key: &Option<String>| {
        key.as_ref()
            .filter(|k| stage.tiles.iter().any(|t| &t.key == *k))
            .cloned()
    };
    let focus = on(&choices.pinned)
        .or_else(|| {
            let speaking = stage.tiles.iter().find(|t| t.speaking && !t.me);
            speaking.map(|t| t.key.clone())
        })
        .or_else(|| on(&choices.last_spoke))
        .or_else(|| stage.tiles.first().map(|t| t.key.clone()));
    let rest: Vec<String> = stage
        .tiles
        .iter()
        .filter(|t| Some(&t.key) != focus.as_ref())
        .map(|t| t.key.clone())
        .collect();
    let room = rest.len().min(STRIP_MOST);
    let mut strip: Vec<String> = rest[..room].to_vec();
    let mut more: Vec<String> = rest[room..].to_vec();
    let me = stage.tiles.iter().find(|t| t.me).map(|t| t.key.clone());
    if let Some(me) = me
        && more.contains(&me)
    {
        more.retain(|k| k != &me);
        if let Some(bumped) = strip.pop() {
            more.insert(0, bumped);
        }
        strip.push(me);
    }
    stage.focus = focus;
    stage.strip = strip;
    stage.more = more;
}

/// How long the call has gone: "4:05", "16:02", "1:02:07".
pub fn running(seconds: i64) -> String {
    let s = seconds.max(0);
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
#[path = "call_stage_tests.rs"]
mod tests;
