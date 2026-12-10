//! A long wrapped message never shows a horizontal scrollbar under its last
//! line (Joe, 2026-12-07): its text fits the box it wraps in, at any width,
//! in a channel and in your own bubble in a private conversation.
//!
//! rinch's `HtmlView` (`overflow-x: auto`) used to lay a wrapped line out up
//! to 0.9px wider than its whole-pixel box, so the body scrolled by a pixel
//! and drew a bar at about one width in ten (rinch#3202).

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::{ContentKind, PlaceKind, SocialPlace};

use crate::social_stream_shown::Shown;
use crate::social_test_world::{ADA, GENERAL};
use crate::ui::social_test_window::{Window, at, stream};

const BOB: &str = "bob@far.example";

/// A paragraph long enough to wrap several times at every width swept.
const LONG: &str = "<p>I got to the shard on the wall shared with the starting area, \
through the right hand side of the pipe maze. And I got the shard on the left side of \
the pipe maze by doing the ring puzzle thing. I got to the shard on the outer edge of \
the level via the first part of the impossible pipe-jumping puzzle, and I switched the \
little pipe network switches such that the green pipes up to the surface came on.</p>";

#[test]
fn a_wrapped_message_in_a_channel_never_scrolls_sideways() {
    let mut w = Window::open(vec![]);
    w.show(vec![long(0, BOB), long(1, ADA)]);
    sweep(&mut w, "channel");
}

#[test]
fn your_own_bubble_in_a_conversation_never_scrolls_sideways() {
    let mut w = Window::open(vec![]);
    let mut loaded = stream(w.state, vec![long(0, BOB), long(1, ADA)]);
    loaded.places = vec![private(GENERAL)];
    w.load(loaded);
    assert_eq!(
        w.app.query_all(".smsg.own").len(),
        1,
        "Ada's message is drawn as her own bubble"
    );
    sweep(&mut w, "conversation");
}

/// Every width from 300 to 900px: no message body is wider inside than out.
fn sweep(w: &mut Window, kind: &str) {
    let mut over = Vec::new();
    for width in 300..=900 {
        w.app.resize(width, 400);
        w.app.settle();
        let bodies = w.app.query_all(".smsg .rinch-html-view");
        assert_eq!(bodies.len(), 2, "both messages are drawn at {width}px");
        for body in bodies {
            let (scroll, client) = (body.scroll_width(), body.client_width());
            if scroll > client {
                over.push(format!("{width}px: {scroll} > {client}"));
            }
        }
    }
    assert!(
        over.is_empty(),
        "a {kind} message scrolls sideways at {} widths: {over:?}",
        over.len()
    );
}

/// Message `n` by `author`, its text `LONG`.
fn long(n: i64, author: &str) -> Shown {
    let mut shown = at(n, author);
    shown.html = LONG.into();
    shown
}

/// `id` as Ada's private conversation with Bob, where her messages are
/// bubbles.
fn private(id: &str) -> SocialPlaceInfo {
    SocialPlaceInfo {
        place: SocialPlace {
            account: ADA.into(),
            id: id.into(),
            kind: PlaceKind::Conversation,
            group: None,
            followed: true,
            last_activity: None,
            object: serde_json::json!({}),
            cursors: Default::default(),
            read_marker: None,
            notices: None,
            muted: false,
        },
        name: "Bob".into(),
        group_name: None,
        unread: 0,
        mentions: 0,
        may_post: vec![ContentKind::Chat],
        may_reply: Vec::new(),
        may_reply_to: None,
        may_react: true,
        may_moderate: false,
        call_powers: postrinch_commands::CallPowers::default(),
        group_owner: None,
        pending: None,
    }
}
