//! The group panel's work (design/mockups/ofscp-joining.html, "Group
//! panel" and "Invite made"): the group's join requests, answered, and its
//! invites, made and revoked. What the provider holds is the truth, so
//! opening the panel asks it, and nothing is kept.

use std::collections::{HashMap, HashSet};
use std::future::Future;

use postrinch_social::{GroupInvite, MadeInvite, MakeInvite, PendingRequest, Social, SocialResult};
use rinch::batch;
use rinch::prelude::*;

use crate::notice_board::Attempt;
use crate::notice_object::{Object, Thing};
use crate::social_accounts::on_engine;
use crate::social_directory::{GroupAt, may_answer, may_manage};
use crate::social_join::{OFF, flat};
use crate::state::State;

/// What the form keeps for a choice that asks for nothing: no channel, a
/// member's role, no limit. Not empty, which the menus show as nothing
/// chosen.
pub const PLAIN: &str = "plain";

/// The choices of an invite's uses: what the form keeps, and what it says.
pub const USES: [(&str, &str); 4] = [
    (PLAIN, "No limit"),
    ("1", "1"),
    ("10", "10"),
    ("100", "100"),
];

/// The choices of when an invite expires: in how many days, and what it
/// says.
pub const EXPIRES: [(&str, &str); 4] = [
    (PLAIN, "Never"),
    ("1", "In a day"),
    ("7", "In a week"),
    ("30", "In 30 days"),
];

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The form that makes an invite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteForm {
    /// The channel it lands in, as a place id, or [`PLAIN`].
    pub channel: String,
    /// The role it gives, or [`PLAIN`] for a member's.
    pub role: String,
    /// How many times it may be used, or [`PLAIN`].
    pub uses: String,
    /// In how many days it expires, or [`PLAIN`].
    pub days: String,
}

impl Default for InviteForm {
    fn default() -> Self {
        Self {
            channel: PLAIN.to_owned(),
            role: PLAIN.to_owned(),
            uses: PLAIN.to_owned(),
            days: PLAIN.to_owned(),
        }
    }
}

impl InviteForm {
    /// The invite the form asks for, made at `now` (in milliseconds).
    pub fn make(&self, now: i64) -> MakeInvite {
        let given = |s: &String| (s != PLAIN).then(|| s.clone());
        MakeInvite {
            channel: given(&self.channel),
            role: given(&self.role),
            max_uses: self.uses.parse().ok(),
            expires_at: self.days.parse::<i64>().ok().map(|d| now + d * DAY_MS),
        }
    }

    /// What the invite asked for is, as a name for the attempt at making
    /// it: making the same invite again settles what making it came to
    /// before, and making another does not.
    fn name(&self) -> String {
        let Self {
            channel,
            role,
            uses,
            days,
        } = self;
        format!("new invite {channel} {role} {uses} {days}")
    }
}

/// The panel's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct InvitesUi {
    /// The group whose panel is open.
    pub open: Signal<Option<GroupAt>>,
    /// Its requests to join; `None` until they are read.
    pub requests: Signal<Option<Vec<PendingRequest>>>,
    /// Its invites; `None` until they are read.
    pub invites: Signal<Option<Vec<GroupInvite>>>,
    pub form: Signal<InviteForm>,
    /// The invite just made, by id, and its link, shown this once.
    pub link: Signal<Option<(String, String)>>,
    /// The link was copied.
    pub copied: Signal<bool>,
    /// An invite is being made, or a request or invite acted on.
    pub busy: Signal<bool>,
    pub trouble: Signal<Option<String>>,
    /// Each group's requests and invites, as last read or made, for the
    /// notices about one that is gone.
    pub requests_here: Signal<HashMap<GroupAt, HashSet<Thing>>>,
    pub invites_here: Signal<HashMap<GroupAt, HashSet<Thing>>>,
    /// Counts the panel's openings, so an answer to an earlier one is not
    /// shown in this one.
    turn: Signal<u64>,
}

impl InvitesUi {
    pub fn new() -> Self {
        Self {
            open: Signal::new(None),
            requests: Signal::new(None),
            invites: Signal::new(None),
            form: Signal::new(InviteForm::default()),
            link: Signal::new(None),
            copied: Signal::new(false),
            busy: Signal::new(false),
            trouble: Signal::new(None),
            requests_here: Signal::new(HashMap::new()),
            invites_here: Signal::new(HashMap::new()),
            turn: Signal::new(0),
        }
    }

    /// Close the panel. The link in it is a secret, so it is not kept.
    pub fn close(self) {
        self.show(None);
    }

