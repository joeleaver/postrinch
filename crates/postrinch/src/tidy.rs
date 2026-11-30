//! Clearing what the window keeps outside the store for an account that is
//! removed: the copies of its mail given to other programs, what the
//! settings file says of it, and agents' leave to use it.
//!
//! It follows the store's record of removals, so what could not be cleared
//! at the removal (one the command line made, or one that stopped half way)
//! is at the next start. A store that has removed nothing has no record,
//! and then nothing but copies is looked at.

use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc;

use postrinch_agents::Agents;
use postrinch_commands::{Opened, followed};
use postrinch_model::EmailAddress;
use postrinch_store::{Store, StoreResult};

use crate::appearance::Settings;
use crate::state::State;

/// What is gone, as the settings and the agents may still name it.
struct Gone {
    /// Keys of accounts removed, as the store's record says.
    removed: Vec<String>,
    /// Every account whose key is not among these is gone too: versions
    /// that kept no record removed some.
    only: Option<HashSet<String>>,
    /// Whom mail that is still here is from or to.
    people: HashSet<String>,
}

impl Gone {
    /// `removed` whether or not it was added again since: it then starts
    /// with nothing it had, above all no agent that was let see it.
    fn of(store: &Store, removed: &[(String, u32)], leftovers: bool) -> StoreResult<Gone> {
        let here = || -> StoreResult<HashSet<String>> {
            Ok(store.accounts()?.iter().map(|a| a.address.key()).collect())
        };
        Ok(Gone {
            removed: removed.iter().map(|(key, _)| key.clone()).collect(),
            only: leftovers.then(here).transpose()?,
            people: store.known_people()?,
        })
    }

    fn account(&self, key: &str) -> bool {
        self.removed.iter().any(|r| r == key)
            || self.only.as_ref().is_some_and(|here| !here.contains(key))
    }

    /// Whether a view's key is that of a view of one account's own (as
    /// `inbox:me@example.org`) that is gone.
    fn view(&self, key: &str) -> bool {
        followed(key).is_some()
            && key
                .split_once(':')
                .is_some_and(|(_, account)| self.account(account))
    }

    /// Whether a calendar's key (`calendar_ui::hide_key`) is one of an
    /// account's that is gone.
    fn calendar(&self, key: &str) -> bool {
        key.split_once('\u{1f}')
            .is_some_and(|(account, _)| self.account(account))
    }

    /// Take what is gone out of the settings.
    fn clear(&self, settings: &mut Settings) {
        settings.pictures_from.retain(|s| self.people.contains(s));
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
    });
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
    let gone = Gone::of(store, &removed, leftovers)?;
    // On the window's thread, where the settings and agents are changed, so
    // neither change writes over the other.
    let (done, answer) = mpsc::channel();
    rinch::run_on_main_thread(move || {
        let _ = done.send(state.forget(&gone));
    });
    match answer.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            tracing::warn!("clearing removed accounts from the settings: {e}");
            return Ok(());
        }
        // The window closed first: at the next start.
        Err(_) => return Ok(()),
    }
    // Copies are looked for at every start: no record of them is needed.
    for (key, removal) in &removed {
        store.removal_tidied(key, *removal)?;
    }
    if leftovers && files {
        store.leftovers_tidied()?;
    }
    Ok(())
}

impl State {
    fn forget(self, gone: &Gone) -> Result<(), String> {
        let mut settings = Settings::load();
        let before = settings.clone();
        gone.clear(&mut settings);
        if settings != before {
            settings.save()?;
            self.pictures_from
                .set(settings.pictures_from.iter().cloned().collect());
            self.calendar
                .hidden
                .set(settings.hidden_calendars.iter().cloned().collect());
            self.view_tree.set(settings.view_tree.clone());
            self.notices.prefs.set(settings.notices);
        }
        if let Some(path) = Agents::default_path() {
            let mut agents = Agents::load(&path).map_err(|e| e.to_string())?;
            let gone = |a: &EmailAddress| gone.account(&a.key());
            if agents.forget_accounts(gone).map_err(|e| e.to_string())? {
                self.load_agents();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use postrinch_model::{Account, Provider};

    use super::*;

    const GONE: &str = "gone@example.org";
    const HERE: &str = "here@example.org";

    fn settings() -> Settings {
        let calendar = |account: &str| format!("{account}\u{1f}holidays");
        let mut s = Settings {
            pictures_from: vec!["only@example.net".into(), "shared@example.net".into()],
            hidden_calendars: vec![calendar(GONE), calendar(HERE)],
            ..Settings::default()
        };
        for account in [GONE, HERE] {
            s.view_tree.insert(format!("inbox:{account}"), true);
            s.notices.views.insert(format!("updates:{account}"), true);
            s.notices.calendars.insert(calendar(account), false);
        }
        s.view_tree.insert("inbox".into(), false);
        s.notices.views.insert("v1700000000000".into(), true);
        s
    }

    fn cleared(gone: &Gone) -> Settings {
        let mut s = settings();
        gone.clear(&mut s);
        s
    }

    fn expected() -> Settings {
        let mut s = settings();
        s.pictures_from = vec!["shared@example.net".into()];
        s.hidden_calendars.remove(0);
        s.view_tree.remove(&format!("inbox:{GONE}"));
        s.notices.views.remove(&format!("updates:{GONE}"));
        s.notices.calendars.remove(&format!("{GONE}\u{1f}holidays"));
        s
    }

    fn people() -> HashSet<String> {
        HashSet::from(["shared@example.net".to_owned()])
    }

    #[test]
    fn a_removed_account_goes_from_the_settings_and_others_stay() {
        let gone = Gone {
            removed: vec![GONE.into()],
            only: None,
            people: people(),
        };
        assert_eq!(cleared(&gone), expected());
    }

    #[test]
    fn a_removed_account_goes_though_one_was_added_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let address = EmailAddress::parse(GONE).unwrap();
        let account = Account::new(address.clone(), Provider::Google);
        store.put_account(&account).unwrap();
        store.remove_account(&address).unwrap();
        store.put_account(&account).unwrap();

        let removed = store.removed_accounts().unwrap();
        let gone = Gone::of(&store, &removed, false).unwrap();
        // Agents' leave goes by this too.
        assert!(gone.account(GONE));
        assert!(!gone.account(HERE));
    }

    #[test]
    fn what_unrecorded_removals_left_in_the_settings_goes() {
        let gone = Gone {
            removed: Vec::new(),
            only: Some(HashSet::from([HERE.to_owned()])),
            people: people(),
        };
        assert_eq!(cleared(&gone), expected());
    }
}
