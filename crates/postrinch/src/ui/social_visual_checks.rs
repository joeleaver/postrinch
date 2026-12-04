//! What a person sees of an element, as rinch's headless harness can tell
//! it: where it is laid out and how big, whether its style hides it, and
//! whether its text is drawn with ink in the faces it is shaped in. The
//! harness paints its frames but keeps no pixels, so these are the checks
//! of what is drawn (rinch#3200 asks for the frame itself).

use rinch::prelude::*;
// `TestApp::bounds` answers in rinch-core's `ElementBounds`, which `rinch::testing`
// does not name; `rinch::embed` re-exports it (rinch#3200).
use rinch::embed::ElementBounds;
use rinch::testing::TestApp;

use super::social_visual_window::{HEIGHT, WIDTH};

/// The least opacity, all ancestors' multiplied, at which a part still
/// shows: the window dims parts to 0.4 at the least on purpose.
const MIN_OPACITY: f32 = 0.1;

/// `selector`'s one element, which must be there.
pub fn one(app: &TestApp, selector: &str) -> NodeHandle {
    app.query(selector)
        .unwrap_or_else(|| panic!("{selector} is not in the window"))
}

/// That `node` is seen: laid out with a size, inside the window, in a style
/// that shows it, and every ancestor's style shows it too.
pub fn seen(app: &TestApp, node: &NodeHandle, what: &str) -> ElementBounds {
    let b = app.bounds(node);
    assert!(
        b.width >= 1.0 && b.height >= 1.0,
        "{what} has no size: {b:?}"
    );
    assert!(
        b.x >= 0.0
            && b.y >= 0.0
            && b.x + b.width <= WIDTH as f32 + 0.5
            && b.y + b.height <= HEIGHT as f32 + 0.5,
        "{what} is not inside the window: {b:?}"
    );
    // Opacity multiplies down the tree: what is left of it is what shows.
    let mut opacity = 1.0f32;
    let mut at = Some(node.clone());
    while let Some(n) = at {
        let style = |name| app.computed_style(&n, name).unwrap_or_default();
        assert_ne!(style("display"), "None", "{what} is not displayed");
        assert_eq!(style("visibility"), "Visible", "{what} is hidden");
        opacity *= style("opacity").parse::<f32>().unwrap_or(1.0);
        at = n.parent_node();
    }
    assert!(
        opacity >= MIN_OPACITY,
        "{what} is all but transparent: opacity {opacity}"
    );
    b
}

/// [`seen`], of `selector`'s one element.
pub fn seen_at(app: &TestApp, selector: &str) -> ElementBounds {
    seen(app, &one(app, selector), selector)
}

/// That `node` is [`seen`] and shows `text` (a field, as its value), drawn:
/// in a colour that is neither transparent nor the colour behind it, at a
/// size, its box tall enough for a line of it, and every character but
/// spaces and marks of direction with ink in the face it is shaped in.
pub fn reads(app: &TestApp, node: &NodeHandle, text: &str) -> ElementBounds {
    let b = seen(app, node, text);
    let shown = app.value(node).unwrap_or_else(|| app.text(node));
    assert!(shown.contains(text), "{shown:?} does not show {text:?}");
    let color = app.computed_style(node, "color").unwrap_or_default();
    assert!(
        !transparent(&color),
        "{text:?} is drawn in a transparent colour: {color}"
    );
    match background(app, node) {
        Behind::Color(behind) => assert_ne!(
            color.get(..7),
            behind.get(..7),
            "{text:?} is drawn in the colour behind it"
        ),
        // A gradient or picture has no one colour to compare with.
        Behind::Painted => {}
        Behind::Nothing => panic!("{text:?} has no background under it to be read against"),
    }
    let size: f32 = app
        .computed_style(node, "font_size")
        .and_then(|s| s.parse().ok())
        .unwrap_or_default();
    assert!(size >= 9.0, "{text:?} is drawn too small to read: {size}px");
    assert!(
        b.height >= size * 0.9,
        "{text:?} is cut off: a {}px box for {size}px text",
        b.height
    );
    let family = node
        .computed_font_family()
        .unwrap_or_else(|| crate::fonts::FONT_FAMILY.into());
    let blank: Vec<&str> = rinch::font::inkless_chars(text, &family)
        .into_iter()
        .map(|r| &text[r])
        .filter(|c| !c.chars().all(unseen))
        .collect();
    assert!(blank.is_empty(), "{blank:?} of {text:?} draw no ink");
    b
}

/// Whether a computed colour (`#rrggbb`, or `#rrggbbaa` with its alpha)
/// draws nothing.
fn transparent(color: &str) -> bool {
    !color.starts_with('#') || (color.len() == 9 && color.ends_with("00"))
}

