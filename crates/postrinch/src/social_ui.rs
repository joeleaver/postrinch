//! Social mode's state (docs/ofscp.md "Organizing: views, not providers",
//! the Social mockup): the views in the sidebar with their counts and
//! marks, the open view and its places (its tabs), the tab chosen, and the
//! view panel's draft. The loader fills it while Social is shown
//! (social_load.rs); the person's changes go through the `social/`
//! commands (social_actions.rs).

use std::collections::{HashMap, HashSet};

use postrinch_commands::{
    HOME, SocialConversation, SocialGroupInfo, SocialPlaceInfo, SocialViewEntry, SocialViewTally,
};
use postrinch_store::PlaceRef;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::loader::Request;
use crate::notice_object::Thing;
use crate::social_edit::SocialEdit;
use crate::social_load::Ask;
use crate::social_shown::{GroupMark, chosen_tab};
use crate::state::{State, View};

/// Social mode's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct SocialUi {
    /// Every view, in the sidebar's order.
    pub views: Signal<Vec<SocialViewEntry>>,
    /// Each view's unread count, by view id.
    pub tallies: Signal<HashMap<String, SocialViewTally>>,
    /// The groups each view's places are in, by view id, for its mark.
    pub groups: Signal<HashMap<String, Vec<GroupMark>>>,
    /// The open view's id.
    pub open: Signal<String>,
    /// The open view's places, its tabs, with the id of the view they are
    /// of (the view open when they were loaded).
    pub places: Signal<(String, Vec<SocialPlaceInfo>)>,
    /// The private conversations, as Messages lists them; `None` until they
    /// are loaded.
    pub conversations: Signal<Option<Vec<SocialConversation>>>,
    /// What is known of the people of the conversations (social_people.rs).
    pub people: Signal<crate::social_people::People>,
    /// What else Messages shows (social_new_message.rs).
    pub messages: crate::social_new_message::MessagesUi,
    /// The tab chosen: a place, or `None` for All.
    pub tab: Signal<Option<PlaceRef>>,
    /// The view being changed or made in the panel.
    pub edit: Signal<Option<SocialEdit>>,
    /// The panel's change whose moment to be saved has come.
    pub edit_due: Signal<u64>,
    /// Whose 🔔 ▾ is open in the panel, if any's is.
    pub bell: Signal<Option<String>>,
    /// Every group and place known, for the panel's chips and to add.
    pub choices: Signal<Choices>,
    /// Every place there is, for the notices about one that is gone.
    pub here: Signal<HashSet<Thing>>,
    /// Every group there is, joined and not, for the same.
    pub groups_here: Signal<HashSet<Thing>>,
    /// Bumped by each change made here, so what is shown loads again.
    pub changed: Signal<u64>,
    /// Unread messages that get through their places' notices, for the
    /// rail's badge: loaded with the notices (notify.rs), Social shown or
    /// not.
    pub noticed: Signal<usize>,
    /// The open view's stream and thread (social_stream.rs).
    pub stream: crate::social_stream::StreamUi,
    /// The social accounts in Settings: adding them, their profiles.
    pub accounts: crate::social_accounts::SocialAccountsUi,
    /// All channels, joining groups, and the group panel.
    pub join: crate::social_join::JoinUi,
    /// The pictures of messages (social_pictures.rs).
    pub pictures: crate::social_pictures::PicturesUi,
    /// People's faces (social_faces.rs).
    pub faces: crate::social_faces::FacesUi,
    /// Messages' files on their way here (social_files.rs).
    pub files: crate::social_files::FilesUi,
    /// How far the files of messages being sent are up: bytes sent of all,
    /// by [`crate::social_media::Media::key`].
    pub sending: Signal<HashMap<String, (u64, u64)>>,
    /// The picture shown full size.
    pub full: Signal<Option<crate::social_lightbox::Lightbox>>,
    /// The video playing, and the library it plays with (social_video.rs).
    pub video: crate::social_video::VideoUi,
    /// When the edit windows of the messages shown close, so ✎ goes.
    pub edit_windows: crate::social_edit_window::EditWindows,
    /// The article and memo editor (social_writer.rs).
    pub writer: crate::social_writer::Writer,
    /// The post open in the reader (social_reader.rs).
    pub reader: crate::social_reader::ReaderUi,
    /// The drafts Drafts lists (social_drafts.rs), once loaded for it.
    pub drafts: Signal<Option<Vec<crate::social_drafts::Listed>>>,
    /// The drafts agents proposed, loaded with the lists Social shown or
    /// not (social_proposals.rs).
    pub proposals: Signal<Vec<postrinch_store::SocialDraft>>,
    /// The window's call (call_ui.rs).
    pub call: crate::call_ui::CallUi,
}

/// What the panel offers to put in a view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choices {
    pub groups: Vec<SocialGroupInfo>,
    pub places: Vec<SocialPlaceInfo>,
}

