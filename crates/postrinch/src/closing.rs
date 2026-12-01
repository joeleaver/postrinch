//! What closing the window does: quits, or keeps Postrinch running behind
//! its tray icon (DESIGN.md "Closing to the system tray"). Closing hides
//! the window only while the icon can be seen, and the window comes back
//! when it no longer can, so a running Postrinch can always be reached.
//! The icon itself is `tray.rs`; starting Postrinch again is `instance.rs`.

use std::time::Duration;

use rinch::prelude::*;
use rinch::{Effect, untracked};
use serde::{Deserialize, Serialize};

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
}

/// Hides only when it was chosen and there is an icon to come back by.
pub fn close(choice: OnClose, tray_here: bool) -> Close {
    match (choice, tray_here) {
        (OnClose::Tray, true) => Close::Hide,
        _ => Close::Quit,
    }
}

/// Something open in the window that quitting would lose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfinished {
    Message,
    Event,
    Rule,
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
}

impl Closing {
    pub fn new(choice: OnClose) -> Self {
        Self {
            choice: Signal::new(choice),
            tray_here: Signal::new(false),
            hidden: Signal::new(false),
            came_back: Signal::new(false),
            asking: Signal::new(None),
        }
    }

    pub fn close_now(self) -> Close {
        close(self.choice.get(), self.tray_here.get())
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

    /// The window's ×.
    pub fn close_window(self) {
        match untracked(|| self.closing.close_now()) {
            Close::Hide => self.hide_to_tray(),
            Close::Quit => close_current_window(),
        }
    }

    /// The desktop asks the window to close (Alt+F4, the task bar): whether
    /// it does.
    pub fn close_requested(self) -> bool {
        match untracked(|| self.closing.close_now()) {
            Close::Hide => {
                self.hide_to_tray();
                false
            }
            Close::Quit => true,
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

    /// What is open that quitting would lose.
    pub fn unfinished(self) -> Option<Unfinished> {
        untracked(|| {
            if self.composing.with(Option::is_some) {
                Some(Unfinished::Message)
            } else if self.calendar.editing.with(Option::is_some) {
                Some(Unfinished::Event)
            } else if self.rules.draft.with(Option::is_some) {
                Some(Unfinished::Rule)
            } else {
                None
            }
        })
    }

    /// The tray's Quit: at once, unless something unfinished is out of
    /// sight; then the window comes back and asks.
    pub fn quit_from_tray(self) {
        match self.unfinished() {
            None => rinch::exit(),
            some => {
                self.closing.asking.set(some);
                self.bring_forward();
            }
        }
    }

    /// Bring the window back when it is closed to a tray that has gone.
    pub fn watch_tray(self) {
        let closing = self.closing;
        Effect::new(move || {
            if closing.tray_here.get() {
                closing.came_back.set(false);
            }
            if !closing.stranded() {
                return;
            }
            let spawned = std::thread::Builder::new()
                .name("tray-gone".into())
                .spawn(move || {
                    std::thread::sleep(TRAY_GONE);
                    rinch::run_on_main_thread(move || self.come_back_if_stranded());
                });
            if let Err(e) = spawned {
                tracing::warn!("cannot wait for the tray to come back: {e}");
                untracked(|| self.come_back_if_stranded());
            }
        });
    }

    fn come_back_if_stranded(self) {
        if untracked(|| self.closing.stranded()) {
            tracing::info!("the system tray went away: opening the window");
            self.closing.came_back.set(true);
            self.bring_forward();
        }
    }
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;
