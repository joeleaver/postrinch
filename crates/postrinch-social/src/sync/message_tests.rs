//! Tests of keeping a provider's messages: what is kept of each, and in
//! what order.

use serde_json::json;

use super::*;

fn message(value: serde_json::Value) -> Message {
    serde_json::from_value(value).unwrap()
}

fn reader_parts() -> (Actor, Authority) {
    let host = Authority::canonicalize("a.example").unwrap();
    (Actor::new("ada", host.clone()).unwrap(), host)
}

#[test]
fn a_message_is_kept_with_its_text_mentions_and_reactions() {
    let (ada, host) = reader_parts();
    let reader = Reader {
        account: &ada,
        place: "https://a.example/api/groups/g/channels/c",
        host: &host,
    };
    let m = message(json!({
        "id": "msg_2", "author": "bob@a.example", "type": "message",
        "content": { "text": "Hi @ada, see <b>this</b>", "mime": "text/html" },
        "attachments": [],
        "reference": { "type": "reply", "id": "msg_1" },
        "createdAt": "2026-01-01T12:00:00Z",
    }));
    let reaction = |author: &str| -> Reaction {
        serde_json::from_value(json!({
            "id": format!("r_{author}"), "author": format!("{author}@a.example"),
            "key": "heart", "reference": { "type": "message", "id": "msg_2" },
            "createdAt": "2026-01-01T12:01:00Z",
        }))
        .unwrap()
    };
    let held = Held {
        holder: host.clone(),
        message: m,
        reactions: vec![reaction("ada"), reaction("carl")],
    };
    let kept = keep(&reader, &held, true);
    let k = &kept.message;
    assert_eq!(k.parent.as_deref(), Some("msg_1"));
    assert_eq!(k.kind, "message");
    assert!(k.mentions_me);
    assert!(k.unread);
    assert_eq!(k.created, 1_767_268_800_000);
    assert_eq!(
        k.reactions,
        vec![ReactionSum {
            key: "heart".into(),
            count: 2,
            mine: true
        }]
    );
    assert!(kept.search_text.starts_with("bob@a.example"));
    assert!(
        kept.search_text.contains("see this"),
        "{}",
        kept.search_text
    );
    assert!(!kept.search_text.contains("<b>"));
}

#[test]
fn a_tombstone_mentions_no_one() {
    let (ada, host) = reader_parts();
    let reader = Reader {
        account: &ada,
        place: "p",
        host: &host,
    };
    let m = message(json!({
        "id": "msg_9", "author": "bob@a.example", "type": "message",
        "attachments": [], "createdAt": "2026-01-01T12:00:00Z",
        "deletedAt": "2026-01-01T12:05:00Z",
    }));
    let held = Held {
        holder: host.clone(),
        message: m,
        reactions: Vec::new(),
    };
    let kept = keep(&reader, &held, false);
    assert!(kept.message.deleted);
    assert!(!kept.message.mentions_me);
    assert_eq!(kept.search_text, "bob@a.example");
}

#[test]
fn a_page_is_put_in_order_with_its_reactions() {
    let items: Vec<TimelineItem> = serde_json::from_value(json!([
        { "id": "msg_2", "author": "bob@a.example", "type": "message",
          "content": { "text": "two", "mime": "text/plain" }, "attachments": [],
          "createdAt": "2026-01-01T12:02:00Z" },
        { "id": "r_1", "author": "bob@a.example", "key": "+1",
          "reference": { "type": "message", "id": "msg_1" },
          "createdAt": "2026-01-01T12:03:00Z" },
        { "id": "msg_1", "author": "bob@a.example", "type": "message",
          "content": { "text": "one", "mime": "text/plain" }, "attachments": [],
          "createdAt": "2026-01-01T12:01:00Z" },
    ]))
    .unwrap();
    let (_, host) = reader_parts();
    let page = held_by(&host, items);
    let ids: Vec<&str> = page.iter().map(|h| h.message.id.as_str()).collect();
    assert_eq!(ids, ["msg_1", "msg_2"]);
    assert_eq!(page[0].reactions.len(), 1);
    assert!(page[1].reactions.is_empty());
}

#[test]
fn one_id_from_both_sides_of_a_conversation_is_two_messages() {
    let (ada, home) = reader_parts();
    let away = Authority::canonicalize("b.example").unwrap();
    let reader = Reader {
        account: &ada,
        place: "dm_1",
        host: &home,
    };
    let m = |author: &str, minute: u8| -> Message {
        message(json!({
            "id": "msg_1", "author": author, "type": "message",
            "content": { "text": "x", "mime": "text/plain" }, "attachments": [],
            "reference": { "type": "reply", "id": "msg_0" },
            "createdAt": format!("2026-01-01T12:0{minute}:00Z"),
        }))
    };
    let mut held = vec![
        Held {
            holder: away.clone(),
            message: m("ada@a.example", 2),
            reactions: Vec::new(),
        },
        Held {
            holder: home.clone(),
            message: m("erin@b.example", 1),
            reactions: Vec::new(),
        },
    ];
    in_order(&mut held);
    let kept: Vec<_> = held
        .iter()
        .map(|h| keep(&reader, h, false).message)
        .collect();
    assert_eq!(kept[0].id, "msg_1");
    assert_eq!(kept[0].parent.as_deref(), Some("msg_0"));
    let there = "https://b.example/api/dms/dm_1/messages/";
    assert_eq!(kept[1].id, format!("{there}msg_1"));
    assert_eq!(kept[1].parent, Some(format!("{there}msg_0")));
}