impl SocialUi {
    /// Social's state, telling the window's trouble through `notices`.
    pub fn new(notices: crate::notice_board::NoticeBoard) -> Self {
        // The editor hears of its uploads with the composers.
        let stream = crate::social_stream::StreamUi::new();
        Self {
            views: Signal::new(Vec::new()),
            tallies: Signal::new(HashMap::new()),
            groups: Signal::new(HashMap::new()),
            open: Signal::new(HOME.to_owned()),
            places: Signal::new((String::new(), Vec::new())),
            conversations: Signal::new(None),
            people: Signal::new(HashMap::new()),
            messages: crate::social_new_message::MessagesUi::new(),
            tab: Signal::new(None),
            edit: Signal::new(None),
            edit_due: Signal::new(0),
            bell: Signal::new(None),
            choices: Signal::new(Choices::default()),
            here: Signal::new(HashSet::new()),
            groups_here: Signal::new(HashSet::new()),
            changed: Signal::new(0),
            noticed: Signal::new(0),
            stream,
            accounts: crate::social_accounts::SocialAccountsUi::new(),
            join: crate::social_join::JoinUi::new(),
            pictures: crate::social_pictures::PicturesUi::new(),
            faces: crate::social_faces::FacesUi::new(),
            files: crate::social_files::FilesUi::new(),
            sending: Signal::new(HashMap::new()),
            full: Signal::new(None),
            video: crate::social_video::VideoUi::new(),
            edit_windows: crate::social_edit_window::EditWindows::new(),
            writer: crate::social_writer::Writer::new(stream.uploads, notices),
            reader: crate::social_reader::ReaderUi::new(),
            drafts: Signal::new(None),
            proposals: Signal::new(Vec::new()),
            call: crate::call_ui::CallUi::new(),
        }
    }

    /// The open view, once the views are loaded.
    pub fn open_entry(self) -> Option<SocialViewEntry> {
        let open = self.open.get();
        self.views
            .with(|v| v.iter().find(|e| e.view.id == open).cloned())
    }

    /// The open view's places, once they are loaded for it: none while
    /// another view's are still shown.
    pub fn open_places(self) -> Vec<SocialPlaceInfo> {
        let open = self.open.get();
        self.places.with(|(of, places)| {
            if *of == open {
                places.clone()
            } else {
                Vec::new()
            }
        })
    }

    /// The open view's chosen tab, while it is still one of its tabs
    /// (`None` is "All"): a saved change, a sync or reading it as a list
    /// can take the place or the tabs away.
    pub fn open_tab(self) -> Option<PlaceRef> {
        let entry = self.open_entry()?;
        let places = self.open_places();
        self.tab.with(|t| chosen_tab(&entry, &places, t.as_ref()))
    }

    /// The place the header is about: the tab chosen, or a view's only
    /// place.
    pub fn shown_place(self) -> Option<SocialPlaceInfo> {
        let places = self.open_places();
        match self.open_tab() {
            Some(tab) => places.into_iter().find(|p| is_place(p, &tab)),
            None if places.len() == 1 => places.into_iter().next(),
            None => None,
        }
    }
}

/// Whether `info` is the place `r` names.
pub fn is_place(info: &SocialPlaceInfo, r: &PlaceRef) -> bool {
    info.place.id == r.id && info.place.account.eq_ignore_ascii_case(&r.account)
}

/// A place as a view names it.
pub fn place_ref(info: &SocialPlaceInfo) -> PlaceRef {
    PlaceRef {
        account: info.place.account.clone(),
        id: info.place.id.clone(),
    }
}

impl State {
    /// Keep Social loaded while it is shown: again whenever sync changes
    /// the store, a change is made here, another view is opened, or the
    /// panel or the editor opens (for what they offer); in Drafts, also
    /// whenever the draft open is saved, for its row.
    pub fn load_social(self, ask: impl Fn(Request) + 'static) {
        let shown = Memo::new(move || self.view.get() == View::Social);
        let panel = Memo::new(move || self.social.edit.with(Option::is_some));
        let writer = Memo::new(move || self.social.writer.open.get());
        Effect::new(move || {
            self.revision.get();
            self.social.changed.get();
            if !shown.get() {
                return;
            }
            let open = self.social.open.get();
            if open == postrinch_commands::DRAFTS {
                self.social.writer.saved.get();
            }
            let panel = panel.get();
            let writer = writer.get();
            untracked(|| {
                ask(Request::Social(Ask {
                    open,
                    panel,
                    writer,
                }))
            });
        });
        self.follow_writer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_store::{PlaceCursors, PlaceKind, SocialPlace};

    fn info(account: &str, id: &str) -> SocialPlaceInfo {
        SocialPlaceInfo {
            place: SocialPlace {
                account: account.into(),
                id: id.into(),
                kind: PlaceKind::Channel,
                group: None,
                followed: false,
                last_activity: None,
                object: serde_json::json!({}),
                cursors: PlaceCursors::default(),
                read_marker: None,
                notices: None,
                muted: false,
            },
            name: id.into(),
            group_name: None,
            unread: 0,
            mentions: 0,
            may_post: Vec::new(),
            may_reply: Vec::new(),
            may_reply_to: None,
            may_react: true,
            may_moderate: false,
            call_powers: postrinch_commands::CallPowers::default(),
            group_owner: None,
            pending: None,
        }
    }

    #[test]
    fn a_place_is_named_by_its_account_in_any_spelling_and_its_id() {
        let general = info("ada@groups.example", "https://groups.example/c/1");
        let r = PlaceRef {
            account: "Ada@Groups.example".into(),
            id: "https://groups.example/c/1".into(),
        };
        assert!(is_place(&general, &r));
        assert!(!is_place(
            &info("bob@groups.example", "https://groups.example/c/1"),
            &r
        ));
        assert_eq!(place_ref(&general).id, r.id);
    }
}
