//! A store of Ada's account with two channels, and a composer, for the
//! composer's tests. Each lives in a directory of its own, and is what the
//! window's commands act on in the test's thread.

use std::rc::Rc;

use postrinch_commands::Commands;
use postrinch_store::{
    DraftMedia, GroupFound, PlaceCursors, PlaceKind, PlaceRef, SocialAccount, SocialAccountState,
    SocialDraft, SocialGroup, SocialMessage, SocialPlace, Store,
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

    /// Keep a message in #general, by `author`.
    pub fn put(&self, id: &str, author: &str, created: i64) -> MessageAt {
        let m = SocialMessage {
            account: ADA.into(),
            place: GENERAL.into(),
            id: id.into(),
            author: author.into(),
            kind: "message".into(),
            created,
            parent: None,
            deleted: false,
            mentions_me: false,
            unread: author != ADA,
            message: json!({ "id": id, "content": { "mime": "text/plain", "text": "hi" } }),
            reactions: vec![],
        };
        self.store.put_social_message(&m, "hi").unwrap();
        MessageAt {
            account: ADA.into(),
            place: GENERAL.into(),
            id: id.into(),
        }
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
    }
}
