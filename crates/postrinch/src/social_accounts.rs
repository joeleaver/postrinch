//! Social accounts in Settings › Accounts (design/mockups/ofscp-add-account.html,
//! "Added" and "Needs to sign in"): listed with the mail accounts, each
//! with its profile, its provider, what it has, and the providers it is
//! connected to; signing out and removing one. Adding one and signing in
//! again are in `social_add`, the profile in `social_profile`.

use std::collections::{BTreeSet, HashMap};
use std::future::Future;

use postrinch_commands::{SocialAccountFacts, SocialAccountInfo};
use postrinch_social::{Revocation, Social};
use rinch::prelude::*;

use crate::loader::Request;
use crate::notice_board::{Attempt, Notice};
use crate::notice_object::Object;
use crate::social_add::SocialAddUi;
use crate::social_add_flow::{domain_of, shown_actor};
use crate::social_engine::SocialLive;
use crate::social_profile::ProfileUi;
use crate::social_said::{said, said_command};
use crate::state::{State, View};

/// A social account as Settings lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct SocialAccountRow {
    pub info: SocialAccountInfo,
    pub facts: SocialAccountFacts,
}

/// Settings' social accounts. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct SocialAccountsUi {
    /// Every social account, loaded with Settings' accounts.
    pub list: Signal<Vec<SocialAccountRow>>,
    /// The account whose page Settings shows, when it is a social one.
    pub shown: Signal<Option<String>>,
    /// The account "Sign out and remove" asks about.
    pub removing: Signal<Option<String>>,
    /// Bumped when an account's state or profile changed: the list loads
    /// again.
    pub reload: Signal<u64>,
    /// The providers each account is connected to, by actor lower-cased.
    pub connected: Signal<HashMap<String, BTreeSet<String>>>,
    /// Each account's own picture as a `data:` URL, by actor lower-cased,
    /// once fetched.
    pub avatars: Signal<HashMap<String, String>>,
    /// The add-account steps for a social account, and signing in again.
    pub add: SocialAddUi,
    /// The profile dialog.
    pub profile: ProfileUi,
}

impl SocialAccountsUi {
    pub fn new() -> Self {
        Self {
            list: Signal::new(Vec::new()),
            shown: Signal::new(None),
            removing: Signal::new(None),
            reload: Signal::new(0),
            connected: Signal::new(HashMap::new()),
            avatars: Signal::new(HashMap::new()),
            add: SocialAddUi::new(),
            profile: ProfileUi::new(),
        }
    }

    /// What the engine's events reload.
    pub fn live(self, state: State) -> SocialLive {
        SocialLive {
            changed: state.social.changed,
            accounts: self.reload,
            connected: self.connected,
            uploads: state.social.stream.uploads,
            sending: state.social.sending,
            people: state.social.people,
        }
    }

    /// The account Settings shows, when it is a social one still listed.
    pub fn shown_row(self) -> Option<SocialAccountRow> {
        let shown = self.shown.get()?;
        self.list.with(|list| {
            list.iter()
                .find(|r| r.info.actor.eq_ignore_ascii_case(&shown))
                .cloned()
        })
    }

    /// The providers `actor` is connected to now.
    pub fn connected_to(self, actor: &str) -> Vec<String> {
        self.connected.with(|c| {
            c.get(&actor.to_ascii_lowercase())
                .map(|of| of.iter().cloned().collect())
                .unwrap_or_default()
        })
    }

    /// An account was just added: Settings shows it.
    pub fn added(self, state: State, actor: &str) {
        // An agent kept it from before it was removed, if that removal
        // could not change the agents file: the person gives it again.
        state.forget_social_in_agents(actor);
        self.shown.set(Some(actor.to_owned()));
        self.changed(state);
    }

    /// An account changed here: Settings and Social load again.
    pub fn changed(self, state: State) {
        self.reload.update(|n| *n += 1);
        state.social.changed.update(|n| *n += 1);
    }

    /// Sign `actor` out of this computer and remove it, after "Sign out
    /// and remove" was confirmed.
    pub fn remove(self, state: State, actor: String) {
        let attempt = state
            .notice
            .start("remove a social account", Object::social_account(&actor));
        // Its call can't go on without it: left first, so the others see
        // one leave, and the account removed once the host heard (or after
        // a moment), as removing it revokes the key the leave is sent with.
        // (With sync off there is no engine, and no call.)
        let going = actor.clone();
        crate::call_join::account_going(state, &going, move || {
            self.removed_after_leaving(state, actor, attempt);
        });
    }