/// What a node is drawn on.
#[derive(Debug, PartialEq)]
enum Behind {
    /// One colour, `#rrggbb` (or `#rrggbbaa`).
    Color(String),
    /// A gradient or picture.
    Painted,
    /// No background on it or any ancestor.
    Nothing,
}

/// What `node` is drawn on: the nearest background of it or an ancestor
/// that draws something. rinch's computed `background` reads as
/// `{"Color":"#rrggbb"}`, `"None"` or a gradient; under it lies
/// `background_underlay`, a colour or `null`.
fn background(app: &TestApp, node: &NodeHandle) -> Behind {
    let mut at = Some(node.clone());
    while let Some(n) = at {
        let fill = app.computed_style(&n, "background").unwrap_or_default();
        match fill_color(&fill) {
            Some(color) if !transparent(&color) => return Behind::Color(color),
            Some(_) => {}
            None if fill != "None" && !fill.is_empty() => return Behind::Painted,
            None => {}
        }
        let under = app
            .computed_style(&n, "background_underlay")
            .unwrap_or_default();
        if !transparent(&under) {
            return Behind::Color(under);
        }
        at = n.parent_node();
    }
    Behind::Nothing
}

/// The colour of a computed `background` that is one colour.
fn fill_color(fill: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(fill).ok()?;
    Some(value.get("Color")?.as_str()?.to_owned())
}

/// Whether `c` is meant to draw nothing: a space, or a mark that sets the
/// direction of what is around it (the window isolates the names providers
/// give, `name_for_window`).
fn unseen(c: char) -> bool {
    c.is_whitespace()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// [`reads`], of the first element `selector` finds that shows `text`.
pub fn reads_at(app: &TestApp, selector: &str, text: &str) -> ElementBounds {
    let node = app
        .query_all(selector)
        .into_iter()
        .find(|n| app.value(n).unwrap_or_else(|| app.text(n)).contains(text))
        .unwrap_or_else(|| panic!("no {selector} shows {text:?}"));
    reads(app, &node, text)
}

/// [`seen`], and inside `outer`.
pub fn within_seen(app: &TestApp, node: &NodeHandle, outer: ElementBounds) -> ElementBounds {
    let b = seen(app, node, "an element");
    within(b, outer, "an element");
    b
}

/// That `inner` lies inside `outer`.
pub fn within(inner: ElementBounds, outer: ElementBounds, what: &str) {
    let slack = 0.5;
    assert!(
        inner.x >= outer.x - slack
            && inner.y >= outer.y - slack
            && inner.x + inner.width <= outer.x + outer.width + slack
            && inner.y + inner.height <= outer.y + outer.height + slack,
        "{what}: {inner:?} is not inside {outer:?}"
    );
}

/// That no two of `boxes` overlap.
pub fn apart(boxes: &[ElementBounds], what: &str) {
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            // Shared edges are not an overlap; half a pixel more is.
            let across = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
            let down = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
            assert!(
                across <= 0.5 || down <= 0.5,
                "{what} overlap: {a:?} and {b:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window of one `div` styled `outer`, holding a `span` styled
    /// `inner` that says "Hello".
    fn window(outer: &'static str, inner: &'static str) -> TestApp {
        TestApp::builder(move |__scope| {
            rsx! { div { style: outer, span { class: "t", style: inner, "Hello" } } }
        })
        .size(WIDTH, HEIGHT)
        .mount()
    }

    #[test]
    #[should_panic(expected = "is drawn in the colour behind it")]
    fn text_in_its_background_colour_is_not_read() {
        let app = window(
            "background: #123456; padding: 10px;",
            "color: #123456; font-size: 14px;",
        );
        reads_at(&app, ".t", "Hello");
    }

    #[test]
    #[should_panic(expected = "is drawn in the colour behind it")]
    fn a_background_further_up_counts_too() {
        let app = window(
            "background: #123456; padding: 10px;",
            "color: #123456; font-size: 14px; background: transparent;",
        );
        reads_at(&app, ".t", "Hello");
    }

    #[test]
    fn the_background_is_found() {
        let app = window("background: #123456;", "color: #fedcba;");
        assert_eq!(
            background(&app, &one(&app, ".t")),
            Behind::Color("#123456".into())
        );
    }

    #[test]
    #[should_panic(expected = "is all but transparent")]
    fn a_part_its_parents_fade_out_is_not_seen() {
        let app = window("opacity: 0.2;", "opacity: 0.2;");
        seen_at(&app, ".t");
    }
}
