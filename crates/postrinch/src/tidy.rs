//! Clearing what the window keeps outside the store for an account that is
//! removed: the copies of its mail given to other programs, what the
//! settings file says of it, and agents' leave to use it (mail accounts by
//! the store's record of removals, social ones by what is here).
//!
//! It follows the store's record of removals, so what could not be cleared
//! at the removal (one the command line made, or one that stopped half way)
//! is at the next start. A store that has removed nothing has no record,
//! and then nothing but copies is looked at.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::mpsc;

use postrinch_agents::Agents;
use postrinch_commands::{Opened, followed};
use postrinch_model::EmailAddress;
use postrinch_store::{Removed, Store, StoreResult, person_mark, social_account_key};

use crate::appearance::Settings;
use crate::state::State;

/// What is gone, as the settings and the agents may still name it.
struct Gone {
    /// What the store's record says was removed, whether or not it was
    /// added again since: that starts with nothing it had, above all no
    /// agent that was let see it.
    removed: Vec<Removed>,
    /// Every account whose key is not among these is gone too: versions
    /// that kept no record removed some.
    only: Option<HashSet<String>>,
    /// Whom mail that is still here is from or to.
    people: HashSet<String>,
    /// Whether no account is here.
    none_here: bool,
}

impl Gone {
    fn of(store: &Store, removed: Vec<Removed>, leftovers: bool) -> StoreResult<Gone> {
        let accounts = store.accounts()?;
        Ok(Gone {
            removed,
            none_here: accounts.is_empty(),
            only: leftovers.then(|| accounts.iter().map(|a| a.address.key()).collect()),
            people: store.known_people()?,
        })
    }

    /// Whether the settings' word of an account is one that is gone's. One
    /// added again has its own once they were cleared.
    fn in_settings(&self, key: &str) -> bool {
        self.removed
            .iter()
            .any(|r| !r.settings_cleared && r.key == key)
            || self.unrecorded(key)
    }

    fn for_agents(&self, key: &str) -> bool {
        self.removed.iter().any(|r| r.key == key) || self.unrecorded(key)
    }

    fn unrecorded(&self, key: &str) -> bool {
        self.only.as_ref().is_some_and(|here| !here.contains(key))
    }

    /// Whether the mail someone was known by is gone: that of a removed
    /// account alone named them, or no account is here. Not someone whose
    /// mail just is not here, as while an account that stays is read anew.
    fn sender(&self, key: &str) -> bool {
        let mark = person_mark(key);
        let was_its = |r: &Removed| !r.settings_cleared && r.people.contains(&mark);
        self.none_here || (!self.people.contains(key) && self.removed.iter().any(was_its))
    }

    /// Whether a view's key is that of a view of one account's own (as
    /// `inbox:me@example.org`) that is gone.
    fn view(&self, key: &str) -> bool {
        followed(key).is_some()
            && key
                .split_once(':')
                .is_some_and(|(_, account)| self.in_settings(account))
    }

    /// Whether a calendar's key (`calendar_ui::hide_key`) is one of an
    /// account's that is gone.
    fn calendar(&self, key: &str) -> bool {
        key.split_once('\u{1f}')
            .is_some_and(|(account, _)| self.in_settings(account))
    }

    /// Take what is gone out of the settings.
    fn clear(&self, settings: &mut Settings) {
        settings.pictures_from.retain(|s| !self.sender(s));
        settings.hidden_calendars.retain(|c| !self.calendar(c));
        let keep = |map: &mut BTreeMap<String, bool>, gone: &dyn Fn(&str) -> bool| {
            map.retain(|key, _| !gone(key));
        };
        keep(&mut settings.view_tree, &|k| self.view(k));
        keep(&mut settings.notices.views, &|k| self.view(k));
        keep(&mut settings.notices.calendars, &|k| self.calendar(k));
    }
}

/// Finish the removals that stopped half way, and clear what they and
/// earlier versions left, on a thread of its own.
pub fn start(store: &Store, state: State) {
    run(store, move |store| {
        match store.finish_removals() {
            Ok(0) => {}
            Ok(n) => tracing::info!("finished removing {n} accounts"),
            Err(e) => tracing::warn!("finishing the removal of an account: {e}"),
        }
        let leftovers = store.clear_leftovers().unwrap_or_else(|e| {
            tracing::warn!("clearing what removed accounts left: {e}");
            false
        });
        tidy(store, state, leftovers);
        forget_absent_social(store, state);
    });
}

/// Take from the agents file the social accounts that are not here, on the
/// window's thread, where agents are changed.
fn forget_absent_social(store: &Store, state: State) {
    let here: HashSet<String> = match store.social_accounts() {
        Ok(accounts) => accounts
            .iter()
            .map(|a| social_account_key(&a.actor))
            .collect(),
        Err(e) => {
            tracing::warn!("reading the social accounts, to clear agents of removed ones: {e}");
            return;
        }
    };
    rinch::run_on_main_thread(move || state.forget_absent_social_in_agents(&here));
}

