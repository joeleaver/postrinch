//! Leaving a group, or removing one from the list, at the foot of its
//! panel (design/mockups/ofscp-leave-group.html; docs/ofscp.md "Leaving and
//! removing a group"). The engine does the work: this is what the foot
//! asks before it is done, what the panel says while it is under way and
//! of a refusal, and the banner after.
//!
//! A refusal is said above the panel's foot while that panel is the one
//! shown; once it was closed, or opened again, the title bar says it, until
//! a leave of the group works or the group goes (DESIGN.md, "What the
//! window says of an action").

use std::collections::HashSet;

use postrinch_commands::SocialDirectoryGroup;
use postrinch_social::{SocialError, SocialResult, owner_cannot_leave};
use rinch::batch;
use rinch::prelude::*;

use crate::notice_board::Attempt;
use crate::social_accounts::on_engine;
use crate::social_directory::{GroupAt, WayOut, group_name};
use crate::social_invites::object;
use crate::social_join::{OFF, trouble};
use crate::social_shown::{place_glyph, uri_provider};
use crate::state::State;

/// Leaving's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct LeaveUi {
    /// Groups being left, or removed, now: their panel's foot shows it is
    /// under way, however often it is opened meanwhile.
    pub sending: Signal<HashSet<GroupAt>>,
    /// What the banner says of the group that went last, once.
    pub farewell: Signal<Option<String>>,
}

impl LeaveUi {
    pub fn new() -> Self {
        Self {
            sending: Signal::new(HashSet::new()),
            farewell: Signal::new(None),
        }
    }

    /// Whether `at` is being left or removed now.
    pub fn is_sending(self, at: &GroupAt) -> bool {
        self.sending.with(|s| s.contains(at))
    }
}

impl State {
    /// The foot's Leave or Remove, once the person said yes to its
    /// question: leave `at`, telling its provider, or remove it from the
    /// list, telling no one.
    pub fn take_group_off(self, at: &GroupAt, way: WayOut) {
        let join = self.social.join;
        let ui = join.invites;
        if join.leave.is_sending(at) {
            return;
        }
        let Some(listed) = join.group(at) else { return };
        let name = group_name(&listed);
        let attempt = self.error.start(action(way), object(at));
        let turn = ui.turn();
        batch(|| {
            if ui.is_of(at) {
                ui.busy.set(true);
                ui.trouble.set(None);
            }
            join.leave.sending.update(|s| {
                s.insert(at.clone());
            });
        });
        let (asked, at) = (at.clone(), at.clone());
        let started = on_engine(
            move |social| async move {
                match way {
                    WayOut::Leave => social.leave_group(&asked.account, &asked.uri).await,
                    WayOut::Remove => social.remove_group(&asked.account, &asked.uri).await,
                }
            },
            move |answer| self.taken_off(&at, way, &name, turn, attempt, answer),
        );
        if !started {
            let at = GroupAt::of(&listed);
            join.leave.sending.update(|s| {
                s.remove(&at);
            });
            batch(|| {
                ui.busy.set(false);
                ui.trouble.set(Some(OFF.to_owned()));
            });
        }
    }

    /// What leaving or removing `at` (named `name`), asked in the panel's
    /// `turn`th opening, came to.
    fn taken_off(
        self,
        at: &GroupAt,
        way: WayOut,
        name: &str,
        turn: u64,
        attempt: Attempt,
        answer: Result<SocialResult<()>, String>,
    ) {
        let join = self.social.join;
        let ui = join.invites;
        let ours = ui.turn() == turn;
        join.leave.sending.update(|s| {
            s.remove(at);
        });
        if ours {
            ui.busy.set(false);
        }
        let refused = match answer {
            Ok(Ok(())) => {
                attempt.done();
                batch(|| {
                    if ui.is_of(at) {
                        ui.close();
                    }
                    join.landed.set(None);
                    join.leave.farewell.set(Some(farewell(way, name)));
                    self.bump_social();
                });
                return;
            }
            Ok(Err(error)) => refusal(&error, name, way),
            Err(off) => (off.clone(), off),
        };
        let (in_panel, in_title) = refused;
        if ours {
            ui.trouble.set(Some(in_panel));
        } else {
            attempt.failed(in_title);
        }
    }
}

/// The attempt's action, as its notices name it.
fn action(way: WayOut) -> &'static str {
    match way {
        WayOut::Leave => "leave a group",
        WayOut::Remove => "remove a group from the list",
    }
}

