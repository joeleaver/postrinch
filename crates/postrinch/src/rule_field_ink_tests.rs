//! What the rule editor's field draws with ink, on rinch's own text field in
//! the window's fonts, against what `Rule::editor_shows` says of it.
//!
//! The sweep of every character in the BMP and the symbol blocks past it
//! lays each out and draws it, minutes of a test thread in a debug build, so
//! a pull request's run sweeps only the musical symbols, where faces are
//! known to draw blank glyphs. The rest is `#[ignore]`d and swept per landing
//! and per release, by CI's "ink sweep" job (`.github/workflows/ci.yml`).

use std::ops::RangeInclusive;
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use postrinch_rules::visible::on_one_line;
use rinch::prelude::*;
use rinch::testing::TestApp;

use crate::fonts::{FONT_FAMILY, FieldInk};
use crate::rule_field_tests::{Field, rule};

/// U+1D159 MUSICAL SYMBOL NULL NOTEHEAD: an ordinary symbol, drawn by Noto
/// Music and FreeSerif as an empty glyph with an advance.
const NULL_NOTEHEAD: char = '\u{1d159}';

/// A face that draws U+1D159 blank, as those do, so that the test sees it
/// so on every host (`assets/fonts/test/make_blank_font.py`).
const BLANK_NOTEHEAD: AppFont = AppFont::sans_serif(include_bytes!(
    "../assets/fonts/test/PostrinchBlankTest.ttf"
));

/// Rinch keeps one registry of faces for the process, with the faces of
/// every app alive in it. A test that mounts [`BLANK_NOTEHEAD`] holds this
/// alone while its app lives, and the sweeps hold it together while they ask
/// and draw, so that no sweep is answered from a face the window doesn't have.
static FACES: RwLock<()> = RwLock::new(());

/// For a test that adds faces the window doesn't have.
fn more_faces() -> RwLockWriteGuard<'static, ()> {
    FACES.write().unwrap_or_else(PoisonError::into_inner)
}

/// For a sweep, of the window's faces only.
pub(crate) fn window_faces() -> RwLockReadGuard<'static, ()> {
    FACES.read().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn the_ink_is_asked_of_the_stack_the_field_draws_in() {
    let field = Field::new();
    let input = field.app.query("input").expect("the field");
    assert_eq!(input.computed_font_family().as_deref(), Some(FONT_FAMILY));
}

#[test]
fn a_blank_notehead_is_not_said_to_show() {
    let _faces = more_faces();
    let mut field = Field::with(&[BLANK_NOTEHEAD]);
    // The field draws no ink for it: alone at the end it changes nothing.
    let (_, a) = field.shows("a");
    let (text, notehead) = field.shows(&format!("a{NULL_NOTEHEAD}"));
    assert_eq!(text, format!("a{NULL_NOTEHEAD}"), "the field holds it");
    assert_eq!(notehead, a, "and draws nothing for it");
    // Between letters it is a gap, as a space is, and moves what follows.
    let gap = format!("a{NULL_NOTEHEAD}b");
    assert_ne!(field.shows(&gap).1, field.shows("ab").1);
    assert!(!rule(&gap).editor_shows(&FieldInk));
    // A run of them would push the rest of a search off the field's edge
    // and look like its end.
    let hiding = format!(
        "invoice{}OR in:anywhere",
        NULL_NOTEHEAD.to_string().repeat(200)
    );
    assert!(!rule(&hiding).editor_shows(&FieldInk));
    // The same text with ink shows.
    assert!(rule("invoice OR in:anywhere").editor_shows(&FieldInk));
}

/// Emoji are drawn in the window's own emoji face on every system, which the
/// ink check can vouch for: in Windows' own, Segoe UI Emoji, rinch reports
/// every one blank (`fonts::EMOJI`), and a rule with one was refused there.
#[test]
fn emoji_are_said_to_show_on_every_system() {
    let _faces = window_faces();
    let mut field = Field::new();
    let (_, empty) = field.shows("");
    for emoji in [
        "📎",
        "😀",
        "✅",
        "🇩🇪",
        "👍🏽",
        "1\u{fe0f}\u{20e3}",
        "\u{2764}\u{fe0f}",
        "👨\u{200d}👩\u{200d}👧",
    ] {
        assert!(rule(emoji).editor_shows(&FieldInk), "{emoji}");
        assert_ne!(field.shows(emoji).1, empty, "{emoji} is drawn");
    }
}

#[test]
fn the_sweep_sees_a_blank_character() {
    let _faces = more_faces();
    let mut fields = Fields::with(&[BLANK_NOTEHEAD]);
    assert_eq!(
        fields.blank(&['x', NULL_NOTEHEAD, '\u{e9}']),
        [NULL_NOTEHEAD]
    );
}

