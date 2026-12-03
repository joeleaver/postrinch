//! The window's fonts: the faces Postrinch bundles, the theme's stacks, and
//! which characters they draw blank, for what agents write that the person
//! is to read in a field ([`postrinch_rules::visible`]).

use std::ops::Range;

use postrinch_rules::visible::Ink;
use rinch::prelude::*;

/// The faces Postrinch bundles.
pub const FONTS: &[AppFont] = &[
    AppFont::sans_serif(include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf")),
    AppFont::sans_serif(include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf")),
    AppFont::sans_serif(include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf")),
    AppFont::sans_serif(include_bytes!("../assets/fonts/IBMPlexSans-Italic.ttf")),
    AppFont::monospace(include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf")),
];

/// The font stack the window's text and fields draw in.
pub const FONT_FAMILY: &str = "\"IBM Plex Sans\", sans-serif";

/// The window's theme.
pub fn theme() -> ThemeProviderProps {
    ThemeProviderProps {
        primary_color: Some("blue".into()),
        default_radius: Some("md".into()),
        font_family: Some(FONT_FAMILY.into()),
        font_family_monospace: Some("'IBM Plex Mono', monospace".into()),
        ..Default::default()
    }
}

/// The window's fields' fonts, as rinch draws them: the app's own faces, the
/// system's, and the fallback a field takes for what they lack.
pub struct FieldInk;

impl Ink for FieldInk {
    fn inkless(&self, text: &str) -> Vec<Range<usize>> {
        rinch::font::inkless_chars(text, FONT_FAMILY)
    }
}
