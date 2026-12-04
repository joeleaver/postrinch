//! Changing a Social view, or making one, in the view panel, as Mail's
//! (view_edit.rs): opened by ✎ on a view's row (or "New view…"), it holds
//! everything about the view. Changes keep themselves, a moment after the
//! last one and at once when the panel or the window closes or something
//! else opens (edit_saves.rs). Undo changes puts the view back as it was
//! when the panel opened. A new view is made once it has a name.
//!
//! Notices are the places' own, not the view's: they change at once, and
//! Undo changes leaves them.

use postrinch_commands::{HOME, SocialViewEntry};
use postrinch_store::GroupRef;
use rinch::batch;

use crate::edit_saves::{Removal, save_soon};
use crate::social_edit::SocialEdit;
use crate::state::{State, View};

impl State {
    /// ✎ on a view's row: open the panel on it, or close it when it is
    /// open on it already. The view opens too, so the panel stands beside
    /// what it changes.
    pub fn toggle_social_edit(self, id: &str) {
        let open = self
            .social
            .edit
            .with(|e| e.as_ref().is_some_and(|e| e.is_of(id)));
        self.close_social_panel();
        if open {
            return;
        }
        let Some(entry) = self.stored_social_view(id) else {
            return;
        };
        batch(|| {
            if self.social.open.get() != id {
                self.show_social_view(id);
            }
            self.social.edit.set(Some(SocialEdit::of(&entry)));
        });
    }

    /// The view as it is stored now, which may be newer than the sidebar's.
    pub(crate) fn stored_social_view(self, id: &str) -> Option<SocialViewEntry> {
        crate::actions::commands()?.social_view(id).ok()
    }

    /// "New view…": the panel on a view not made yet. The button again
    /// starts another, keeping the first if it has a name.
    pub fn new_social_view(self) {
        self.close_social_panel();
        self.social.edit.set(Some(SocialEdit::new_view()));
    }

    /// Change the panel's draft, which is kept a moment later.
    pub fn change_social_edit(self, change: impl FnOnce(&mut SocialEdit)) {
        let Some(mut edit) = self.social.edit.get() else {
            return;
        };
        change(&mut edit);
        edit.error = None;
        let n = edit.saves.change();
        self.social.edit.set(Some(edit));
        save_soon(self.social.edit_due, n);
    }

