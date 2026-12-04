//! The world the Social tests share: Ada's account on groups.example, with
//! a channel and a private conversation, and Carl's on other.example; and
//! an agent connected over loopback with the reach a test gives it.

use std::net::TcpListener;
use std::sync::Arc;

use postrinch_agents::client::Client;
use postrinch_agents::{Agents, Reach};
use postrinch_commands::Commands;
use postrinch_store::{
    GroupFound, PlaceCursors, PlaceKind, SocialAccount, SocialAccountState, SocialGroup,
    SocialMessage, SocialPlace, Store,
};
use serde_json::json;

pub const ADA: &str = "ada@groups.example";
pub const CARL: &str = "carl@other.example";
/// Who writes to Ada's places.
pub const BOB: &str = "bob@far.example";

const GROUP: &str = "https://groups.example/api/groups/g1";
/// Ada's channel, which she follows.
pub const GENERAL: &str = "https://groups.example/api/groups/g1/channels/general";
/// Ada's private conversation with Bob.
pub const DM: &str = "dm_bob";
const CARL_GROUP: &str = "https://other.example/api/groups/g3";
pub const CARL_CHANNEL: &str = "https://other.example/api/groups/g3/channels/lobby";

pub struct World {
    _dir: tempfile::TempDir,
    pub store: Store,
    /// The window's commands, which see every account.
    pub commands: Commands,
    /// The agent's connection.
    pub client: Client,
}

impl World {
    /// The world, with an agent that reaches `reach`.
    pub fn new(reach: Reach) -> World {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        store.put_social_account(&account(ADA, "Ada")).unwrap();
        store.put_social_account(&account(CARL, "Carl")).unwrap();
        store.put_social_group(&group(ADA, GROUP)).unwrap();
        store.put_social_group(&group(CARL, CARL_GROUP)).unwrap();
        store
            .put_social_place(&channel(ADA, GENERAL, GROUP, "general"))
            .unwrap();
        store
            .put_social_place(&channel(CARL, CARL_CHANNEL, CARL_GROUP, "lobby"))
            .unwrap();
        store.put_social_place(&conversation(ADA, DM)).unwrap();

        let agents_path = dir.path().join("agents.json");
        let mut agents = Agents::load(&agents_path).unwrap();
        let (_, key) = agents.create("Test agent", reach).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let commands = Commands::new(store.clone());
        postrinch_agents::serve::start_on(
            listener,
            commands.clone(),
            agents_path,
            postrinch_agents::serve::Hooks {
                on_change: Arc::new(|_| {}),
                remote: None,
                ink: crate::ink::inked(),
            },
        )
        .unwrap();
        World {
            _dir: dir,
            store,
            commands,
            client: Client::new(addr, Some(key)),
        }
    }

    /// A chat line from Bob in one of Ada's places, unread.
    pub fn chat(&self, place: &str, id: &str, created: i64, reply_to: Option<&str>, text: &str) {
        let mut message = message(place, id, created, "message", json!({ "text": text }));
        message.parent = reply_to.map(str::to_owned);
        self.store.put_social_message(&message, text).unwrap();
    }

    /// Keep `message` as sync would.
    pub fn put(&self, message: &SocialMessage) {
        self.store.put_social_message(message, "").unwrap();
    }

    /// An article of Bob's in one of Ada's places, unread.
    pub fn article(&self, place: &str, id: &str, created: i64, title: &str, body: &str) {
        let message = message(
            place,
            id,
            created,
            "article",
            json!({ "title": title, "text": body }),
        );
        self.store.put_social_message(&message, body).unwrap();
    }

    /// Give one of Ada's places the name its group chose.
    pub fn rename(&self, place: &str, name: &str) {
        self.store
            .change_social_place(ADA, place, |p| p.object["name"] = name.into())
            .unwrap();
    }
}

fn account(actor: &str, name: &str) -> SocialAccount {
    SocialAccount {
        actor: actor.into(),
        state: SocialAccountState::Active,
        profile: Some(json!({ "handle": actor.split('@').next(), "displayName": name })),
        settings: None,
        key_id: Some("dk_1".into()),
        added: None,
        read_guessed: Default::default(),
        keeps_read_markers: false,
    }
}

fn group(account: &str, uri: &str) -> SocialGroup {
    SocialGroup {
        account: account.into(),
        uri: uri.into(),
        provider: uri
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap()
            .into(),
        group: json!({ "id": uri, "name": "A group" }),
        role: Some("member".into()),
        found: GroupFound::Member,
        notices: None,
        asked_page: None,
        unconfirmed: false,
    }
}

fn channel(account: &str, id: &str, group: &str, name: &str) -> SocialPlace {
    SocialPlace {
        account: account.into(),
        id: id.into(),
        kind: PlaceKind::Channel,
        group: Some(group.into()),
        followed: true,
        last_activity: None,
        object: json!({ "id": id, "name": name }),
        cursors: PlaceCursors::default(),
        read_marker: None,
        notices: None,
        muted: false,
    }
}

fn conversation(account: &str, id: &str) -> SocialPlace {
    SocialPlace {
        account: account.into(),
        id: id.into(),
        kind: PlaceKind::Conversation,
        group: None,
        followed: true,
        last_activity: None,
        object: json!({ "id": id, "participants": [account, BOB] }),
        cursors: PlaceCursors::default(),
        read_marker: None,
        notices: None,
        muted: false,
    }
}

/// A message of Bob's to Ada, with `fields` (its title, its text) as the
/// provider gave them.
pub fn message(
    place: &str,
    id: &str,
    created: i64,
    kind: &str,
    fields: serde_json::Value,
) -> SocialMessage {
    let mut object = json!({
        "id": id,
        "author": BOB,
        "type": kind,
        "content": { "mime": "text/markdown", "text": fields["text"] },
    });
    if let Some(title) = fields.get("title") {
        object["title"] = title.clone();
    }
    SocialMessage {
        account: ADA.into(),
        place: place.into(),
        id: id.into(),
        author: BOB.into(),
        kind: kind.into(),
        created,
        seq: 0,
        parent: None,
        deleted: false,
        mentions_me: false,
        unread: true,
        message: object,
        reactions: vec![],
    }
}