    /// Remove `actor`, its call left.
    fn removed_after_leaving(self, state: State, actor: String, attempt: Attempt) {
        let asked = actor.clone();
        if crate::actions::sync().is_none() {
            return attempt.failed("Groups and messages are off: sync is not running.");
        }
        on_engine(
            move |social: Social| async move { social.remove(&asked).await },
            move |answer| {
                if self
                    .shown
                    .get()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&actor))
                {
                    self.shown.set(None);
                }
                self.changed(state);
                // Its pictures and files, and the copies other programs were
                // given.
                state.close_full();
                state.social.pictures.forget(&actor);
                state.social.files.forget(&actor);
                if let Some(sync) = crate::actions::sync() {
                    crate::tidy::after_change(&sync.store, state);
                }
                // A removal that fails part way can leave no account to
                // try again with.
                let gone = crate::actions::sync()
                    .is_some_and(|sync| matches!(sync.store.social_account(&actor), Ok(None)));
                if gone {
                    // What was being written as it cannot be sent now.
                    let stream = &state.social.stream;
                    stream.composer.forget_account(&actor);
                    stream.thread_composer.forget_account(&actor);
                    state.forget_social_in_agents(&actor);
                }
                match removed_notice(&actor, answer, gone) {
                    Err(why) => attempt.failed(why),
                    Ok(removed) if removed.trouble => attempt.done_but(removed.text),
                    Ok(removed) => attempt.said(removed.text),
                }
            },
        );
    }
}

impl State {
    /// Keep Settings' accounts, mail and social, loaded while Settings is
    /// shown: again when sync changed the store, or a social account its
    /// state or profile.
    pub fn load_accounts(self, ask: impl Fn(Request) + 'static) {
        let reload = self.social.accounts.reload;
        self.social.accounts.load_avatars(self.social.faces);
        self.social.pictures.follow(self.social.accounts.connected);
        rinch::Effect::new(move || {
            self.revision.get();
            reload.get();
            if self.view.get() == View::Settings {
                ask(Request::Accounts);
            }
        });
    }
}

/// Every social account as Settings lists it, on the loader's thread.
pub fn rows(commands: &postrinch_commands::Commands) -> Result<Vec<SocialAccountRow>, String> {
    let infos = commands.social_accounts().map_err(|e| said_command(&e))?;
    infos
        .into_iter()
        .map(|info| {
            let facts = commands
                .social_account_facts(&info.actor)
                .map_err(|e| said_command(&e))?;
            Ok(SocialAccountRow { info, facts })
        })
        .collect()
}

/// What the person is told once `actor` was removed, or was not.
fn removed_notice(
    actor: &str,
    answer: Result<postrinch_social::SocialResult<postrinch_social::Removed>, String>,
    gone: bool,
) -> Result<Notice, String> {
    let who = shown_actor(actor);
    let removed = match answer.and_then(|r| r.map_err(|e| said(&e))) {
        Ok(removed) => removed,
        Err(e) if gone => {
            return Ok(Notice {
                text: format!(
                    "{who} is no longer on this computer, but removing it did not finish. {e}"
                ),
                trouble: true,
            });
        }
        Err(e) => return Err(format!("{who} could not be removed. {e}")),
    };
    Ok(match removed.revocation {
        Revocation::Revoked | Revocation::AlreadyGone => Notice {
            text: format!("{who} was signed out and removed from this computer."),
            trouble: false,
        },
        Revocation::Failed(why) => Notice {
            text: format!(
                "{who} was removed from this computer, but {} could not be told to forget its key. {why} Sign it out from another device.",
                domain_of(actor)
            ),
            trouble: true,
        },
    })
}

/// Run `work` with the engine on sync's runtime and hand its answer to
/// `done` on the window's thread. A task that ends without an answer (it
/// panicked) answers why. `false` when sync, and so the engine, is not
/// running.
pub(crate) fn on_engine<T, F>(
    work: impl FnOnce(Social) -> F,
    done: impl FnOnce(Result<T, String>) + Send + 'static,
) -> bool
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let Some(engine) = crate::actions::engine() else {
        return false;
    };
    let task = engine.runtime.spawn(work(engine.social));
    engine.runtime.spawn(async move {
        let answer = task.await.map_err(|e| {
            tracing::error!(error = %e, "engine work stopped without an answer");
            crate::social_said::STOPPED.to_owned()
        });
        rinch::run_on_main_thread(move || done(answer));
    });
    true
}

#[cfg(test)]
mod tests {
    use postrinch_social::{Removed, SocialError};

    use super::*;

    #[test]
    fn removing_says_whether_the_provider_forgot_the_key() {
        let revoked = removed_notice(
            "joe@forumall.app",
            Ok(Ok(Removed {
                revocation: Revocation::Revoked,
            })),
            false,
        );
        let revoked = revoked.unwrap();
        assert!(!revoked.trouble);
        assert!(revoked.text.starts_with("@joe@forumall.app was signed out"));
        let kept = removed_notice(
            "joe@forumall.app",
            Ok(Ok(Removed {
                revocation: Revocation::Failed("offline".into()),
            })),
            false,
        );
        let kept = kept.unwrap();
        assert!(kept.trouble);
        assert!(kept.text.contains("forumall.app could not be told"));
        let failed = removed_notice(
            "joe@forumall.app",
            Ok(Err(SocialError::NoAccount("joe@forumall.app".into()))),
            false,
        );
        assert!(failed.is_err());
        let part_way = removed_notice("joe@forumall.app", Err("no keyring".into()), true);
        let part_way = part_way.unwrap();
        assert!(part_way.trouble && part_way.text.contains("is no longer"));
    }
}
