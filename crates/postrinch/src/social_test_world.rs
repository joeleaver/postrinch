//! A store of Ada's account with two channels, and a composer, for the
//! composer's tests. Each lives in a directory of its own, and is what the
//! window's commands act on in the test's thread.

use std::rc::Rc;

use postrinch_commands::Commands;
use postrinch_store::{
    DraftMedia, GroupFound, PlaceCursors, PlaceKind, PlaceRef, ReadAs, SocialAccount,
    SocialAccountState, SocialCount, SocialDraft, SocialFilters, SocialGroup, SocialMessage,
    SocialPlace, SocialView, Store,
};
use rinch::prelude::Signal;
use serde_json::json;

use crate::social_compose::{Composer, TrayItem, TrayKind, WriteTo};
use crate::social_stream::MessageAt;

pub const ADA: &str = "ada@groups.example";
pub const GENERAL: &str = "https://groups.example/api/groups/g1/channels/general";
pub const HELP: &str = "https://groups.example/api/groups/g1/channels/help";

const GROUP: &str = "https://groups.example/api/groups/g1";

pub struct World {
    _dir: tempfile::TempDir,
    pub store: Store,
    pub commands: Commands,
    pub c: Composer,
}

pub fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store
        .put_social_account(&SocialAccount {
            actor: ADA.into(),
            state: SocialAccountState::Active,
            profile: None,
            settings: None,
            key_id: Some("dk_1".into()),
            added: None,
            read_guessed: Default::default(),
            keeps_read_markers: false,
        })
        .unwrap();
    store
        .put_social_group(&SocialGroup {
            account: ADA.into(),
            uri: GROUP.into(),
            provider: "groups.example".into(),
            group: json!({ "id": GROUP, "name": "Home group" }),
            role: Some("member".into()),
            found: GroupFound::Member,
            notices: None,
            asked_page: None,
            unconfirmed: false,
        })
        .unwrap();
    for (id, name) in [(GENERAL, "general"), (HELP, "help")] {
        store
            .put_social_place(&SocialPlace {
                account: ADA.into(),
                id: id.into(),
                kind: PlaceKind::Channel,
                group: Some(GROUP.into()),
                followed: true,
                last_activity: None,
                object: json!({ "id": id, "name": name }),
                cursors: PlaceCursors::default(),
                read_marker: None,
                notices: None,
                muted: false,
            })
            .unwrap();
    }
    let commands = Commands::new(store.clone());
    crate::actions::init(Rc::new(commands.clone()), None);
    World {
        _dir: dir,
        store,
        commands,
        c: Composer::new(Signal::new(Vec::new())),
    }
}

impl World {
    /// The drafts kept.
    pub fn drafts(&self) -> Vec<SocialDraft> {
        self.commands.social_drafts().unwrap()
    }

    /// A view of both channels, without filters, read as a stream.
    pub fn view(&self) -> String {
        let place = |id: &str| to(id).place;
        let view = SocialView {
            id: "both".into(),
            order: 0,
            name: "Both".into(),
            places: vec![place(GENERAL), place(HELP)],
            groups: Vec::new(),
            filters: SocialFilters::default(),
            read_as: ReadAs::Stream,
            replies: Default::default(),
            count: SocialCount::default(),
        };
        self.store.put_social_view(&view).unwrap();
        view.id
    }

    /// The window, with the view of both channels open, its places
    /// loaded, and every place the editor may post to.
    pub fn window(&self) -> crate::state::State {
        let state = crate::state::State::new();
        let view = self.view();
        let places = self.commands.social_view_places(&view).unwrap();
        state.social.open.set(view.clone());
        state.social.places.set((view, places));
        let all = self.commands.social_places().unwrap();
        state.social.writer.places.set(all);
        state
    }

    /// Keep a message in #general, by `author`.
    pub fn put(&self, id: &str, author: &str, created: i64) -> MessageAt {
        self.put_in(GENERAL, id, author, created)
    }

    /// Keep a message in a channel, by `author`.
    pub fn put_in(&self, place: &str, id: &str, author: &str, created: i64) -> MessageAt {
        let m = message(place, id, author, created);
        self.store.put_social_message(&m, "hi").unwrap();
        MessageAt {
            account: ADA.into(),
            place: place.into(),
            id: id.into(),
        }
    }
}

/// A message in a channel of Ada's, unread unless she wrote it.
pub fn message(place: &str, id: &str, author: &str, created: i64) -> SocialMessage {
    SocialMessage {
        account: ADA.into(),
        place: place.into(),
        id: id.into(),
        author: author.into(),
        kind: "message".into(),
        created,
        seq: 0,
        parent: None,
        deleted: false,
        mentions_me: false,
        unread: author != ADA,
        message: json!({ "id": id, "content": { "mime": "text/plain", "text": "hi" } }),
        reactions: vec![],
    }
}

pub fn to(id: &str) -> WriteTo {
    WriteTo {
        place: PlaceRef {
            account: ADA.into(),
            id: id.into(),
        },
        reply_to: None,
    }
}

/// A file as the tray has it: one already up, which needs no reading.
pub fn file(id: &str) -> TrayItem {
    TrayItem {
        n: 0,
        media: DraftMedia::Uploaded {
            attachment: json!({ "id": id, "mime": "text/plain" }),
        },
        name: id.into(),
        size: None,
        kind: TrayKind::File,
        thumb: None,
        hold: None,
    }
}