    /// Show `group`'s panel afresh, or none.
    fn show(self, group: Option<GroupAt>) {
        batch(|| {
            self.open.set(group);
            self.requests.set(None);
            self.invites.set(None);
            self.form.set(InviteForm::default());
            self.link.set(None);
            self.copied.set(false);
            self.busy.set(false);
            self.trouble.set(None);
            self.turn.update(|t| *t += 1);
        });
    }

    /// How many times the panel has been opened or closed: an answer to
    /// what was asked in an earlier opening is not for this one.
    pub(crate) fn turn(self) -> u64 {
        self.turn.get()
    }

    /// Whether `group`'s panel is open.
    pub fn is_of(self, group: &GroupAt) -> bool {
        self.open.with(|open| open.as_ref() == Some(group))
    }

    /// Copy the new invite's link.
    pub fn copy_link(self) {
        let Some((_, link)) = self.link.get() else {
            return;
        };
        match rinch::clipboard::copy_text(&link) {
            Ok(()) => self.copied.set(true),
            Err(e) => self.trouble.set(Some(crate::social_said::logged(
                &e,
                "The link was not copied.",
            ))),
        }
    }

    /// Read something of the group for the panel: what comes is for it
    /// alone, so it is dropped if the panel was closed or opened again
    /// meanwhile. What fails is said in the panel.
    fn read<T, F>(self, work: impl FnOnce(Social) -> F, done: impl FnOnce(T) + Send + 'static)
    where
        T: Send + 'static,
        F: Future<Output = SocialResult<T>> + Send + 'static,
    {
        let turn = self.turn.get();
        let started = on_engine(work, move |answer| {
            if self.turn.get() != turn {
                return;
            }
            match flat(answer) {
                Ok(answer) => done(answer),
                Err(why) => self.trouble.set(Some(why)),
            }
        });
        if !started {
            self.trouble.set(Some(OFF.to_owned()));
        }
    }

    /// Do what the person asked for, and hand the answer to `done` with
    /// whether the panel it was asked in is still the one shown. What
    /// fails is said in that panel, or as what `attempt` came to once the
    /// panel is gone.
    fn act<T, F>(
        self,
        attempt: Attempt,
        work: impl FnOnce(Social) -> F,
        done: impl FnOnce(T, bool) + Send + 'static,
    ) where
        T: Send + 'static,
        F: Future<Output = SocialResult<T>> + Send + 'static,
    {
        let turn = self.turn.get();
        let started = on_engine(work, move |answer| {
            if let Some((answer, ours)) = self.acted(turn, attempt, flat(answer)) {
                done(answer, ours);
            }
        });
        if !started {
            self.busy.set(false);
            self.trouble.set(Some(OFF.to_owned()));
        }
    }

    /// What something asked for in the panel's `turn`th opening came to:
    /// its answer, and whether that panel is the one shown.
    fn acted<T>(self, turn: u64, attempt: Attempt, answer: Result<T, String>) -> Option<(T, bool)> {
        let ours = self.turn.get() == turn;
        if ours {
            self.busy.set(false);
        }
        match answer {
            Ok(answer) => {
                attempt.done();
                Some((answer, ours))
            }
            Err(why) if ours => {
                self.trouble.set(Some(why));
                None
            }
            Err(why) => {
                attempt.failed(why);
                None
            }
        }
    }

    /// The invites listed now, as `group`'s.
    fn invites_are_here(self, group: &GroupAt) {
        let here = self.invites.with(|invites| {
            let listed = invites.iter().flatten();
            listed
                .map(|i| Thing::invite(&group.account, &group.uri, &i.id))
                .collect()
        });
        self.invites_here.update(|lists| {
            lists.insert(group.clone(), here);
        });
    }

    /// `made` was made for `group`, whose panel is open: its link shows
    /// this once, and it heads the list. It is there whether or not the
    /// rest of the list has been read; a list not read yet says nothing of
    /// the others, so what is known of them is left as it was.
    fn made(self, group: &GroupAt, made: MadeInvite) {
        let here = Thing::invite(&group.account, &group.uri, &made.invite.id);
        batch(|| {
            self.link
                .set(Some((made.invite.id.clone(), made.link.url())));
            self.copied.set(false);
            self.invites.update(|invites| {
                let listed = invites.take().unwrap_or_default();
                *invites = Some(with_made(vec![made.invite], listed));
            });
            self.invites_here.update(|lists| {
                lists.entry(group.clone()).or_default().insert(here);
            });
        });
    }

    /// Start something the person asked for; `None` while another runs or
    /// no panel is open.
    fn start(self) -> Option<GroupAt> {
        let group = self.open.get().filter(|_| !self.busy.get())?;
        batch(|| {
            self.busy.set(true);
            self.trouble.set(None);
        });
        Some(group)
    }
}

/// The panel's group, as its attempts' object.
pub(crate) fn object(group: &GroupAt) -> Object {
    Object::group(&group.account, &group.uri).of(Thing::group(&group.account, &group.uri))
}

impl State {
    /// An attempt at answering a request to join, either way.
    fn answering(self, group: &GroupAt, request: &str) -> Attempt {
        let thing = Thing::join_request(&group.account, &group.uri, request);
        let of = object(group).part(request).of(thing);
        self.error.start("answer a request to join", of)
    }

