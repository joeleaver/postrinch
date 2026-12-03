//! What the window does to mail and accounts: through the commands for the
//! store, and on sync's runtime for anything that talks to an account's
//! provider.

use std::cell::{OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use postrinch_commands::Commands;
use postrinch_model::{
    AccountState, EmailAddress, ImapSettings, LabelPrefs, Provider, ProviderMessageId,
    ProviderThreadId, SignInMethod,
};
use postrinch_sync::google::{GoogleAuth, remove_google_account, sign_in_google};
use postrinch_sync::imap::{Added, SignInAgain};
use postrinch_sync::{SyncError, SyncResult};

use crate::add_account::Found;
use crate::add_account_flow::check_text;
use crate::notice_board::Notice;
use crate::notice_object::{Object, Thing};
use crate::state::State;
use crate::sync::SyncHandle;

/// What the window acts through. The window's state is all `Copy` signals;
/// these are the two things it shares that are not, set once at startup.
struct Services {
    commands: Rc<Commands>,
    sync: Option<SyncHandle>,
    /// The OFSCP engine and the runtime it works on: sync's, while it runs.
    engine: Option<Engine>,
}

/// The OFSCP engine, and the runtime its work is spawned on.
#[derive(Clone)]
pub(crate) struct Engine {
    pub runtime: tokio::runtime::Handle,
    pub social: postrinch_social::Social,
}

thread_local! {
    static SERVICES: OnceCell<Services> = const { OnceCell::new() };
    /// Messages being downloaded because the person opened them, so one
    /// download is not asked for twice.
    static DOWNLOADING: RefCell<HashSet<(String, String)>> = RefCell::new(HashSet::new());
}

/// Set what the window acts through. Called once, before anything acts.
/// Forget downloads that have finished, so a message can be asked for
/// again if it failed.
pub fn finished(keys: &[(String, String)]) {
    DOWNLOADING.with(|d| {
        let mut d = d.borrow_mut();
        for key in keys {
            d.remove(key);
        }
    });
}

pub fn init(commands: Rc<Commands>, sync: Option<SyncHandle>) {
    let engine = sync.as_ref().map(|sync| Engine {
        runtime: sync.runtime.clone(),
        social: sync.social.clone(),
    });
    set_services(Services {
        commands,
        sync,
        engine,
    });
}

/// Set what the window acts through with an engine but no mail sync, as
/// tests that talk to a fake OFSCP provider need.
#[cfg(test)]
pub fn init_with_engine(commands: Rc<Commands>, engine: Engine) {
    set_services(Services {
        commands,
        sync: None,
        engine: Some(engine),
    });
}

fn set_services(services: Services) {
    SERVICES.with(|s| {
        if s.set(services).is_err() {
            tracing::error!("the window's services were set twice");
        }
    });
}

pub(crate) fn commands() -> Option<Rc<Commands>> {
    SERVICES.with(|s| s.get().map(|s| s.commands.clone()))
}

pub(crate) fn sync() -> Option<SyncHandle> {
    SERVICES.with(|s| s.get().and_then(|s| s.sync.clone()))
}

/// The OFSCP engine, while sync runs.
pub(crate) fn engine() -> Option<Engine> {
    SERVICES.with(|s| s.get().and_then(|s| s.engine.clone()))
}

impl State {
    /// Save what the person changed about a label, and show it.
    pub fn save_label_prefs(self, account: &EmailAddress, label: &str, prefs: &LabelPrefs) {
        let Some(commands) = commands() else {
            return;
        };
        let attempt = self.error.start(
            "change a label's settings",
            Object::new(format!("{account} {label}")).of(Thing::account(account)),
        );
        let saved = commands.set_label_prefs(account, label, prefs);
        if attempt.ended(saved).is_some() {
            self.revision.update(|n| *n += 1);
        }
    }

    /// Start sync's next pass now.
    pub fn sync_now(self) {
        let attempt = self.notice.start("sync now", "");
        match sync() {
            Some(sync) => {
                sync.wake.notify_one();
                attempt.done();
            }
            None => attempt.failed(sync_off()),
        }
    }

    /// Sign an account in through the browser: a new Google account, or
    /// `again` for one that has to sign in again, whatever its provider.
    pub fn sign_in(self, again: Option<EmailAddress>) {
        let mut attempt = self.notice.start(SIGN_IN, sign_in_object(again.as_ref()));
        let Some(sync) = sync() else {
            return attempt.failed(sync_off());
        };
        let route = match sign_in_route(&sync, again.as_ref()) {
            Ok(SignInRoute::Password {
                account,
                reason,
                method,
            }) => {
                return self.imap.open_sign_in_again(account, reason, &method);
            }
            Ok(route) => route,
            Err(refused) => return attempt.failed(refused),
        };
        attempt.under_way("Finish signing in in your browser.");
        let revision = self.revision;
        sync.runtime.clone().spawn(async move {
            let opened = match route {
                SignInRoute::Google(auth) => {
                    sign_in_google(&auth, &sync.store, again.as_ref(), |url| {
                        open::that_detached(url)
                    })
                    .await
                }
                SignInRoute::Imap { account, settings } => {
                    let browser = Box::new(|url: &str| open::that_detached(url));
                    let imap = sync.mail().imap();
                    let how = SignInAgain::Browser(browser);
                    match imap.sign_in_again(&sync.imap_oauth, &account, how).await {
                        Ok(Added::Account(account)) => Ok(*account),
                        Ok(Added::CheckFailed(check)) => {
                            let (text, _) = check_text(&check, &settings, &Found::default());
                            Err(SyncError::SignIn(text))
                        }
                        Err(e) => Err(e),
                    }
                }
                // Answered on the window's thread above.
                SignInRoute::Password { .. } => return,
            };
            let told = match opened {
                Ok(account) => {
                    // Gmail's filters are read again, as a new account's are.
                    if let Some(gmail) = sync.mail().gmail() {
                        gmail.recheck_rules(&account.address);
                    }
                    sync.accounts_changed();
                    crate::tidy::after_change(&sync.store, self);
                    Notice {
                        text: format!("{} is signed in. Its mail is on the way.", account.address),
                        trouble: false,
                    }
                }
                Err(e) => Notice {
                    text: format!("Signing in did not finish: {e}"),
                    trouble: true,
                },
            };
            attempt.told(told);
            revision.update_send(|n| *n += 1);
        });
    }

    /// Remove an account, and all Postrinch keeps for it, from this
    /// computer.
    pub fn remove_account(self, account: EmailAddress) {
        let attempt = self
            .notice
            .start("remove an account", Object::account(&account));
        let Some(sync) = sync() else {
            return attempt.failed(sync_off());
        };
        let (revision, status) = (self.revision, self.sync);
        sync.runtime.clone().spawn(async move {
            let removed = remove(&sync, &account).await;
            // A removal that fails part way can leave no account to try
            // again with.
            if removed.is_ok() || matches!(sync.store.account(&account), Ok(None)) {
                sync.accounts_changed();
                // Its last word on sync goes with it.
                let gone = account.clone();
                status.update_send(move |all| all.retain(|s| s.account != gone));
                match removed {
                    Ok(_) => attempt.said(format!("{account} is removed from this computer.")),
                    Err(e) if sync.store.being_removed(&account) => attempt.done_but(format!(
                        "{account} is not all removed yet: {e}. \
                         Postrinch finishes that when it next starts."
                    )),
                    Err(e) => attempt.done_but(format!(
                        "{account} is no longer on this computer, but removing it did not finish: {e}"
                    )),
                }
            } else if let Err(e) = removed {
                attempt.failed(format!("{account} could not be removed: {e}"));
            }
            crate::tidy::after_change(&sync.store, self);
            revision.update_send(|n| *n += 1);
        });
    }

    /// Download these messages of `thread` now, because the person opened them.
    /// Messages already on their way are left alone.
    pub fn download_now(
        self,
        account: EmailAddress,
        thread: &ProviderThreadId,
        ids: Vec<ProviderMessageId>,
    ) {
        let Some(sync) = sync() else {
            return;
        };
        let ids: Vec<ProviderMessageId> = DOWNLOADING.with(|d| {
            let mut d = d.borrow_mut();
            ids.into_iter()
                .filter(|id| d.insert((account.key(), id.0.clone())))
                .collect()
        });
        if ids.is_empty() {
            return;
        }
        let attempt = self.error.start_each_unasked(
            "download a message",
            ids.iter().map(|id| {
                Object::new(format!("{account} {}", id.0))
                    .of(Thing::account(&account))
                    .of(Thing::thread(&account, thread))
            }),
        );
        let (revision, done) = (self.revision, self.downloaded);
        sync.runtime.clone().spawn(async move {
            let keys: Vec<(String, String)> =
                ids.iter().map(|id| (account.key(), id.0.clone())).collect();
            let downloaded = sync.mail().download_now(&account, ids).await;
            attempt.ended(downloaded.map_err(|e| format!("The message did not download: {e}")));
            done.send(keys);
            revision.update_send(|n| *n += 1);
        });
    }
}

/// Signing an account in, in the browser or by its password again: what
/// its notices are about, with [`sign_in_object`].
pub(crate) const SIGN_IN: &str = "sign in";

/// The account signing in: `None` for a new Google account, whose address
/// only the browser gives.
pub(crate) fn sign_in_object(account: Option<&EmailAddress>) -> Object {
    account.map_or_else(|| Object::new(""), Object::account)
}

fn sync_off() -> String {
    "Sync is off, so accounts cannot sign in. The sidebar says why, and the log has the detail."
        .into()
}

fn google_off() -> String {
    "Google sign-in is not set up in this copy of Postrinch, so Google accounts cannot sign in. The sidebar says why.".into()
}

/// Where an account signs in.
enum SignInRoute {
    /// Google's sign-in: a new account, or a Google account again.
    Google(Arc<GoogleAuth>),
    /// An IMAP account's provider, in the browser, again; its servers
    /// name what refused.
    Imap {
        account: EmailAddress,
        settings: Box<ImapSettings>,
    },
    /// An IMAP account that signs in with a password: the window's
    /// password dialog, saying `reason`.
    Password {
        account: EmailAddress,
        reason: String,
        method: SignInMethod,
    },
}

/// Where `again` (or a new account) signs in, or why it cannot.
fn sign_in_route(sync: &SyncHandle, again: Option<&EmailAddress>) -> Result<SignInRoute, String> {
    let stored = match again.map(|address| sync.store.account(address)).transpose() {
        Ok(stored) => stored.flatten(),
        Err(e) => {
            return Err(format!("The account could not be read: {e}"));
        }
    };
    match stored {
        Some(account) if account.provider == Provider::Imap => {
            let Some(settings) = account.imap else {
                return Err(format!("{} has no IMAP settings.", account.address));
            };
            if matches!(settings.sign_in, SignInMethod::OAuth2 { .. }) {
                return Ok(SignInRoute::Imap {
                    account: account.address,
                    settings: Box::new(settings),
                });
            }
            let reason = match &account.state {
                AccountState::NeedsSignIn(reason) => reason.to_string(),
                AccountState::Active => "give the password again".to_owned(),
            };
            Ok(SignInRoute::Password {
                account: account.address,
                reason,
                method: settings.sign_in,
            })
        }
        _ => sync
            .auth
            .clone()
            .map(SignInRoute::Google)
            .ok_or_else(google_off),
    }
}

/// Removes the account through its provider: signed out there, its secret
/// forgotten, and its mail gone from this computer.
async fn remove(sync: &SyncHandle, account: &EmailAddress) -> SyncResult<usize> {
    match sync.mail().account(account).await?.provider {
        Provider::Imap => {
            let imap = sync.mail().imap();
            imap.remove_account(&sync.imap_oauth, account).await
        }
        Provider::Google => {
            let auth = sync.auth.as_ref().ok_or_else(|| SyncError::OAuthNotSetUp {
                provider: "Google".into(),
                detail: None,
            })?;
            remove_google_account(auth, &sync.store, account).await
        }
    }
}
