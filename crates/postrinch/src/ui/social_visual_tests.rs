//! What the Social window draws, over the demo store: the modes rail, the
//! sidebar of views, All channels and its groups, a list of posts and a
//! stream of messages. Each is looked at as a person sees it: laid out at a
//! size, inside the window, not hidden, not on top of its neighbours, its
//! words drawn with ink (social_visual_checks.rs).
//! The composer, the editor and pictures are in social_visual_media_tests.rs;
//! a draft growing the composer is in social_visual_composer_tests.rs.

use super::social_visual_checks::*;
use super::social_visual_window::{HEIGHT, Window};

/// The rail at the window's left edge, the whole height: Mail, Calendar and
/// Social at its top, Settings at its foot, each its icon and its name, and
/// Social chosen, with a badge of what is unread in it.
#[test]
fn the_rail_shows_each_mode_with_socials_unread() {
    let w = Window::demo();
    let app = &w.app;
    let rail = seen_at(app, ".rail");
    assert_eq!((rail.x, rail.y), (0.0, 0.0), "at the window's top left");
    assert!(
        rail.height >= HEIGHT as f32 - 1.0,
        "the whole height: {rail:?}"
    );
    let modes = app.query_all(".rail-mode");
    let names = ["Mail", "Calendar", "Social", "Settings"];
    assert_eq!(modes.len(), names.len());
    let mut boxes = Vec::new();
    for (mode, name) in modes.iter().zip(names) {
        let b = seen(app, mode, name);
        within(b, rail, name);
        let icon = mode.query_selector("svg").expect("an icon");
        within(seen(app, &icon, name), b, "its icon");
        let label = mode.query_selector(".rail-name").expect("a name");
        let said = reads(app, &label, name);
        assert!(
            said.y > app.bounds(&icon).y,
            "{name}'s name is under its icon"
        );
        boxes.push(b);
    }
    apart(&boxes, "the modes");
    assert!(
        boxes[3].y > boxes[2].y + 2.0 * boxes[2].height,
        "Settings at the foot"
    );
    let social = one(app, ".rail-mode.on");
    assert_eq!(
        app.text(&social).trim_end_matches(char::is_numeric),
        "Social"
    );
    let badge = social.query_selector(".rail-badge").expect("a badge");
    let count = app.text(&badge);
    assert!(count.parse::<usize>().is_ok_and(|n| n > 0), "{count:?}");
    within(reads(app, &badge, &count), app.bounds(&social), "the badge");
}

/// Social's sidebar beside the rail: its head, the built-in views, Sam's
/// own, All channels and New view…, one under another, each named and the
/// unread ones counted.
#[test]
fn the_sidebar_lists_each_view_named_and_counted() {
    let w = Window::demo();
    let app = &w.app;
    let rail = app.bounds(".rail");
    let side = seen_at(app, ".social-sidebar");
    apart(&[rail, side], "the rail and the sidebar");
    assert!(side.x >= rail.x + rail.width - 0.5, "beside the rail");
    reads_at(app, ".social-side-head", "Social");
    let views = [
        "Home",
        "Mentions",
        "Messages",
        "Drafts",
        "Rust Audio",
        "Spec work",
        "Long reads",
        "Book club",
        "All channels",
    ];
    let mut rows = Vec::new();
    for name in views {
        let b = reads_at(app, ".social-sidebar .view-row .name-text", name);
        within(b, side, name);
        rows.push(b);
    }
    apart(&rows, "the views");
    for pair in rows.windows(2) {
        assert!(pair[1].y > pair[0].y, "in order, one under another");
    }
    // Home has unread posts, and says how many beside its name.
    let home = one(app, ".social-sidebar .view-row.chosen");
    assert!(app.text(&home).contains("Home"), "Home is open");
    let name = app.bounds(home.query_selector(".name-text").unwrap());
    let count = home
        .query_selector(".social-badge")
        .or_else(|| home.query_selector(".count"))
        .expect("Home's count");
    let n = app.text(&count);
    let counted = reads(app, &count, &n);
    assert!(counted.x > name.x + name.width, "the count after the name");
    reads_at(app, ".social-sidebar .social-new", "New view");
}