/// Clear what is kept outside the store for an account now removed, or of
/// one just added what it had before, on a thread of its own: before the
/// person sets anything for it that the next start would clear.
pub fn after_change(store: &Store, state: State) {
    run(store, move |store| tidy(store, state, false));
}

fn run(store: &Store, work: impl FnOnce(&Store) + Send + 'static) {
    let store = store.clone();
    let spawned = std::thread::Builder::new()
        .name("tidy".into())
        .spawn(move || work(&store));
    if let Err(e) = spawned {
        tracing::warn!("cannot clear what removed accounts left: {e}");
    }
}

/// Clear what is kept outside the store for accounts that are removed.
/// Waits for the window's thread, so not on that or one whose end is
/// waited for when the window closes. `leftovers`: also what
/// removals by versions that kept no record left.
fn tidy(store: &Store, state: State, leftovers: bool) {
    let files = sweep(store, leftovers).unwrap_or_else(|e| {
        tracing::warn!("deleting the copies of removed accounts' mail: {e}");
        false
    });
    if let Err(e) = tidy_settings(store, state, leftovers, files) {
        tracing::warn!("clearing removed accounts from the settings: {e}");
    }
}

/// Delete the copies of removed accounts' mail. Returns whether all of
/// them went.
fn sweep(store: &Store, leftovers: bool) -> std::io::Result<bool> {
    let opened = Opened::of(store)?;
    let mut left = opened.sweep()?;
    if leftovers {
        left += opened.sweep_old(&std::env::temp_dir())?;
    }
    if left > 0 {
        tracing::warn!("{left} copies of removed mail are in use: deleted at a later start");
    }
    Ok(left == 0)
}

fn tidy_settings(store: &Store, state: State, leftovers: bool, files: bool) -> StoreResult<()> {
    let removed = store.removed_accounts()?;
    if removed.is_empty() && !leftovers {
        return Ok(());
    }
    let gone = Gone::of(store, removed.clone(), leftovers)?;
    // On the window's thread, where the settings and agents are changed, so
    // neither change writes over the other.
    let (done, answer) = mpsc::channel();
    rinch::run_on_main_thread(move || {
        let _ = done.send(state.forget(&gone));
    });
    // The window closed first: at the next start.
    let Ok(forgot) = answer.recv() else {
        return Ok(());
    };
    settle(store, &removed, &forgot)?;
    for failed in [&forgot.settings, &forgot.agents] {
        if let Err(e) = failed {
            tracing::warn!("clearing what is kept of removed accounts: {e}");
            return Ok(());
        }
    }
    if leftovers && files {
        store.leftovers_tidied()?;
    }
    Ok(())
}

/// What came of clearing the settings, and the agents. Each by itself: an
/// agents file that cannot be read for long must not have the settings
/// cleared again each time, when they may be those of the account added
/// again.
struct Forgot {
    settings: Result<(), String>,
    agents: Result<(), String>,
}

/// Note in the store what is done. Copies are looked for at every start:
/// no record of them is needed.
fn settle(store: &Store, removed: &[Removed], forgot: &Forgot) -> StoreResult<()> {
    for removed in removed {
        match (&forgot.settings, &forgot.agents) {
            (Ok(()), Ok(())) => store.removal_tidied(removed)?,
            (Ok(()), Err(_)) => store.removal_settings_tidied(removed)?,
            // Agents are looked at again with them: a leave given since to
            // one added again goes too, which is the safe way to be wrong.
            (Err(_), _) => {}
        }
    }
    Ok(())
}

fn forget_in_agents(path: &Path, gone: &Gone) -> Result<bool, String> {
    let mut agents = Agents::load(path).map_err(|e| e.to_string())?;
    let gone = |a: &EmailAddress| gone.for_agents(&a.key());
    agents.forget_accounts(gone).map_err(|e| e.to_string())
}

impl State {
    fn forget(self, gone: &Gone) -> Forgot {
        Forgot {
            settings: self.forget_in_settings(gone),
            agents: match Agents::default_path() {
                Some(path) => forget_in_agents(&path, gone).map(|changed| {
                    if changed {
                        self.load_agents();
                    }
                }),
                None => Ok(()),
            },
        }
    }

    fn forget_in_settings(self, gone: &Gone) -> Result<(), String> {
        let mut settings = Settings::load();
        let before = settings.clone();
        gone.clear(&mut settings);
        if settings == before {
            return Ok(());
        }
        settings.save()?;
        self.pictures_from
            .set(settings.pictures_from.iter().cloned().collect());
        self.calendar
            .hidden
            .set(settings.hidden_calendars.iter().cloned().collect());
        self.view_tree.set(settings.view_tree.clone());
        self.notices.prefs.set(settings.notices);
        Ok(())
    }
}

#[cfg(test)]
#[path = "tidy_tests.rs"]
mod tests;
