//! What closing the window does: quits, or keeps Postrinch running behind
//! its tray icon (DESIGN.md "Closing to the system tray"). Closing hides
//! the window only while the icon can be seen, and the window comes back
//! when it no longer can, so a running Postrinch can always be reached.
//! The icon itself is `tray.rs`; starting Postrinch again is `instance.rs`.

use std::time::Duration;

use rinch::prelude::*;
use rinch::{Effect, untracked};
use serde::{Deserialize, Serialize};

use crate::social_compose::Composer;
use crate::state::State;

/// How long the tray may be gone before a hidden window comes back: longer
/// than a panel takes to restart.
const TRAY_GONE: Duration = Duration::from_secs(5);

/// What the person chose, in Settings › General.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnClose {
    #[default]
    Quit,
    Tray,
}

/// What closing the window does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Close {
    Quit,
    Hide,
    /// Ask about what is unfinished first: the person who chose the tray
    /// closes the window expecting to lose nothing, and there is no tray.
    Ask,
}

/// Hides only when it was chosen and there is an icon to come back by.
pub fn close(choice: OnClose, tray_here: bool, unfinished: bool) -> Close {
    match (choice, tray_here) {
        (OnClose::Quit, _) => Close::Quit,
        (OnClose::Tray, true) => Close::Hide,
        (OnClose::Tray, false) if unfinished => Close::Ask,
        (OnClose::Tray, false) => Close::Quit,
    }
}

/// Something open in the window that quitting would lose.
/// They are asked about one by one, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unfinished {
    Message,
    /// Text written, or a sent message being edited, in Social.
    Social,
    Event,
    Rule,
}

/// Whether anything written in `composer`, for any place, has not gone.
fn unsent(composer: Composer) -> bool {
    composer.text.with(|t| !t.is_empty())
        || composer.tray.with(|t| !t.is_empty())
        || composer.editing.with(Option::is_some)
        || composer.joining.get() > 0
        || composer
            .elsewhere
            .with(|e| e.values().any(|h| !h.is_empty()))
}

/// Closing's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct Closing {
    pub choice: Signal<OnClose>,
    /// Whether the tray icon is up where the person can see it.
    pub tray_here: Signal<bool>,
    /// Whether the window is closed to the tray.
    pub hidden: Signal<bool>,
    /// The window came back because the tray went away.
    pub came_back: Signal<bool>,
    /// The tray's Quit is asking about what is unfinished.
    pub asking: Signal<Option<Unfinished>>,
    /// Which time the window was left without a tray: a wait for an
    /// earlier time is over once there is a later one.
    outage: Signal<u64>,
}

impl Closing {
    pub fn new(choice: OnClose) -> Self {
        Self {
            choice: Signal::new(choice),
            tray_here: Signal::new(false),
            hidden: Signal::new(false),
            came_back: Signal::new(false),
            asking: Signal::new(None),
            outage: Signal::new(0),
        }
    }

    /// Whether the window must come back: hidden, with no icon.
    fn stranded(self) -> bool {
        self.hidden.get() && !self.tray_here.get()
    }
}

impl State {
    pub fn set_on_close(self, choice: OnClose) {
        self.closing.choice.set(choice);
        self.save_settings("on_close", |s| s.on_close = choice);
    }

    /// What closing the window does now.
    fn close_now(self) -> Close {
        let unfinished = self.unfinished(None).is_some();
        untracked(|| {
            let closing = self.closing;
            close(closing.choice.get(), closing.tray_here.get(), unfinished)
        })
    }

    /// The window's ×.
    pub fn close_window(self) {
        match self.close_now() {
            Close::Hide => self.hide_to_tray(),
            Close::Ask => self.ask_unless_asking(),
            Close::Quit => close_current_window(),
        }
    }

    /// The desktop asks the window to close (Alt+F4, the task bar): whether
    /// it does.
    pub fn close_requested(self) -> bool {
        match self.close_now() {
            Close::Hide => {
                self.hide_to_tray();
                false
            }
            Close::Ask => {
                self.ask_unless_asking();
                false
            }
            Close::Quit => true,
        }
    }

    /// Closing again while the question is up leaves it where it is.
    fn ask_unless_asking(self) {
        if untracked(|| self.closing.asking.get()).is_none() {
            self.ask_then_quit(None);
        }
    }

    fn hide_to_tray(self) {
        self.closing.came_back.set(false);
        self.closing.hidden.set(true);
        hide_current_window();
    }

    /// Show the window, in front: it was closed to the tray, minimized or
    /// covered.
    pub fn bring_forward(self) {
        self.closing.hidden.set(false);
        focus_current_window();
    }

    /// The same, with the desktop's leave to come to the front that a
    /// second start was given.
    pub fn bring_forward_with(self, token: Option<String>) {
        match token {
            Some(token) => {
                self.closing.hidden.set(false);
                activate_current_window_with_token(&token);
            }
            None => self.bring_forward(),
        }
    }

    /// What is open that quitting would lose, in the order it is asked
    /// about, after `past`.
    pub fn unfinished(self, past: Option<Unfinished>) -> Option<Unfinished> {
        untracked(|| {
            let stream = self.social.stream;
            let social = [stream.composer, stream.thread_composer];
            [
                (Unfinished::Message, self.composing.with(Option::is_some)),
                (Unfinished::Social, social.into_iter().any(unsent)),
                (
                    Unfinished::Event,
                    self.calendar.editing.with(Option::is_some),
                ),
                (Unfinished::Rule, self.rules.draft.with(Option::is_some)),
            ]
            .into_iter()
            .find(|(what, open)| *open && past.is_none_or(|p| *what > p))
            .map(|(what, _)| what)
        })
    }

    /// The tray's Quit: at once, unless something is unfinished; then the
    /// window comes to the front and asks.
    pub fn quit_from_tray(self) {
        self.ask_then_quit(None);
    }

    /// Ask about what is unfinished after `past`, and quit with nothing
    /// left to ask about.
    pub fn ask_then_quit(self, past: Option<Unfinished>) {
        match self.unfinished(past) {
            None => rinch::exit(),
            some => {
                self.closing.asking.set(some);
                self.bring_forward();
            }
        }
    }

    /// Bring the window back when it is closed to a tray that has gone.
    pub fn watch_tray(self) {
        self.watch_tray_with(move |outage| {
            let spawned = std::thread::Builder::new()
                .name("tray-gone".into())
                .spawn(move || {
                    std::thread::sleep(TRAY_GONE);
                    rinch::run_on_main_thread(move || self.come_back_if_stranded(outage));
                });
            if let Err(e) = spawned {
                tracing::warn!("cannot wait for the tray to come back: {e}");
                untracked(|| self.come_back_if_stranded(outage));
            }
        });
    }

    /// `wait` is given each time the window is left without a tray.
    fn watch_tray_with(self, wait: impl Fn(u64) + 'static) {
        let closing = self.closing;
        Effect::new(move || {
            if closing.tray_here.get() {
                closing.came_back.set(false);
            }
            if !closing.stranded() {
                return;
            }
            let outage = untracked(|| closing.outage.get()) + 1;
            closing.outage.set(outage);
            wait(outage);
        });
    }

    fn come_back_if_stranded(self, outage: u64) {
        let closing = self.closing;
        if untracked(|| closing.stranded() && closing.outage.get() == outage) {
            tracing::info!("the system tray went away: opening the window");
            self.closing.came_back.set(true);
            self.bring_forward();
        }
    }
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;