/// All channels lists the groups of Sam's account, each named once with
/// where Sam stands in it, apart from one another.
#[test]
fn all_channels_lists_the_accounts_groups() {
    let mut w = Window::demo();
    w.open("All channels", ".sdir-group");
    let app = &w.app;
    let list = seen_at(app, ".sdir-scroll");
    let mut groups = Vec::new();
    for name in ["Rust Audio", "Book club", "OFSCP Spec", "Synth Makers"] {
        let b = reads_at(app, ".sdir-group .sdir-name", name);
        within(b, list, name);
        groups.push(b);
    }
    apart(&groups, "the groups");
}

/// Home reads as a list: each post's row with who wrote it, when, and its
/// title or first line, under the head and the tabs, none over another.
#[test]
fn home_lists_its_posts() {
    let w = Window::demo();
    let app = &w.app;
    let head = seen_at(app, ".social-head");
    reads_at(app, ".social-name", "Home");
    let list = seen_at(app, ".slist-scroll");
    assert!(
        list.y >= head.y + head.height - 0.5,
        "the list under the head"
    );
    let mut rows = Vec::new();
    for row in app.query_all(".slist-row") {
        let b = app.bounds(&row);
        if b.y + b.height > list.y + list.height {
            break; // Past the list's foot, scrolled to.
        }
        let b = seen(app, &row, "a post's row");
        within(b, list, "a post's row");
        let time = row.query_selector(".slist-time").expect("its time");
        reads(app, &time, app.text(&time).trim());
        let text = row.query_selector(".slist-text").expect("its words");
        within(seen(app, &text, "its words"), b, "its words");
        rows.push(b);
    }
    assert!(rows.len() > 1, "several posts show");
    apart(&rows, "the posts");
    reads_at(
        app,
        ".slist-row .slist-title",
        "Building a ladder filter in Rust",
    );
}

/// A view read as a stream shows its messages one under another, the
/// newest at the foot over the composer, each with its author's face, name,
/// time and words, beside the sidebar and inside the stream.
#[test]
fn a_stream_shows_its_messages() {
    let mut w = Window::demo();
    w.open("Rust Audio", ".sstream-scroll .smsg");
    let app = &w.app;
    let side = app.bounds(".social-sidebar");
    let stream = seen_at(app, ".sstream-scroll");
    apart(&[side, stream], "the sidebar and the stream");
    let composer = seen_at(app, ".scomp");
    assert!(
        composer.y >= stream.y + stream.height - 0.5,
        "the composer below"
    );
    let mut shown = Vec::new();
    for message in app.query_all(".sstream-scroll .smsg") {
        let b = app.bounds(&message);
        if b.y < stream.y || b.y + b.height > stream.y + stream.height {
            continue; // Scrolled out of sight.
        }
        let b = seen(app, &message, "a message");
        within(b, stream, "a message");
        if let Some(body) = message.query_selector(".smsg-body") {
            within(seen(app, &body, "its words"), b, "its words");
        }
        shown.push(b);
    }
    assert!(shown.len() > 1, "several messages are in sight");
    apart(&shown, "the messages");
    // A message that starts a run says who wrote it and when, by their face.
    let starts = app
        .query_all(".sstream-scroll .smsg")
        .into_iter()
        .filter(|m| {
            let b = app.bounds(m);
            b.y >= stream.y
                && b.y + b.height <= stream.y + stream.height
                && m.query_selector(".smsg-who").is_some()
        });
    let mut said = 0;
    for message in starts {
        let who = message.query_selector(".smsg-who").unwrap();
        let name = who.query_selector(".smsg-h").expect("a name");
        let named = reads(app, &name, app.text(&name).trim());
        let time = who.query_selector(".smsg-time").expect("a time");
        let timed = reads(app, &time, app.text(&time).trim());
        apart(&[named, timed], "the name and the time");
        let face = message.query_selector(".smsg-av").expect("a face");
        let face = within_seen(app, &face, app.bounds(&message));
        assert!(
            named.x >= face.x + face.width - 0.5,
            "the name after the face"
        );
        said += 1;
    }
    assert!(said > 0, "a run starts in sight");
    let newest = app.bounds(app.query_all(".sstream-scroll .smsg").pop().unwrap());
    assert!(
        newest.y >= stream.y - 0.5 && newest.y + newest.height <= stream.y + stream.height + 0.5,
        "at its newest: the last message is in sight: {newest:?} in {stream:?}"
    );
}