/// What the person is told of why `name` was not left or removed: above
/// the panel's foot, and in the title bar once the panel is gone. The
/// owner's refusal says so (§5.7 `409`), with the provider's words after.
pub fn refusal(error: &SocialError, name: &str, way: WayOut) -> (String, String) {
    if let SocialError::OwnerCannotLeave {
        provider, detail, ..
    } = error
    {
        let words = match detail.as_deref() {
            Some(d) if d.ends_with(['.', '!', '?', '\u{2026}']) => format!(", \u{201c}{d}\u{201d}"),
            Some(d) => format!(", \u{201c}{d}\u{201d}."),
            None => ".".to_owned(),
        };
        return (
            owner_cannot_leave(name, provider, detail.as_deref()),
            format!(
                "Couldn\u{2019}t leave {name}: {provider} won\u{2019}t let its owner leave{words}"
            ),
        );
    }
    let said = trouble(error);
    let verb = match way {
        WayOut::Leave => "leave",
        WayOut::Remove => "remove",
    };
    let title = format!("Couldn\u{2019}t {verb} {name}. {said}");
    (said, title)
}

/// The banner, once `name` is gone.
pub fn farewell(way: WayOut, name: &str) -> String {
    match way {
        WayOut::Leave => format!("You left {name}."),
        WayOut::Remove => format!("{name} is gone from your list. No one was told."),
    }
}

/// What the foot asks before leaving or removing `group`: its question,
/// in bold, and what follows it.
pub fn question(group: &SocialDirectoryGroup, way: WayOut) -> (String, String) {
    let name = group_name(group);
    match way {
        WayOut::Leave => {
            let provider = uri_provider(&group.uri).unwrap_or_default();
            let (gone, kept) = channels_off(group);
            let channels = match gone {
                0 => "It goes".to_owned(),
                1 if kept == 0 => "Its channel goes".to_owned(),
                1 => "One of its channels goes".to_owned(),
                n => format!("Its {n} channels go"),
            };
            (
                format!("Leave {name}?"),
                format!(
                    " This is sent to {provider} as you, and the group\u{2019}s members will see \
                     that you left. {channels} from your list, here and on your other devices.\
                     {} To come back, you join again.",
                    followed_stay(kept)
                ),
            )
        }
        WayOut::Remove => {
            let (gone, kept) = channels_off(group);
            let channels = match gone {
                0 => "",
                1 if kept == 0 => ", with its channel and its messages,",
                1 => ", with one of its channels and its messages,",
                _ => ", with its channels and their messages,",
            };
            (
                format!("Remove {name} from your list?"),
                format!(
                    " No one is told, and if you are still in it, you stay in. It goes from \
                     this computer{channels} and from your list on {}, so your other devices \
                     stop listing it too.{} To see it again, you join again.",
                    home_of(&group.account),
                    followed_stay(kept)
                ),
            )
        }
    }
}

/// How many of `group`'s channels kept here go with it, and how many
/// stay: those the person follows, which home's follows bring back.
fn channels_off(group: &SocialDirectoryGroup) -> (usize, usize) {
    let kept = group.channels.iter().filter(|c| c.place.followed).count();
    (group.channels.len() - kept, kept)
}

/// What is said of the `kept` channels the person follows, which stay.
fn followed_stay(kept: usize) -> String {
    match kept {
        0 => String::new(),
        1 => " The channel you follow stays until you unfollow it.".to_owned(),
        n => format!(" The {n} channels you follow stay until you unfollow them."),
    }
}

/// What a group whose membership can't be confirmed says of it.
pub fn unconfirmed_about(group: &SocialDirectoryGroup) -> [String; 2] {
    let provider = uri_provider(&group.uri).unwrap_or_default();
    let channels = match group.channels.len() {
        0 => "What is kept of it stays".to_owned(),
        1 => "Its channel and its messages stay".to_owned(),
        n => format!("Its {n} channels and their messages stay"),
    };
    [
        format!(
            "{provider} won\u{2019}t let Postrinch read this group, so it can\u{2019}t tell \
             whether you\u{2019}re still in it. You may have left on another device or been \
             removed, or the group may be closed to outsiders now."
        ),
        format!("{channels} here until you remove it."),
    ]
}

/// The group's channels kept here, as the panel lists them.
pub fn channels_here(group: &SocialDirectoryGroup) -> String {
    if group.channels.is_empty() {
        return "None".to_owned();
    }
    let names: Vec<String> = group
        .channels
        .iter()
        .map(|c| {
            let name = postrinch_model::name_for_window(&c.name);
            format!("{} {name}", place_glyph(c))
        })
        .collect();
    names.join(", ")
}

/// The domain of the account's home provider.
fn home_of(account: &str) -> &str {
    account
        .rsplit_once('@')
        .map_or(account, |(_, domain)| domain)
}

#[cfg(test)]
#[path = "social_leave_tests.rs"]
mod tests;