#[test]
fn a_reply_names_a_parent_on_the_other_side_by_its_provider() {
    let (ada, home) = reader_parts();
    let away = Authority::canonicalize("b.example").unwrap();
    let reader = Reader {
        account: &ada,
        place: "dm_1",
        host: &home,
    };
    let reply = |provider: Option<&str>| -> Kept {
        let mut reference = json!({ "type": "reply", "id": "msg_0" });
        if let Some(p) = provider {
            reference["provider"] = json!(p);
        }
        let held = Held {
            holder: away.clone(),
            message: message(json!({
                "id": "msg_5", "author": "ada@a.example", "type": "message",
                "content": { "text": "x", "mime": "text/plain" }, "attachments": [],
                "reference": reference, "createdAt": "2026-01-01T12:00:00Z",
            })),
            reactions: Vec::new(),
        };
        keep(&reader, &held, false)
    };
    let there = "https://b.example/api/dms/dm_1/messages/msg_0";
    // Ada's reply, held at Erin's provider, to a message Erin sent
    // her, held at Ada's home: its parent keeps its bare id.
    assert_eq!(
        reply(Some("a.example")).message.parent.as_deref(),
        Some("msg_0")
    );
    // Absent, or naming the holder itself, is the holder's own message.
    assert_eq!(reply(None).message.parent.as_deref(), Some(there));
    assert_eq!(
        reply(Some("b.example")).message.parent.as_deref(),
        Some(there)
    );
}

#[test]
fn a_reaction_naming_another_provider_is_on_no_message_of_the_page() {
    let items: Vec<TimelineItem> = serde_json::from_value(json!([
        { "id": "msg_1", "author": "bob@a.example", "type": "message",
          "content": { "text": "one", "mime": "text/plain" }, "attachments": [],
          "createdAt": "2026-01-01T12:01:00Z" },
        { "id": "r_1", "author": "bob@a.example", "key": "+1",
          "reference": { "type": "message", "id": "msg_1", "provider": "b.example" },
          "createdAt": "2026-01-01T12:03:00Z" },
        { "id": "r_2", "author": "bob@a.example", "key": "ok",
          "reference": { "type": "message", "id": "msg_1", "provider": "a.example" },
          "createdAt": "2026-01-01T12:04:00Z" },
    ]))
    .unwrap();
    let (_, host) = reader_parts();
    let page = held_by(&host, items);
    let keys: Vec<&str> = page[0].reactions.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, ["ok"]);
}

#[test]
fn a_private_message_is_held_by_its_recipients_home() {
    let actor = |a: &str| Actor::parse_canonical(a).unwrap();
    let (ada, erin) = (actor("ada@a.example"), actor("erin@b.example"));
    let conversation = DmConversation {
        id: postrinch_ofscp::ofscp_core::dm_id(&ada, &erin),
        participants: [ada, erin],
        last_message: None,
        updated_at: "2026-01-01T12:00:00Z".parse().unwrap(),
        consent: None,
        metadata: Vec::new(),
    };
    let held = |author: &str| dm_holder(&conversation, &actor(author)).map(|h| h.to_string());
    assert_eq!(held("ada@a.example").as_deref(), Some("b.example"));
    assert_eq!(held("erin@b.example").as_deref(), Some("a.example"));
    assert_eq!(held("bob@a.example"), None);
}

#[test]
fn messages_of_one_instant_keep_the_order_the_page_gave() {
    // Newest first, as pages are: "10" came after "9" in the same minute,
    // though as text it sorts first.
    let items: Vec<TimelineItem> = serde_json::from_value(json!([
        { "id": "10", "author": "bob@a.example", "type": "message",
          "content": { "text": "ten", "mime": "text/plain" }, "attachments": [],
          "createdAt": "2026-01-01T12:01:00Z" },
        { "id": "9", "author": "bob@a.example", "type": "message",
          "content": { "text": "nine", "mime": "text/plain" }, "attachments": [],
          "createdAt": "2026-01-01T12:01:00Z" },
        { "id": "11", "author": "bob@a.example", "type": "message",
          "content": { "text": "eleven", "mime": "text/plain" }, "attachments": [],
          "createdAt": "2026-01-01T12:00:00Z" },
    ]))
    .unwrap();
    let (_, host) = reader_parts();
    let mut page = held_by(&host, items);
    let ids =
        |page: &[Held]| -> Vec<String> { page.iter().map(|h| h.message.id.to_string()).collect() };
    assert_eq!(ids(&page), ["11", "9", "10"]);
    in_order(&mut page);
    assert_eq!(ids(&page), ["11", "9", "10"]);
}
