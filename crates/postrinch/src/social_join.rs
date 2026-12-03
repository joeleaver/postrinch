//! Joining groups in the window (design/mockups/ofscp-joining.html;
//! docs/ofscp.md "Joining"): All channels' groups and filter, joining one
//! or asking to, "Join with a link…", and the banner once in. The engine
//! does the joining; the group panel (invites, requests) is in
//! `social_invites`, and its way out in `social_leave`.

use std::collections::{HashMap, HashSet};

use postrinch_commands::{ALL_CHANNELS, SocialDirectoryGroup};
use postrinch_social::{InviteLink, JoinAnswer, Joined, PendingRequest, SocialError, SocialResult};
use postrinch_store::{GroupRef, PlaceRef};
use rinch::prelude::*;
use rinch::{Effect, batch, untracked};

use crate::notice_board::Attempt;
use crate::notice_object::{Object, Thing};
use crate::social_accounts::on_engine;
use crate::social_ask::AskNote;
use crate::social_directory::{GroupAt, Landed, may_answer};
use crate::social_edit::SocialEdit;
use crate::social_invites::InvitesUi;
use crate::social_leave::LeaveUi;
use crate::state::{State, View};

/// Said when the engine is not running.
pub(crate) const OFF: &str = "Groups and messages are off: sync is not running.";

/// Joining by link, as its notices name it.
const JOIN_BY_LINK: &str = "join by link";

/// Joining's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct JoinUi {
    /// Every group the accounts know, loaded while All channels is open;
    /// `None` until it first is.
    pub groups: Signal<Option<Vec<SocialDirectoryGroup>>>,
    /// The social accounts, as "Join as" offers them.
    pub accounts: Signal<Vec<String>>,
    /// What is typed in the filter.
    pub filter: Signal<String>,
    /// How many ask to join each group whose requests the person answers.
    pub asking: Signal<HashMap<GroupAt, usize>>,
    /// The notes open under groups asked to join, not yet sent or refused.
    pub notes: Signal<HashMap<GroupAt, AskNote>>,
    /// The note just opened, whose text box is to take focus once it is
    /// built.
    pub note_opened: Signal<Option<GroupAt>>,
    /// Groups being joined now.
    pub busy: Signal<HashSet<GroupAt>>,
    /// What was joined last, for the banner.
    pub landed: Signal<Option<Landed>>,
    /// The banner's "Add to a view…" menu is open.
    pub adding: Signal<bool>,
    pub link: LinkUi,
    pub invites: InvitesUi,
    pub leave: LeaveUi,
}

/// "Join with a link…".
#[derive(Clone, Copy)]
pub struct LinkUi {
    pub open: Signal<bool>,
    pub text: Signal<String>,
    /// The account to join as.
    pub account: Signal<String>,
    pub busy: Signal<bool>,
    pub trouble: Signal<Option<String>>,
    /// Counts the dialog's openings, so an answer to an earlier one is not
    /// shown in this one.
    turn: Signal<u64>,
}

impl JoinUi {
    pub fn new() -> Self {
        Self {
            groups: Signal::new(None),
            accounts: Signal::new(Vec::new()),
            filter: Signal::new(String::new()),
            asking: Signal::new(HashMap::new()),
            notes: Signal::new(HashMap::new()),
            note_opened: Signal::new(None),
            busy: Signal::new(HashSet::new()),
            landed: Signal::new(None),
            adding: Signal::new(false),
            link: LinkUi {
                open: Signal::new(false),
                text: Signal::new(String::new()),
                account: Signal::new(String::new()),
                busy: Signal::new(false),
                trouble: Signal::new(None),
                turn: Signal::new(0),
            },
            invites: InvitesUi::new(),
            leave: LeaveUi::new(),
        }
    }

    /// The group `at`, as All channels lists it.
    pub fn group(self, at: &GroupAt) -> Option<SocialDirectoryGroup> {
        self.groups.with(|groups| {
            groups
                .iter()
                .flatten()
                .find(|g| at.is(&g.account, &g.uri))
                .cloned()
        })
    }
}

impl LinkUi {
    /// The invite the text names, once it names one.
    pub fn invite(self) -> Option<InviteLink> {
        self.text.with(|t| InviteLink::parse(t))
    }

    /// The text changed: what was wrong with the last one is not with this.
    pub fn typed(self, text: String) {
        batch(|| {
            self.text.set(text);
            self.trouble.set(None);
        });
    }

    /// Joining did not work, and the dialog says why.
    fn refused(self, why: String) {
        batch(|| {
            self.busy.set(false);
            self.trouble.set(Some(why));
        });
    }

