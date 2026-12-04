//! Asking again for the pictures that could not be had: those this
//! computer could not reach while it was offline, once a provider comes
//! back; and those that may load another time, as their box comes near
//! sight again or a click asks.
//!
//! "Loads when you are online" is said only while no account is connected
//! to a provider. A load still on its way as a provider came back is asked
//! for again rather than believed; one that could not reach its host while
//! Postrinch is online could not be loaded, and says so with Try again.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use rinch::prelude::*;
use rinch::{Effect, untracked};

use super::{Pic, PicturesUi, of_media};
use crate::social_media::Media;
use crate::social_media_fetch::Trouble;

/// Which providers each account is connected to, by actor lower-cased.
type Connected = HashMap<String, BTreeSet<String>>;

impl PicturesUi {
    /// Try `media` again, in every box showing it, if it could not be
    /// shown.
    pub fn again(self, media: &Media) {
        self.forget_trouble(|key, _| of_media(key, media));
    }

    /// Follow `connected`, the providers each account is connected to: it
    /// says whether this computer is online, and when a provider comes
    /// back, the pictures that may load now are asked for again.
    pub fn follow(self, connected: Signal<Connected>) {
        let before: RefCell<HashSet<(String, String)>> = RefCell::default();
        Effect::new(move || {
            let now = connected.with(pairs);
            let came = came_back(&before.borrow(), &now);
            let online = !now.is_empty();
            before.replace(now);
            untracked(|| {
                if self.online.get() != online {
                    self.online.set(online);
                }
                if came {
                    self.back_online();
                }
            });
        });
    }

    /// A provider came back: what could not be reached may be now.
    fn back_online(self) {
        self.change(|l| l.came_back += 1);
        self.forget_trouble(|_, pic| passing(pic));
    }

    /// Forget why the pictures `which` names could not be shown, so that
    /// they load again.
    fn forget_trouble(self, which: impl Fn(&str, &Pic) -> bool) {
        self.pics.update(|pics| {
            pics.retain(|key, pic| !(matches!(pic, Pic::Not(_)) && which(key, pic)));
        });
        self.look_soon();
    }

    /// Forget why the picture `key` could not be shown, if that may have
    /// passed: its box comes near sight anew.
    pub(super) fn forget_passing(self, key: &str) {
        let passed = untracked(|| self.pics.with(|pics| pics.get(key).is_some_and(passing)));
        if passed {
            self.pics.update(|pics| {
                pics.remove(key);
            });
        }
    }

    /// What a load that set out when [`super::Loader::came_back`] was
    /// `set_out` comes to, as it ended with `trouble`: `None` to ask for it
    /// again at once.
    pub(super) fn after(self, trouble: Trouble, set_out: u64) -> Option<Trouble> {
        let now = self.change(|l| l.came_back);
        let online = untracked(|| self.online.get());
        said_after(trouble, now != set_out, online)
    }
}

/// What a load that ended with `trouble` comes to, when a provider `came`
/// back while it was on its way and this computer is `online` now: `None`
/// to ask for it again.
pub(super) fn said_after(trouble: Trouble, came: bool, online: bool) -> Option<Trouble> {
    match trouble {
        Trouble::Unreachable | Trouble::Failed if came => None,
        // Its host did not answer, though providers do.
        Trouble::Unreachable if online => Some(Trouble::Failed),
        trouble => Some(trouble),
    }
}

/// Whether why a picture could not be shown may pass.
fn passing(pic: &Pic) -> bool {
    matches!(pic, Pic::Not(Trouble::Unreachable | Trouble::Failed))
}

/// Each (account, provider) connected.
fn pairs(connected: &Connected) -> HashSet<(String, String)> {
    connected
        .iter()
        .flat_map(|(account, providers)| providers.iter().map(|p| (account.clone(), p.clone())))
        .collect()
}

/// Whether a provider is connected `now` that was not `before`.
pub(super) fn came_back(
    before: &HashSet<(String, String)>,
    now: &HashSet<(String, String)>,
) -> bool {
    now.difference(before).next().is_some()
}
