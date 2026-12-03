//! Adding an OFSCP account in the window, and signing one in again
//! (design/mockups/ofscp-add-account.html): the dialog's signals, and the
//! engine's work run on sync's runtime. Each answer carries the dialog's
//! generation: one for a dialog since closed or gone back from is not
//! shown there. An add's answer is never lost: once the person has left
//! the dialog, a notice says how it went.

use postrinch_social::{Found, SignInStep, Social};
use rinch::prelude::*;

use crate::notice_object::Object;
use crate::social_accounts::on_engine;
use crate::social_add_flow::{
    Failed, SocialStep, domain_of, handle_typed, look_up_failed, shown_actor, sign_in_failed,
    sign_up_page, skew_text,
};
use crate::social_said::said;
use crate::state::State;

/// The dialog's state.
#[derive(Clone, Copy)]
pub struct SocialAddUi {
    /// Where the dialog is; none when it is closed.
    pub step: Signal<Option<SocialStep>>,
    pub handle: Signal<String>,
    /// Sent once, then forgotten.
    pub password: Signal<String>,
    /// What discovery found, once it answered.
    pub found: Signal<Option<Found>>,
    /// How far signing in has got: the password taken, then the key
    /// registered while the first sync runs. `None` before either.
    pub passed: Signal<Option<SignInStep>>,
    /// What the clock step says.
    pub skew: Signal<String>,
    /// The step the clock step goes back to: the provider found, or
    /// signing in again.
    pub skew_back: Signal<SocialStep>,
    /// What went wrong, shown on the step the person is back on.
    pub error: Signal<Option<String>>,
    /// Waiting on discovery or signing in again.
    pub busy: Signal<bool>,
    /// Bumped whenever the dialog opens, closes or goes back.
    pub generation: Signal<u64>,
    /// The provider typed on the "Make an account" step.
    pub other: Signal<String>,
    /// The account being signed in again.
    pub again: Signal<Option<String>>,
}

impl SocialAddUi {
    pub fn new() -> Self {
        Self {
            step: Signal::new(None),
            handle: Signal::new(String::new()),
            password: Signal::new(String::new()),
            found: Signal::new(None),
            passed: Signal::new(None),
            skew: Signal::new(String::new()),
            skew_back: Signal::new(SocialStep::Found),
            error: Signal::new(None),
            busy: Signal::new(false),
            generation: Signal::new(0),
            other: Signal::new(String::new()),
            again: Signal::new(None),
        }
    }

    /// "Groups and messages" in the chooser: the handle.
    pub fn open(self) {
        self.handle.set(String::new());
        self.found.set(None);
        self.again.set(None);
        self.go(SocialStep::Handle);
    }

    /// "Sign in again…" on an account that needs it.
    pub fn open_again(self, actor: String) {
        self.again.set(Some(actor));
        self.go(SocialStep::Again);
    }

    pub fn close(self) {
        self.password.set(String::new());
        self.step.set(None);
        self.busy.set(false);
        self.generation.update(|g| *g += 1);
    }

    /// Go to `step`, leaving whatever was asked for behind.
    pub fn go(self, step: SocialStep) {
        // Typed for one provider, never sent to another.
        self.password.set(String::new());
        self.error.set(None);
        self.busy.set(false);
        self.generation.update(|g| *g += 1);
        self.step.set(Some(step));
    }

    /// Whether an answer for `generation` is still the dialog's.
    fn current(self, generation: u64) -> bool {
        self.generation.get() == generation && self.step.get().is_some()
    }

    fn failed(self, failed: Failed, domain: &str, offset_secs: i64) {
        self.busy.set(false);
        match failed {
            Failed::On { step, error } => {
                self.step.set(Some(step));
                self.error.set(Some(error));
            }
            Failed::Skew => {
                self.skew.set(skew_text(domain, offset_secs));
                self.step.set(Some(SocialStep::Skew));
            }
        }
    }

    /// Continue on the handle: read the provider's discovery document.
    pub fn look_up(self) {
        if self.busy.get() {
            return;
        }
        let handle = handle_typed(&self.handle.get());
        if handle.is_empty() {
            return self
                .error
                .set(Some("Enter your handle: you@provider.".into()));
        }
        self.error.set(None);
        self.busy.set(true);
        let generation = self.generation.get();
        let asked = handle.clone();
        let started = on_engine(
            move |social: Social| async move { social.look_up(&asked).await },
            move |answer| {
                if !self.current(generation) {
                    return;
                }
                self.busy.set(false);
                match answer {
                    Ok(Ok(found)) => {
                        self.found.set(Some(found));
                        self.go(SocialStep::Found);
                    }
                    Ok(Err(e)) => self.failed(look_up_failed(&handle, &e), "", 0),
                    Err(e) => self.error.set(Some(e)),
                }
            },
        );
        if !started {
            self.busy.set(false);
            self.error.set(Some(engine_off()));
        }
    }