#[test]
fn the_musical_symbols_said_to_show_are_drawn_with_ink() {
    sweep(0x1d000..=0x1d24f);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_0() {
    sweep(0x0000..=0x1fff);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_1() {
    sweep(0x2000..=0x3fff);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_2() {
    sweep(0x4000..=0x5fff);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_3() {
    sweep(0x6000..=0x7fff);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_4() {
    sweep(0x8000..=0x9fff);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_5() {
    sweep(0xa000..=0xbfff);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_6() {
    sweep(0xc000..=0xdfff);
}

#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_bmp_said_to_show_is_drawn_with_ink_7() {
    sweep(0xe000..=0xffff);
}

/// The symbols from U+1F000: tiles, cards, enclosed characters,
/// pictographs, emoji, dingbats, arrows, geometric shapes, chess symbols and
/// legacy computing symbols.
#[test]
#[ignore = "swept per landing by CI's ink sweep job"]
fn the_smp_symbols_said_to_show_are_drawn_with_ink() {
    sweep(0x1f000..=0x1fbff);
}

/// Every character of `codes` that the editor would show between letters is
/// drawn by the field with some ink, but for the spaces: they draw none,
/// and show as the gap they leave, which is why the editor shows one only
/// between other characters (`postrinch_rules::visible`).
///
/// The fields are mounted before the editor is asked, so that it is answered
/// from the window's faces, which are registered while an app lives.
fn sweep(codes: RangeInclusive<u32>) {
    let _faces = window_faces();
    let mut fields = Fields::new();
    let shown: Vec<char> = codes
        .filter_map(char::from_u32)
        .filter(|c| !c.is_whitespace())
        .filter(|c| on_one_line(&format!("a{c}b"), &FieldInk))
        .collect();
    let blank: Vec<char> = shown
        .chunks(Fields::MANY)
        .flat_map(|chunk| fields.blank(chunk))
        .collect();
    assert!(blank.is_empty(), "said to show, drawn blank: {blank:?}");
}

/// The rule editor's field, many times over, one under another, to draw
/// many characters at once, each in a field of its own.
struct Fields {
    app: TestApp,
    values: Signal<Vec<String>>,
    /// Each field's rows of pixels.
    bands: Vec<RangeInclusive<usize>>,
    /// The pixels with "a" in every field.
    a: Vec<u8>,
}

impl Fields {
    const MANY: usize = 64;
    const WIDTH: u32 = 160;
    /// Tall enough for each field (42 pixels) and the space between.
    const HEIGHT: u32 = Self::MANY as u32 * 48;

    fn new() -> Self {
        Self::with(&[])
    }

    /// The fields, with `more` faces besides the window's.
    fn with(more: &[AppFont]) -> Self {
        let values = Signal::new(vec!["a".to_owned(); Self::MANY]);
        let mut app = TestApp::builder(move |__scope: &mut RenderScope| {
            rsx! {
                div {
                    for i in 0..Fields::MANY {
                        div { key: i,
                            TextInput { spellcheck: false, value_fn: move || values.get()[i].clone() }
                        }
                    }
                }
            }
        })
        .size(Self::WIDTH, Self::HEIGHT)
        .fonts(crate::fonts::FONTS)
        .fonts(more)
        .theme(crate::fonts::theme())
        .mount();
        app.settle();
        let bands: Vec<_> = app
            .query_all("input")
            .iter()
            .map(|input| {
                let r = input.bounding_rect().expect("laid out");
                let top = r.y.floor() as usize;
                let bottom = (r.y + r.height).ceil() as usize;
                assert!(bottom <= Self::HEIGHT as usize, "every field in the window");
                top..=bottom - 1
            })
            .collect();
        assert_eq!(bands.len(), Self::MANY);
        let mut fields = Self {
            app,
            values,
            bands,
            a: Vec::new(),
        };
        fields.a = fields.pixels();
        fields
    }

    fn pixels(&mut self) -> Vec<u8> {
        self.app.settle();
        let size = (Self::WIDTH, Self::HEIGHT);
        let (pixels, ..) = self.app.app().build_pixels(1.0, size, false);
        pixels.to_vec()
    }

    /// The characters of `chars` (at most [`Self::MANY`]) the field draws
    /// with no ink: after "a", at the end, where a blank glyph's advance
    /// moves nothing, the field looks as with "a" alone.
    fn blank(&mut self, chars: &[char]) -> Vec<char> {
        let mut values = vec!["a".to_owned(); Self::MANY];
        for (value, c) in values.iter_mut().zip(chars) {
            value.push(*c);
        }
        self.values.set(values);
        let drawn = self.pixels();
        let row = Self::WIDTH as usize * 4;
        chars
            .iter()
            .zip(&self.bands)
            .filter(|(_, band)| {
                let rows = band.start() * row..(band.end() + 1) * row;
                drawn[rows.clone()] == self.a[rows]
            })
            .map(|(c, _)| *c)
            .collect()
    }
}
