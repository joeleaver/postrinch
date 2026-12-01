//! Joining groups in the window (design/mockups/ofscp-joining.html;
//! docs/ofscp.md "Joining"): All channels' groups and filter, joining one
//! or asking to, "Join with a link…", and the banner once in. The engine
//! does the joining; the group panel (invites, requests) is in
//! `social_invites`.

use std::collections::{HashMap, HashSet};

use postrinch_commands::{ALL_CHANNELS, SocialDirectoryGroup};
use postrinch_social::{InviteLink, JoinAnswer, Joined, SocialError, SocialResult};
use postrinch_store::{GroupRef, PlaceRef};
use rinch::prelude::*;
use rinch::{Effect, batch, untracked};

use crate::social_accounts::on_engine;
use crate::social_ask::AskNote;
use crate::social_directory::{GroupAt, Landed, may_answer};
use crate::social_edit::SocialEdit;
use crate::social_invites::InvitesUi;
use crate::state::{State, View};

/// Said when the engine is not running.
pub(crate) const OFF: &str = "Groups and messages are off: sync is not running.";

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
        batch(|| {
            link.trouble.set(None);
            link.busy.set(true);
        });
        let started = on_engine(
            move |social| async move { social.redeem_invite(&account, &invite).await },
            move |answer| {
                let ours = link.turn.get() == turn;
                match flat(answer) {
                    Ok(joined) => {
                        if ours {
                            link.close();
                        }
                        self.joined(joined);
                    }
                    Err(why) if ours => batch(|| {
                        link.busy.set(false);
                        link.trouble.set(Some(why));
                    }),
                    Err(why) => self.say_trouble(why),
                }
            },
        );
        if !started {
            batch(|| {
                link.busy.set(false);
                link.trouble.set(Some(OFF.to_owned()));
            });
        }
    }

    /// Join, on the row of a group open to anyone.
    pub fn join_social_group(self, at: &GroupAt) {
        self.join_saying(at, None, move |why| self.say_trouble(why));
    }

    /// Join `at`, or ask to with `message`; `failed` is told what the
    /// person is to hear when that does not work.
    pub(crate) fn join_saying(
        self,
        at: &GroupAt,
        message: Option<String>,
        failed: impl Fn(String) + Clone + Send + 'static,
    ) {
        let ui = self.social.join;
        if ui.busy.with(|b| b.contains(at)) {
            return;
        }
        ui.busy.update(|b| {
            b.insert(at.clone());
        });
        let (asked, done, told) = (at.clone(), at.clone(), failed.clone());
        let started = on_engine(
            move |social| async move {
                social
                    .join_group(&asked.account, &asked.uri, message.as_deref())
                    .await
            },
            move |answer| {
                ui.busy.update(|b| {
                    b.remove(&done);
                });
                match flat(answer) {
                    Ok(answer) => {
                        self.close_ask(&done);
                        match answer {
                            JoinAnswer::Joined(joined) => self.joined(joined),
                            JoinAnswer::Asked { .. } => self.bump_social(),
                        }
                    }
                    Err(why) => told(why),
                }
            },
        );
        if !started {
            ui.busy.update(|b| {
                b.remove(at);
            });
            failed(OFF.to_owned());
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
    }

    /// Open a channel from All channels.
    pub fn open_directory_channel(self, place: PlaceRef) {
        self.open_social_view(ALL_CHANNELS);
        self.choose_social_tab(Some(place));
    }

    /// The banner's "Add to a view…": the view panel on `view`, or on a new
    /// one named after the group for none, with the group in it. Save keeps
    /// it.
    pub fn add_landed_to_view(self, view: Option<&str>) {
        let Some(landed) = self.social.join.landed.get() else {
            return;
        };
        let group = GroupRef {
            account: landed.group.account.clone(),
            uri: landed.group.uri.clone(),
        };
        let name = self.social.join.group(&landed.group).map(|g| g.name);
        let mut edit = match view {
            None => {
                let mut edit = SocialEdit::new_view();
                edit.draft.name = name.filter(|n| *n != group.uri).unwrap_or_default();
                edit
            }
            Some(id) => {
                let entry = self
                    .social
                    .views
                    .with(|v| v.iter().find(|e| e.view.id == id).cloned());
                match entry {
                    Some(entry) => SocialEdit::of(&entry),
                    None => return,
                }
            }
        };
        edit.add_group(group);
        batch(|| {
            match view {
                Some(id) => self.open_social_view(id),
                None => self.social.join.adding.set(false),
            }
            self.social.edit.set(Some(edit));
        });
    }

    /// Something asked of the engine failed, outside any dialog.
    pub(crate) fn say_trouble(self, why: String) {
        self.error.start("join", "").failed(why);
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
                Ok(requests) => self.asking_is(&at, requests.len()),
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

    /// `n` people ask to join `at`.
    pub(crate) fn asking_is(self, at: &GroupAt, n: usize) {
        self.social.join.asking.update(|asking| {
            asking.insert(at.clone(), n);
        });
    }
}

/// The engine's answer, or what the person is told of why there is none.
pub(crate) fn flat<T>(answer: Result<SocialResult<T>, String>) -> Result<T, String> {
    answer.and_then(|r| r.map_err(|e| trouble(&e)))
}

/// What the person is told of `error`.
pub fn trouble(error: &SocialError) -> String {
    match error {
        SocialError::InviteUsedUp => {
            "This invite has been used up. Ask whoever sent it for a new one.".to_owned()
        }
        SocialError::InviteNotValid => {
            "This invite has expired or was revoked. Ask whoever sent it for a new one.".to_owned()
        }
        SocialError::InviteOnly { .. } => "This group takes members by invite only.".to_owned(),
        SocialError::JoinRefused { detail, .. } => match detail {
            Some(detail) => format!("This group does not let you join: {detail}"),
            None => "This group does not let you join.".to_owned(),
        },
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_invite_says_what_to_do() {
        assert_eq!(
            trouble(&SocialError::InviteUsedUp),
            "This invite has been used up. Ask whoever sent it for a new one."
        );
        assert!(trouble(&SocialError::InviteNotValid).contains("expired or was revoked"));
    }

    #[test]
    fn a_refused_join_does_not_show_the_groups_uri() {
        let group = "https://far.example/api/groups/g1".to_owned();
        let refused = SocialError::JoinRefused {
            group: group.clone(),
            detail: Some("banned".into()),
        };
        assert_eq!(
            trouble(&refused),
            "This group does not let you join: banned"
        );
        assert!(!trouble(&SocialError::InviteOnly { group }).contains("https"));
    }

    #[test]
    fn closing_the_dialog_forgets_the_link() {
        let link = JoinUi::new().link;
        link.open.set(true);
        link.typed("https://sonic.example/invite/tok".into());
        assert_eq!(link.invite().unwrap().provider(), "sonic.example");
        let turn = link.turn.get();
        link.close();
        assert!(!link.open.get());
        assert_eq!(link.text.get(), "");
        assert_ne!(
            link.turn.get(),
            turn,
            "an answer on its way is not this dialog's"
        );
    }
}
