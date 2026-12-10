//! The composer at a stream's foot as a draft grows, over the demo store: a
//! paragraph that wraps grows the text box line by line, up to its ten lines,
//! and past them the box scrolls in itself while the marks, the line on the
//! keys and Send stay in sight (social_visual_checks.rs says what "seen" is
//! checked as).

use rinch::testing::TestApp;

use super::social_visual_checks::*;
use super::social_visual_window::{HEIGHT, WIDTH, Window};

/// A sentence of a draft, long enough that a few of them wrap a line.
const SENTENCE: &str = "I got to the shard on the wall shared with the starting area, through the right hand side of the pipe maze. ";

/// The lines the text box grows to (`max_rows` in social_composer.rs).
const MOST_LINES: f64 = 10.0;

/// How far past `MOST_LINES` the box may show. rinch writes `max_rows` as a
/// `max-height` with its own default padding and border in it, not the
/// composer's (rinch#3264): 2 × `--rinch-spacing-sm` + 2px where the composer
/// has 8px, about one more line. Once that is fixed this is under one line:
/// the box shows its ten and no part of an eleventh.
const OVERSHOOT: f64 = 1.25;

/// One line of the text box: its 14px font at "line-height: 1.2"
/// (social_composer.rs).
const LINE: f64 = 14.0 * 1.2;

/// A draft written as one paragraph, with no newline in it, wraps onto more
/// lines and the box grows with each, showing every line; the composer stays
/// whole in the window. Past its ten lines the box stops growing and scrolls
/// in itself.
#[test]
fn a_wrapped_draft_grows_the_box_then_scrolls_in_it() {
    let mut w = Window::demo();
    w.open("Rust Audio", ".sstream-scroll .smsg");
    let app = &mut w.app;
    app.focus(".scomp textarea");
    let one_line = seen_at(app, ".scomp textarea").height;
    let mut heights = vec![one_line];
    // Until the paragraph is well past the box's ten lines.
    while lines_written(app) < MOST_LINES + 4.0 {
        // Each sentence is most of a line, so fourteen lines take well under
        // forty; more means the typing stopped reaching the box.
        assert!(
            heights.len() <= 40,
            "the draft stopped growing: {heights:?}"
        );
        app.type_text(SENTENCE);
        app.settle();
        let field = one(app, ".scomp textarea");
        let height = app.bounds(&field).height;
        let last = *heights.last().unwrap();
        assert!(height >= last - 0.5, "the box never shrinks as text comes");
        heights.push(height);
        if lines_written(app) <= MOST_LINES {
            assert!(
                field.scroll_height() <= field.client_height() + 1.0,
                "every line shows: {} of {} tall",
                field.client_height(),
                field.scroll_height()
            );
        }
        composer_whole(app);
    }
    let grew = heights.windows(2).filter(|h| h[1] > h[0] + 0.5).count();
    assert!(grew >= 3, "the box grew line by line, {grew} times");
    let shown = lines_shown(app);
    assert!(
        (MOST_LINES..MOST_LINES + OVERSHOOT).contains(&shown),
        "it shows ten lines, not {shown:.1}"
    );
    // Three more sentences past the cap: the box holds its height.
    let tall = *heights.last().unwrap();
    for _ in 0..3 {
        app.type_text(SENTENCE);
        app.settle();
        let height = seen_at(app, ".scomp textarea").height;
        assert!(
            (height - tall).abs() < 0.5,
            "it stops growing: {tall} then {height}"
        );
        composer_whole(app);
    }
    let field = one(app, ".scomp textarea");
    assert!(
        field.scroll_height() > field.client_height() + LINE,
        "past them it scrolls in itself"
    );
}

/// How many lines the draft takes, laid out in the text box.
fn lines_written(app: &TestApp) -> f64 {
    let field = one(app, ".scomp textarea");
    (field.scroll_height() - padding(app)) / LINE
}

/// How many lines the text box shows.
fn lines_shown(app: &TestApp) -> f64 {
    let field = one(app, ".scomp textarea");
    (field.client_height() - padding(app)) / LINE
}

/// The text box's padding, over and under its lines
/// (`padding: 2px 0 6px` in social_composer.rs).
fn padding(app: &TestApp) -> f64 {
    let field = one(app, ".scomp textarea");
    let side = |name| {
        let style = app.computed_style(&field, name).unwrap_or_default();
        let px: String = style
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        px.parse::<f64>()
            .unwrap_or_else(|_| panic!("{name}: {style}"))
    };
    side("padding-top") + side("padding-bottom")
}

/// The composer's parts are all in sight: the text box, ＋ and the marks, the
/// line on what the keys do and Send, apart, inside the composer, and the
/// composer inside the window.
fn composer_whole(app: &TestApp) {
    let composer = seen_at(app, ".scomp");
    within(
        composer,
        rinch::embed::ElementBounds {
            x: 0.0,
            y: 0.0,
            width: WIDTH as f32,
            height: HEIGHT as f32,
        },
        "the composer",
    );
    let field = seen_at(app, ".scomp textarea");
    let marks = seen_at(app, ".scomp-marks");
    let keys = reads_at(app, ".scomp-foot span", "Enter sends");
    let send = reads_at(app, ".scomp-send", "Send");
    for (b, what) in [
        (field, "the text box"),
        (marks, "the marks"),
        (keys, "the keys"),
        (send, "Send"),
    ] {
        within(b, composer, what);
    }
    apart(&[field, marks, keys], "the box, its marks and the foot");
    assert!(
        marks.y >= field.y + field.height - 0.5,
        "the marks under the box"
    );
    assert!(
        keys.y >= marks.y + marks.height - 0.5,
        "the foot under the marks"
    );
}