    /// Sign in on the provider found: the password once, a new key, the
    /// first sync. The steps show as they pass.
    pub fn sign_in(self, state: State) {
        let Some(found) = self.found.get() else {
            return;
        };
        let password = self.password.get();
        if password.is_empty() {
            return self.error.set(Some("Enter your password.".into()));
        }
        self.password.set(String::new());
        self.passed.set(None);
        self.go(SocialStep::Signing);
        self.skew_back.set(SocialStep::Found);
        let generation = self.generation.get();
        let actor = found.actor.to_string();
        let attempt = state
            .notice
            .start("add a social account", actor.to_ascii_lowercase());
        let started = on_engine(
            move |social: Social| async move {
                let tell = move |step| self.tell_passed(generation, step);
                let added = social.add_reporting(&found, &password, tell).await;
                let offset = social.clock_offset_secs(&found.actor.to_string());
                (added, offset)
            },
            move |answer| {
                let here = self.current(generation);
                match answer {
                    Ok((Ok(added), _)) => {
                        let actor = added.account.actor;
                        state.social.accounts.added(state, &actor);
                        if here {
                            self.close();
                            attempt.done();
                        } else {
                            attempt.said(format!("{} was added.", shown_actor(&actor)));
                        }
                    }
                    Ok((Err(e), offset)) if here => self.failed(
                        sign_in_failed(SocialStep::Found, &e, self.passed.get()),
                        domain_of(&actor),
                        offset,
                    ),
                    Ok((Err(e), _)) => attempt.failed(format!(
                        "{} was not added. {}",
                        shown_actor(&actor),
                        said(&e)
                    )),
                    Err(e) if here => self.failed(
                        Failed::On {
                            step: SocialStep::Found,
                            error: e,
                        },
                        "",
                        0,
                    ),
                    Err(e) => attempt.failed(format!("{} was not added. {e}", shown_actor(&actor))),
                }
            },
        );
        if !started {
            self.go(SocialStep::Found);
            self.error.set(Some(engine_off()));
        }
    }

    /// Sign the account in again with the password typed: a new key.
    pub fn sign_in_again(self, state: State) {
        let Some(actor) = self.again.get() else {
            return;
        };
        if self.busy.get() {
            return;
        }
        let password = self.password.get();
        if password.is_empty() {
            return self.error.set(Some("Enter your password.".into()));
        }
        self.password.set(String::new());
        self.error.set(None);
        self.busy.set(true);
        self.passed.set(None);
        self.skew_back.set(SocialStep::Again);
        let generation = self.generation.get();
        let asked = actor.clone();
        let attempt = state.notice.start(
            "sign a social account in again",
            Object::social_account(&actor),
        );
        let started = on_engine(
            move |social: Social| async move {
                let tell = move |step| self.tell_passed(generation, step);
                let done = social
                    .sign_in_again_reporting(&asked, &password, tell)
                    .await;
                (done, social.clock_offset_secs(&asked))
            },
            move |answer| {
                state.social.accounts.changed(state);
                if !self.current(generation) {
                    let done = answer.and_then(|(done, _)| done.map_err(|e| said(&e)));
                    attempt.ended(done.map_err(|e| {
                        format!("{} was not signed in again. {e}", shown_actor(&actor))
                    }));
                    return;
                }
                match answer {
                    Ok((Ok(_), _)) => {
                        self.close();
                        attempt.done();
                    }
                    Ok((Err(e), offset)) => self.failed(
                        sign_in_failed(SocialStep::Again, &e, self.passed.get()),
                        domain_of(&actor),
                        offset,
                    ),
                    Err(e) => {
                        self.busy.set(false);
                        self.error.set(Some(e));
                    }
                }
            },
        );
        if !started {
            self.busy.set(false);
            self.error.set(Some(engine_off()));
        }
    }

    /// A step of signing in passed, on the engine's runtime: the dialog of
    /// `generation` shows it, if it is still the one open.
    fn tell_passed(self, generation: u64, step: SignInStep) {
        rinch::run_on_main_thread(move || {
            if self.current(generation) {
                self.passed.set(Some(step));
            }
        });
    }

    /// "Try again" on the clock step: back to the password it came from.
    pub fn try_again(self) {
        self.go(self.skew_back.get());
    }

    /// Open a provider's site to make an account there.
    pub fn open_sign_up(self, provider: &str) {
        match sign_up_page(provider) {
            Some(page) => {
                if let Err(e) = open::that_detached(&page) {
                    self.error.set(Some(crate::social_said::logged(
                        &e,
                        "The browser could not be opened.",
                    )));
                }
            }
            None => self.error.set(Some(format!(
                "“{}” is not a provider's address, such as social.example.com.",
                provider.trim()
            ))),
        }
    }
}

fn engine_off() -> String {
    "Groups and messages are off: sync is not running.".to_owned()
}
