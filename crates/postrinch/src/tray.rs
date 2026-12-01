//! The tray icon: there while Settings › General keeps Postrinch running
//! in the system tray, with a dot when something is unread. A click opens
//! the window; its menu opens it or quits. What closing then does is
//! `closing.rs`.

use std::cell::RefCell;

use rinch::menu::{Menu, MenuItem};
use rinch::prelude::*;
use rinch::tray::{TrayIcon, TrayIconBuilder, TrayIconImage, TrayResult};
use rinch::{Effect, untracked};

use crate::closing::OnClose;
use crate::state::State;

const PLAIN: &[u8] = include_bytes!("../assets/icons/tray.png");
const UNREAD: &[u8] = include_bytes!("../assets/icons/tray-unread.png");

thread_local! {
    static TRAY: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

/// The icon up, and its two pictures.
struct Shown {
    icon: TrayIcon,
    plain: TrayIconImage,
    unread: TrayIconImage,
}

/// What pointing at the icon says.
fn tooltip(unread: usize) -> String {
    match unread {
        0 => "Postrinch".to_owned(),
        n => format!("Postrinch: {n} unread"),
    }
}

/// Keep the icon as the setting and what is unread say.
pub fn start(state: State) {
    Effect::new(move || {
        match state.closing.choice.get() {
            OnClose::Tray => untracked(|| put_up(state)),
            OnClose::Quit => drop(TRAY.with(|t| t.borrow_mut().take())),
        }
        // Read here, so that this runs again each time a tray comes or goes.
        let here = TRAY.with(|t| t.borrow().as_ref().is_some_and(|s| s.icon.available()));
        state.closing.tray_here.set_if_changed(here);
    });
    let unread = Memo::new(move || crate::ui::unread_total(state));
    Effect::new(move || {
        let n = unread.get();
        // Again when there is an icon to see.
        state.closing.tray_here.get();
        TRAY.with(|t| {
            if let Some(shown) = t.borrow().as_ref()
                && let Err(e) = shown.say(n)
            {
                tracing::warn!("the tray icon: {e}");
            }
        });
    });
    state.watch_tray();
}

fn put_up(state: State) {
    if TRAY.with(|t| t.borrow().is_some()) {
        return;
    }
    match build(state) {
        Ok(shown) => TRAY.with(|t| *t.borrow_mut() = Some(shown)),
        Err(e) => tracing::warn!("closing the window quits: {e}"),
    }
}

fn build(state: State) -> TrayResult<Shown> {
    let plain = TrayIconImage::from_png(PLAIN)?;
    let unread = TrayIconImage::from_png(UNREAD)?;
    let menu = Menu::new()
        .item(MenuItem::new("Open Postrinch").on_click(move || state.bring_forward()))
        .separator()
        .item(MenuItem::new("Quit").on_click(move || state.quit_from_tray()));
    let icon = TrayIconBuilder::new()
        .with_id("postrinch")
        .with_title("Postrinch")
        .with_tooltip(tooltip(0))
        .with_icon(plain.clone())
        .with_menu(menu)
        .on_activate(move || state.bring_forward())
        .build()?;
    Ok(Shown {
        icon,
        plain,
        unread,
    })
}

impl Shown {
    fn say(&self, unread: usize) -> TrayResult<()> {
        self.icon.set_icon(match unread {
            0 => &self.plain,
            _ => &self.unread,
        })?;
        self.icon.set_tooltip(tooltip(unread))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_says_how_much_is_unread() {
        assert_eq!(tooltip(0), "Postrinch");
        assert_eq!(tooltip(3), "Postrinch: 3 unread");
    }

    #[test]
    fn both_pictures_read() {
        TrayIconImage::from_png(PLAIN).unwrap();
        TrayIconImage::from_png(UNREAD).unwrap();
    }
}
