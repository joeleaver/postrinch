//! Messages, the private conversations (docs/ofscp.md row 19, the Social
//! mockup's "Messages" states): the list of people beside the conversation
//! chosen. What each row and the conversation's head say is worked out
//! here, plainly, so it is tested without a window. There is no "All":
//! what is written always goes to the one conversation shown.

use postrinch_commands::{
    MESSAGES, SocialAccountInfo, SocialConversation, SocialLast, SocialPlaceInfo,
};
use postrinch_ofscp::ofscp_core::wire::Availability;
use postrinch_store::{PlaceKind, PlaceRef};
use rinch::{Effect, untracked};

use crate::social_stream_load::place_label;
use crate::social_ui::place_ref;
use crate::state::State;

/// A conversation chosen that is not listed: on its way (a notice's, or
/// one just started), or gone with its account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Awaited {
    Opening,
    Gone,
}

/// The line under a row's name: the last thing said, "You:" before the
/// person's own.
pub fn last_line(last: Option<&SocialLast>) -> String {
    let Some(last) = last else {
        return String::new();
    };
    let said = match (last.deleted, last.text.is_empty(), last.files) {
        (true, ..) => "Deleted message".to_owned(),
        (false, true, 1) => "1 file".to_owned(),
        (false, true, n) if n > 1 => format!("{n} files"),
        _ => last.text.clone(),
    };
    if last.mine {
        format!("You: {said}")
    } else {
        said
    }
}

/// What presence is called in the conversation's head; nothing while it is
/// not known.
pub fn presence_word(presence: Option<Availability>) -> &'static str {
    match presence {
        Some(Availability::Online) => "online",
        Some(Availability::Away) => "away",
        Some(Availability::Dnd) => "do not disturb",
        Some(Availability::Offline) => "offline",
        _ => "",
    }
}

/// The class of a face's presence dot: none is shown for someone offline,
/// or whose presence is not known.
pub fn presence_class(presence: Option<Availability>) -> &'static str {
    match presence {
        Some(Availability::Online) => "sdm-dot",
        Some(Availability::Away) => "sdm-dot away",
        Some(Availability::Dnd) => "sdm-dot dnd",
        _ => "sdm-dot none",
    }
}

/// The conversation Messages opens at: the one something was last said in,
/// of those that are among the view's `places`.
pub fn newest(list: &[SocialConversation], places: &[SocialPlaceInfo]) -> Option<PlaceRef> {
    list.iter()
        .map(|c| place_ref(&c.place))
        .find(|r| places.iter().any(|p| crate::social_ui::is_place(p, r)))
}

/// The line under a row's name says whom it is to first, where that is an
/// account other than the first of several.
pub fn row_to(accounts: &[SocialAccountInfo], account: &str) -> Option<String> {
    let first = accounts.first()?;
    (!first.actor.eq_ignore_ascii_case(account)).then(|| format!("to @{account} \u{b7} "))
}

/// What the head says of a conversation under the name: the address,
/// presence, and which of several accounts it is had as.
pub fn head_line(address: &str, word: &str, accounts: usize, account: &str) -> String {
    let mut line = address.to_owned();
    if !word.is_empty() {
        line += &format!(" \u{b7} {word}");
    }
    if accounts > 1 {
        line += &format!(" \u{b7} you are @{account}");
    }
    line
}

impl State {
    /// Whether Messages is open.
    pub fn in_messages(self) -> bool {
        self.social.open.get() == MESSAGES
    }

    /// The conversation Messages shows.
    pub fn open_conversation(self) -> Option<SocialPlaceInfo> {
        let tab = self.in_messages().then(|| self.social.open_tab())??;
        self.social
            .open_places()
            .into_iter()
            .find(|p| crate::social_ui::is_place(p, &tab))
    }

    /// What Messages says while the conversation chosen is not listed yet
    /// ([`State::keep_conversation`] waits for it): `None` while it is, once
    /// it was shown, or while none is chosen.
    pub fn awaited_conversation(self) -> Option<Awaited> {
        if !self.in_messages() || self.social.open_tab().is_some() {
            return None;
        }
        let tab = self.social.tab.get()?;
        // One shown already and gone since is not waited for: Messages
        // says what it says with none listed.
        if self
            .social
            .messages
            .shown
            .with(|shown| shown.as_ref() == Some(&tab))
        {
            return None;
        }
        // Before the accounts are loaded (or while they could not be),
        // none is known gone.
        let known = self.social.messages.accounts_known.get();
        if !known || self.social.open_entry().is_none() {
            return Some(Awaited::Opening);
        }
        let kept = self.social.messages.accounts.with(|accounts| {
            accounts
                .iter()
                .any(|a| a.actor.eq_ignore_ascii_case(&tab.account))
        });
        Some(if kept {
            Awaited::Opening
        } else {
            Awaited::Gone
        })
    }

    /// Have Messages show a conversation: the newest, when none is chosen
    /// or the one shown is gone. One chosen that is not listed yet (a
    /// notice's, of a new conversation) is waited for, and no other is
    /// shown in its place. Once shown it stays, whatever arrives in
    /// others, so that what is being written keeps its recipient. A new one
    /// being started keeps its place, and a narrow window shows the list.
    pub fn keep_conversation(self) {
        Effect::new(move || {
            if !self.in_messages() || self.social.open_entry().is_none() {
                return;
            }
            let ui = self.social.messages;
            if let Some(tab) = self.social.open_tab() {
                untracked(|| ui.shown.set(Some(tab)));
                return;
            }
            let awaits = self
                .social
                .tab
                .with(|tab| tab.is_some() && untracked(|| ui.shown.with(|shown| shown != tab)));
            if awaits || self.social.messages.picking.get() || self.social.messages.narrow.get() {
                return;
            }
            let places = self.social.open_places();
            let chosen = self
                .social
                .conversations
                .with(|list| newest(list.as_deref().unwrap_or_default(), &places));
            if chosen.is_some() {
                // Noted here: what an effect changes does not run it again.
                untracked(|| {
                    ui.shown.set(chosen.clone());
                    self.choose_social_tab(chosen);
                });
            }
        });
    }

    /// A row of the list: show its conversation, in the place of an open
    /// panel, which closes, its changes kept.
    pub fn open_social_conversation(self, place: PlaceRef) {
        self.close_social_panel();
        self.choose_social_tab(Some(place));
    }

    /// A place as a composer or a thread names it: the other person of a
    /// conversation by name (with their address when another has a name
    /// like theirs), a channel with its group.
    pub fn social_place_label(self, info: &SocialPlaceInfo) -> String {
        match info.place.kind {
            PlaceKind::Conversation => self.person_label(&info.place.account, &info.name),
            PlaceKind::Channel => place_label(info),
        }
    }
}

#[cfg(test)]
#[path = "social_messages_tests.rs"]
pub(crate) mod tests;
