//! Rust Audio's #general as the Social mockup shows it: yesterday Mira's
//! rack with its reactions, one of them Sam's, and Tomás's latency test
//! with a thread of four replies; this morning Mira asking Sam for the
//! benchmark (edited since), and Sam's two answers in one run, which Sam
//! may still edit.

use jiff::Zoned;
use postrinch_store::{ReactionSum, SocialMessage, Store};
use serde_json::json;

use crate::DemoResult;
use crate::social::{ADA, MIRA, SAM, TOMAS, general_id};

/// A message of #general: its id, who wrote it, how long ago, the message
/// it answers, whether it mentions Sam, and what it says.
struct Said {
    id: &'static str,
    author: &'static str,
    minutes_ago: i64,
    parent: Option<&'static str>,
    mentions_me: bool,
    text: &'static str,
}

const DAY: i64 = 24 * 60;

const SAID: [Said; 10] = [
    Said {
        id: "g-rack",
        author: MIRA,
        minutes_ago: DAY + 120,
        parent: None,
        mentions_me: false,
        text: "Our new rack for the meetup! Took the whole weekend.",
    },
    Said {
        id: "g-latency",
        author: TOMAS,
        minutes_ago: DAY + 112,
        parent: None,
        mentions_me: false,
        text: "Latency test with the new `cpal` on PipeWire, 256 frames: 4.9 ms round trip.",
    },
    Said {
        id: "g-latency-1",
        author: MIRA,
        minutes_ago: DAY + 108,
        parent: Some("g-latency"),
        mentions_me: false,
        text: "Which interface is that?",
    },
    Said {
        id: "g-latency-2",
        author: TOMAS,
        minutes_ago: DAY + 102,
        parent: Some("g-latency"),
        mentions_me: false,
        text: "A Scarlett 2i2, 48 kHz.",
    },
    Said {
        id: "g-latency-3",
        author: ADA,
        minutes_ago: 240,
        parent: Some("g-latency"),
        mentions_me: false,
        text: "Same numbers on my laptop.",
    },
    Said {
        id: "g-latency-4",
        author: SAM,
        minutes_ago: 223,
        parent: Some("g-latency"),
        mentions_me: false,
        text: "Nice, thanks both.",
    },
    Said {
        id: "g-ask",
        author: MIRA,
        minutes_ago: 200,
        parent: None,
        mentions_me: true,
        text: "@sam could you post the mixer benchmark here?",
    },
    Said {
        id: "g-bench",
        author: SAM,
        minutes_ago: 189,
        parent: None,
        mentions_me: false,
        text: "Here it is: **1.8 ms** per block at 256 frames.",
    },
    Said {
        id: "g-setup",
        author: SAM,
        minutes_ago: 188,
        parent: None,
        mentions_me: false,
        text: "And the setup is in the repo's `bench/` folder.",
    },
    Said {
        id: "g-thanks",
        author: MIRA,
        minutes_ago: 186,
        parent: None,
        mentions_me: false,
        text: "Perfect, thank you!",
    },
];

/// Keep #general's messages; all read but the newest few, which
/// social.rs keeps.
pub fn put(store: &Store, now: &Zoned) -> DemoResult<()> {
    let now_ms = now.timestamp().as_millisecond();
    for said in &SAID {
        store.put_social_message(&message(said, now_ms), said.text)?;
    }
    Ok(())
}

fn message(said: &Said, now_ms: i64) -> SocialMessage {
    let created = now_ms - said.minutes_ago * 60_000;
    let mut message = json!({
        "id": said.id,
        "author": said.author,
        "type": "message",
        "content": { "mime": "text/markdown", "text": said.text },
    });
    if let Some(parent) = said.parent {
        message["parent"] = json!(parent);
    }
    match said.id {
        // Edited a minute after it was written.
        "g-ask" => message["editedAt"] = json!(stamp(created + 60_000)),
        // Sam's own: the provider takes edits for a day.
        _ if said.author == SAM => {
            message["permissions"] = json!({ "editUntil": stamp(created + DAY * 60_000) });
        }
        _ => {}
    }
    SocialMessage {
        account: SAM.into(),
        place: general_id(),
        id: said.id.into(),
        author: said.author.into(),
        kind: "message".into(),
        created,
        seq: 0,
        parent: said.parent.map(str::to_owned),
        deleted: false,
        mentions_me: said.mentions_me,
        unread: false,
        message,
        reactions: reactions(said.id),
    }
}

fn reactions(id: &str) -> Vec<ReactionSum> {
    let sum = |key: &str, count, mine| ReactionSum {
        key: key.into(),
        count,
        mine,
    };
    match id {
        "g-rack" => vec![sum("🔥", 6, true), sum("😍", 2, false)],
        "g-latency" => vec![sum("👀", 3, false)],
        "g-bench" => vec![sum("🎉", 2, false)],
        _ => Vec::new(),
    }
}

fn stamp(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| t.to_string())
        .unwrap_or_default()
}