    /// Close the dialog. The link in it is a secret, so it is not kept.
    pub fn close(self) {
        batch(|| {
            self.open.set(false);
            self.text.set(String::new());
            self.trouble.set(None);
            self.busy.set(false);
            self.turn.update(|t| *t += 1);
        });
    }
}

/// Whether the open view is All channels, listing its groups rather than
/// showing a channel opened from it.
pub fn browsing(state: State) -> bool {
    state.social.open.get() == ALL_CHANNELS && state.social.open_tab().is_none()
}

impl State {
    /// "Join with a link…": open the dialog.
    pub fn open_join_link(self) {
        let link = self.social.join.link;
        let accounts = self.social.join.accounts.get();
        link.close();
        batch(|| {
            if !accounts.contains(&link.account.get()) {
                link.account
                    .set(accounts.into_iter().next().unwrap_or_default());
            }
            link.open.set(true);
        });
    }

    /// The dialog's Join: redeem the invite as the account chosen.
    pub fn join_by_link(self) {
        let link = self.social.join.link;
        let account = link.account.get();
        let Some(invite) = link.invite().filter(|_| !link.busy.get()) else {
            return;
        };
        if account.is_empty() {
            return;
        }
        let turn = link.turn.get();
        let attempt = self.joining_by_link(&account, &invite);
        batch(|| {
            link.trouble.set(None);
            link.busy.set(true);
        });
        let redeemed = invite.clone();
        let started = on_engine(
            move |social| async move { social.redeem_invite(&account, &redeemed).await },
            move |answer| {
                self.redeemed(turn, attempt, redeem_answer(answer, &invite));
            },
        );
        if !started {
            link.refused(OFF.to_owned());
        }
    }

    /// An attempt at joining by `invite` as `account`. It is about that
    /// link, so another link's answer neither settles nor hides its own;
    /// named by the link's fingerprint, as the link is a secret.
    fn joining_by_link(self, account: &str, invite: &InviteLink) -> Attempt {
        let link = format!("link {}", invite.fingerprint());
        let of = Object::social_account(account).part(&link);
        self.error.start(JOIN_BY_LINK, of)
    }

    /// The invite of the dialog's `turn`th opening was redeemed, or why
    /// not: said in the dialog, or by the window once that was closed.
    fn redeemed(self, turn: u64, attempt: Attempt, answer: Result<Joined, String>) {
        let link = self.social.join.link;
        let ours = link.turn.get() == turn;
        match answer {
            Ok(joined) => {
                attempt.done();
                if ours {
                    link.close();
                }
                self.joined(joined);
            }
            Err(why) if ours => link.refused(why),
            Err(why) => attempt.failed(why),
        }
    }

    /// Join `at`, or ask to with `message`. Why that does not work is said
    /// in the group's note where it can be seen, and otherwise by the
    /// window, until the account is in the group or has asked.
    pub fn join_social_group(self, at: &GroupAt, message: Option<String>) {
        let ui = self.social.join;
        if ui.busy.with(|b| b.contains(at)) {
            return;
        }
        let attempt = self.joining(at);
        ui.busy.update(|b| {
            b.insert(at.clone());
        });
        if crate::actions::sync().is_none() {
            return self.join_answered(at, attempt, Err(OFF.to_owned()));
        }
        let (asked, at) = (at.clone(), at.clone());
        on_engine(
            move |social| async move {
                social
                    .join_group(&asked.account, &asked.uri, message.as_deref())
                    .await
            },
            move |answer| self.join_answered(&at, attempt, flat(answer)),
        );
    }

    /// An attempt at joining `at`, or asking to.
    fn joining(self, at: &GroupAt) -> Attempt {
        let group = Object::group(&at.account, &at.uri).of(Thing::unjoined(&at.account, &at.uri));
        self.error.start("join a group", group)
    }

    /// What joining `at`, or asking to, came to.
    fn join_answered(self, at: &GroupAt, attempt: Attempt, answer: Result<JoinAnswer, String>) {
        self.social.join.busy.update(|b| {
            b.remove(at);
        });
        match answer {
            Ok(answer) => {
                attempt.done();
                self.close_ask(at);
                match answer {
                    JoinAnswer::Joined(joined) => self.joined(joined),
                    JoinAnswer::Asked { .. } => self.bump_social(),
                }
            }
            Err(why) => {
                if !self.ask_refused(at, &why) {
                    attempt.failed(why);
                }
            }
        }
    }

    /// In: All channels lists the group among the person's, and the banner
    /// says so.
    fn joined(self, joined: Joined) {
        batch(|| {
            self.social.join.landed.set(Some(Landed {
                group: GroupAt {
                    account: joined.account,
                    uri: joined.group,
                },
                channel: joined.channel,
            }));
            self.social.join.adding.set(false);
            self.social.join.leave.farewell.set(None);
            self.bump_social();
        });
    }