    /// Keep the panel's changes now, if there are any and they can be
    /// kept; what the commands refuse is said in the panel. A new view is
    /// made, and opened, once it has a name.
    pub(crate) fn keep_social_edit(self) {
        let Some(mut edit) = self.social.edit.get() else {
            return;
        };
        if !edit.saves.waiting() {
            return;
        }
        // A new view without a name yet waits quietly for one; the panel
        // says so.
        if edit.is_new() && edit.unnamed() {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let made = edit.is_new();
        let stored = if made {
            Ok(())
        } else {
            commands
                .social_view(&edit.kept.id)
                .map(|stored| edit.adopt(&stored.view))
        };
        let kept = stored.and_then(|()| {
            let groups = commands.social_group_refs()?;
            let groups: Vec<GroupRef> = groups.into_iter().map(|(at, _)| at).collect();
            edit.drop_gone(&commands.social_place_refs()?, &groups);
            let mut view = edit.draft.clone();
            view.name = view.name.trim().to_owned();
            if view == edit.kept {
                return Ok(view);
            }
            commands.save_social_view(&view)
        });
        match kept {
            Ok(view) => {
                let id = view.id.clone();
                edit.keep(view);
                batch(|| {
                    self.social.edit.set(Some(edit));
                    if made {
                        self.show_social_view(&id);
                    }
                    self.bump_social();
                });
            }
            Err(e) => {
                edit.error = Some(crate::social_said::said_command(&e));
                self.social.edit.set(Some(edit));
            }
        }
    }

    /// Close the panel, keeping what can be kept of its changes.
    pub fn finish_social_edit(self) {
        self.keep_social_edit();
        if let Some(edit) = self.social.edit.get() {
            self.told_kept(&edit.kept.id, &edit.saves, edit.error);
            batch(|| {
                self.social.bell.set(None);
                self.social.edit.set(None);
            });
        }
    }

    /// Whether the group panel is open, on a group that is listed.
    pub fn group_panel_open(self) -> bool {
        let open = self.social.join.invites.open.get();
        open.is_some_and(|at| self.social.join.group(&at).is_some())
    }

    /// Whether a panel has the right pane.
    pub fn social_panel_open(self) -> bool {
        self.social.edit.with(Option::is_some) || self.group_panel_open()
    }

    /// Whether the panel is on a view not made yet, which has nothing to
    /// show beside it.
    pub fn making_social_view(self) -> bool {
        let edit = self.social.edit;
        edit.with(|e| e.as_ref().is_some_and(SocialEdit::is_new))
    }

    /// Whether a panel hides what is open, the stream with it: in a narrow
    /// window, in a conversation's place, or while a view is being made.
    pub fn social_stream_hidden(self) -> bool {
        let covers = self.social.messages.narrow.get() || self.in_messages();
        self.making_social_view() || (covers && self.social_panel_open())
    }

    /// Escape with a message's ☺ or ⋯ menu open in Social: close it, as a
    /// click elsewhere does. `false` when none is.
    pub fn escape_social_menu(self) -> bool {
        let menu = self.social.stream.menu;
        if self.view.get() != View::Social || menu.with(Option::is_none) {
            return false;
        }
        menu.set(None);
        true
    }

    /// Escape: close the panel that has the right pane. `false` when none
    /// has, or while what is open over it takes the key.
    pub fn escape_social_panel(self) -> bool {
        let ui = self.social;
        let over = ui.bell.with(Option::is_some)
            || ui.full.with(Option::is_some)
            || ui.join.adding.get()
            || ui.join.link.open.get()
            || ui.stream.menu.with(Option::is_some)
            || ui.stream.deleting.with(Option::is_some)
            || ui.accounts.add.step.with(Option::is_some);
        if over || !self.social_panel_open() {
            return false;
        }
        self.close_social_panel();
        true
    }

    /// Close whichever panel has the right pane, keeping what can be kept
    /// of its changes: something else opens there.
    pub(crate) fn close_social_panel(self) {
        self.finish_social_edit();
        self.social.join.invites.close();
    }

    /// Put the view back as it was when the panel opened, and keep that.
    /// What others changed since stays as they have it.
    pub fn undo_social_edit(self) {
        self.change_social_edit(|edit| {
            if let Some(stored) = self.stored_social_view(&edit.kept.id) {
                edit.adopt(&stored.view);
            }
            edit.undo();
        });
        self.keep_social_edit();
    }

    /// The foot's left button, once confirmed where it asks: delete the
    /// person's view (opening Home if it was open), or put a built-in view
    /// back as it first was, its panel staying open on it.
    pub fn remove_social_edit(self) {
        let Some(edit) = self.social.edit.get() else {
            return;
        };
        let (Some(removal), Some(commands)) = (edit.removal(), crate::actions::commands()) else {
            return;
        };
        let id = edit.kept.id.clone();
        if let Err(e) = commands.remove_social_view(&id) {
            self.say_in_social_edit(crate::social_said::said_command(&e));
            return;
        }
        batch(|| {
            self.social.bell.set(None);
            match (removal, edit.put_back()) {
                (Removal::PutBack, Some(back)) => self.social.edit.set(Some(back)),
                _ => {
                    self.social.edit.set(None);
                    if self.social.open.get() == id {
                        self.show_social_view(HOME);
                    }
                }
            }
            self.bump_social();
        });
    }

    /// What went wrong, said in the panel.
    pub(crate) fn say_in_social_edit(self, why: String) {
        self.social.edit.update(|e| {
            if let Some(e) = e {
                e.error = Some(why);
            }
        });
    }
}

#[cfg(test)]
#[path = "social_keep_tests.rs"]
mod tests;