    /// An attempt at making the invite `form` asks for: about the group
    /// and that invite, so another invite's answer says nothing of it.
    fn making_invite(self, group: &GroupAt, form: &InviteForm) -> Attempt {
        self.error
            .start("make an invite", object(group).part(&form.name()))
    }

    /// An attempt at revoking an invite, by its id: the link is a secret.
    fn revoking(self, group: &GroupAt, invite: &str) -> Attempt {
        let thing = Thing::invite(&group.account, &group.uri, invite);
        let of = object(group).part(invite).of(thing);
        self.error.start("revoke an invite", of)
    }

    /// ✎ on a group's row: open its panel, or close it when it is open.
    pub fn toggle_group_panel(self, group: &GroupAt) {
        let ui = self.social.join.invites;
        if ui.is_of(group) {
            ui.close();
            return;
        }
        let Some(listed) = self.social.join.group(group) else {
            return;
        };
        self.close_social_panel();
        ui.show(Some(group.clone()));
        if may_answer(&listed) {
            let (asked, at) = (group.clone(), group.clone());
            ui.read(
                move |social| async move { social.join_requests(&asked.account, &asked.uri).await },
                move |requests| {
                    self.asking_is(&at, &requests);
                    ui.requests.set(Some(requests));
                },
            );
        }
        if may_manage(&listed) {
            let (asked, at) = (group.clone(), group.clone());
            ui.read(
                move |social| async move { social.group_invites(&asked.account, &asked.uri).await },
                // One made while the list was read is in it already or is
                // put before it.
                move |read| {
                    ui.invites.update(|invites| {
                        let made = invites.take().unwrap_or_default();
                        *invites = Some(with_made(made, read));
                    });
                    ui.invites_are_here(&at);
                },
            );
        }
    }

    /// Approve or Refuse a request.
    pub fn answer_join_request(self, request: &str, approve: bool) {
        let ui = self.social.join.invites;
        let Some(group) = ui.start() else { return };
        let (id, at) = (request.to_owned(), group.clone());
        ui.act(
            self.answering(&group, request),
            move |social| async move {
                if approve {
                    social
                        .approve_join_request(&group.account, &group.uri, &id)
                        .await
                } else {
                    social
                        .deny_join_request(&group.account, &group.uri, &id)
                        .await
                }
                .map(|()| id)
            },
            move |id, ours| {
                self.asking_one_fewer(&at);
                if ours {
                    ui.requests.update(|requests| {
                        if let Some(requests) = requests {
                            requests.retain(|r| r.id != id);
                        }
                    });
                }
            },
        );
    }

    /// "Make an invite".
    pub fn make_group_invite(self) {
        let ui = self.social.join.invites;
        let Some(group) = ui.start() else { return };
        let form = ui.form.get();
        let invite = form.make(crate::dates::now().timestamp().as_millisecond());
        let at = group.clone();
        ui.act(
            self.making_invite(&group, &form),
            move |social| async move { social.make_invite(&group.account, &group.uri, invite).await },
            move |made, ours| {
                if ours {
                    ui.made(&at, made);
                }
            },
        );
    }

    /// Revoke an invite. The link of one just made is not shown any more:
    /// it no longer works.
    pub fn revoke_group_invite(self, invite: &str) {
        let ui = self.social.join.invites;
        let Some(group) = ui.start() else { return };
        let id = invite.to_owned();
        ui.act(
            self.revoking(&group, invite),
            move |social| async move {
                social
                    .revoke_invite(&group.account, &group.uri, &id)
                    .await
                    .map(|()| id)
            },
            move |id, ours| {
                if !ours {
                    return;
                }
                batch(|| {
                    if ui
                        .link
                        .with(|l| l.as_ref().is_some_and(|(of, _)| *of == id))
                    {
                        ui.link.set(None);
                    }
                    ui.invites.update(|invites| {
                        if let Some(invites) = invites {
                            invites.retain(|i| i.id != id);
                        }
                    });
                });
            },
        );
    }
}

/// `made` before `listed`, each invite once.
fn with_made(made: Vec<GroupInvite>, listed: Vec<GroupInvite>) -> Vec<GroupInvite> {
    let others: Vec<GroupInvite> = listed
        .into_iter()
        .filter(|i| made.iter().all(|m| m.id != i.id))
        .collect();
    made.into_iter().chain(others).collect()
}

#[cfg(test)]
#[path = "social_invites_tests.rs"]
mod tests;
