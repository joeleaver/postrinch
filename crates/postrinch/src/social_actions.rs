//! What the person does in Social mode, through the `social/` commands:
//! opening a view and choosing its tab, following a channel, a place's or
//! group's notices, and muting a private conversation. The view panel is in
//! social_keep.rs.
//! Each change is written at once, then what is shown loads again.

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::{GroupRef, Notices, PlaceRef};
use rinch::batch;

use crate::notice_object::Object;
use crate::state::State;

impl State {
    /// Open a view, on All, at its newest, also when it is open already.
    /// An open panel closes, its changes kept.
    pub fn open_social_view(self, id: &str) {
        self.close_social_panel();
        batch(|| {
            self.leave_joining();
            self.show_social_view(id);
        });
    }

    /// Have a view be the open one, on All, at its newest.
    pub(crate) fn show_social_view(self, id: &str) {
        // What was being written is kept as its draft.
        self.social.writer.close();
        self.social.messages.close();
        self.social.tab.set(None);
        self.start_social_stream();
        self.social.open.set(id.to_owned());
    }

    /// Choose a tab, a place of the open view or `None` for All: it opens
    /// at its newest, also when it is chosen already.
    pub fn choose_social_tab(self, tab: Option<PlaceRef>) {
        batch(|| {
            self.social.messages.close();
            self.start_social_stream();
            self.social.tab.set(tab);
        });
    }

    /// Show a stream from its newest, with nothing open beside it: no
    /// thread, and no post, which is of the stream left.
    fn start_social_stream(self) {
        self.social.stream.reset();
        self.close_social_post();
    }

    /// Follow a channel, or stop following it.
    pub fn follow_social_place(self, place: &SocialPlaceInfo) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let on = !place.place.followed;
        let (account, id) = (&place.place.account, &place.place.id);
        let attempt = self
            .error
            .start("follow a channel", Object::place(account, id));
        let followed = commands.follow_social_place(account, id, on);
        if attempt.ended(followed).is_some() {
            self.queued(account);
        }
    }

    /// How a channel tells the person of new messages.
    pub fn set_place_notices(self, place: &PlaceRef, notices: Option<Notices>) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        match commands.set_social_place_notices(&place.account, &place.id, notices) {
            Ok(_) => self.queued(&place.account),
            Err(e) => self.say_in_social_edit(crate::social_said::said_command(&e)),
        }
    }

    /// How a group's channels tell the person of new messages.
    pub fn set_group_notices(self, group: &GroupRef, notices: Option<Notices>) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        match commands.set_social_group_notices(&group.account, &group.uri, notices) {
            Ok(_) => self.queued(&group.account),
            Err(e) => self.say_in_social_edit(crate::social_said::said_command(&e)),
        }
    }

    /// Mute a private conversation on this computer, or hear it again.
    pub fn mute_conversation(self, place: &PlaceRef, muted: bool) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        match commands.mute_social_conversation(&place.account, &place.id, muted) {
            Ok(_) => self.bump_social(),
            Err(e) => self.say_in_social_edit(crate::social_said::said_command(&e)),
        }
    }

    pub(crate) fn bump_social(self) {
        self.social.changed.update(|n| *n += 1);
    }

    /// A change was queued for `account`'s outbox: it shows at once, and
    /// the engine is told to send it now.
    fn queued(self, account: &str) {
        self.bump_social();
        crate::social_engine::nudge_outbox(account);
    }
}