    /// Another view is opened: the group panel closes, and the banner has
    /// said what it had to.
    pub(crate) fn leave_joining(self) {
        let ui = self.social.join;
        ui.invites.close();
        ui.adding.set(false);
        ui.landed.set(None);
        ui.leave.farewell.set(None);
    }

    /// Open a channel from All channels.
    pub fn open_directory_channel(self, place: PlaceRef) {
        self.open_social_view(ALL_CHANNELS);
        self.choose_social_tab(Some(place));
    }

    /// The banner's "Add to a view…": the group is put in `view`, or in a
    /// new one named after it for none, and the view panel opens on that.
    /// A group not known by name leaves the new view to be named.
    pub fn add_landed_to_view(self, view: Option<&str>) {
        let Some(landed) = self.social.join.landed.get() else {
            return;
        };
        let group = GroupRef {
            account: landed.group.account.clone(),
            uri: landed.group.uri.clone(),
        };
        let name = self.social.join.group(&landed.group).map(|g| g.name);
        self.close_social_panel();
        let edit = match view {
            None => SocialEdit::new_view(),
            Some(id) => match self.stored_social_view(id) {
                Some(entry) => SocialEdit::of(&entry),
                None => return,
            },
        };
        let new = edit.is_new();
        batch(|| {
            match view {
                Some(id) => self.open_social_view(id),
                None => self.social.join.adding.set(false),
            }
            self.social.edit.set(Some(edit));
        });
        self.change_social_edit(|e| {
            if new {
                e.draft.name = name
                    .filter(|n| *n != group.uri)
                    .map(|n| postrinch_model::plain_name(&n))
                    .unwrap_or_default();
            }
            e.add_group(group);
        });
        self.keep_social_edit();
    }

    /// Keep how many ask to join each group whose requests the person
    /// answers, while All channels is open: asked of the groups' providers
    /// when it opens and whenever its groups load again with others to ask.
    /// A provider that does not answer leaves its count as it was.
    pub fn count_social_asking(self) {
        let ui = self.social.join;
        let wanted = Memo::new(move || {
            if self.view.get() != View::Social || self.social.open.get() != ALL_CHANNELS {
                return None;
            }
            ui.groups.with(|groups| {
                groups.as_ref().map(|groups| {
                    groups
                        .iter()
                        .filter(|g| may_answer(g))
                        .map(GroupAt::of)
                        .collect::<Vec<_>>()
                })
            })
        });
        Effect::new(move || {
            let Some(wanted) = wanted.get() else { return };
            untracked(|| {
                ui.asking
                    .update(|asking| asking.retain(|at, _| wanted.contains(at)));
                for at in wanted {
                    self.count_asking_of(at);
                }
            });
        });
    }

    /// Ask `at`'s provider how many ask to join it.
    fn count_asking_of(self, at: GroupAt) {
        let asked = at.clone();
        // Not running is said elsewhere: the row shows without its count.
        on_engine(
            move |social| async move { social.join_requests(&asked.account, &asked.uri).await },
            move |answer| match flat(answer) {
                Ok(requests) => self.asking_is(&at, &requests),
                Err(why) => tracing::debug!(group = %at.uri, why, "join requests not counted"),
            },
        );
    }

    /// A request to join `at` was answered.
    pub(crate) fn asking_one_fewer(self, at: &GroupAt) {
        self.social.join.asking.update(|asking| {
            if let Some(n) = asking.get_mut(at) {
                *n = n.saturating_sub(1);
            }
        });
    }

    /// `requests` to join `at` wait for an answer.
    pub(crate) fn asking_is(self, at: &GroupAt, requests: &[PendingRequest]) {
        let ui = self.social.join;
        let here = requests
            .iter()
            .map(|r| Thing::join_request(&at.account, &at.uri, &r.id))
            .collect();
        batch(|| {
            ui.asking.update(|asking| {
                asking.insert(at.clone(), requests.len());
            });
            ui.invites.requests_here.update(|lists| {
                lists.insert(at.clone(), here);
            });
        });
    }
}

/// The engine's answer, or what the person is told of why there is none.
pub(crate) fn flat<T>(answer: Result<SocialResult<T>, String>) -> Result<T, String> {
    answer.and_then(|r| r.map_err(|e| trouble(&e)))
}

/// [`flat`] of redeeming `invite`, whose link is a secret: no words keep it.
fn redeem_answer<T>(
    answer: Result<SocialResult<T>, String>,
    invite: &InviteLink,
) -> Result<T, String> {
    flat(answer).map_err(|why| invite.kept_out_of(&why))
}

/// What the person is told of `error`.
pub fn trouble(error: &SocialError) -> String {
    postrinch_social::said(error)
}

#[cfg(test)]
#[path = "social_join_tests.rs"]
mod tests;
