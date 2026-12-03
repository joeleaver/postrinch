//! Whether a field of one line shows every character of a value, so that
//! what the person reads there is all that is saved.
//!
//! The field drops line breaks, and shows other characters as nothing or as
//! a plain space. It is narrow, too: a value longer than it runs off its
//! edge, which shows there is more, unless what runs off is after a stretch
//! of spaces, which looks like the value's end. So a value shows when it has
//! no character the field hides, and no space at either end or beside
//! another.
//!
//! Some characters that show nothing alone change how their neighbors are
//! drawn, and so do show: a variation selector making an emoji of the symbol
//! before it, a zero width joiner joining emoji, and a zero width joiner or
//! non-joiner beside a virama or keeping two Arabic-script letters apart.
//! Anywhere else they hide.
//!
//! Unicode alone can't say what a font draws: U+1D159 MUSICAL SYMBOL NULL
//! NOTEHEAD is an ordinary symbol, yet some faces draw it as an empty glyph
//! with an advance, a gap like a space's. So the fonts the field draws with
//! are asked too ([`Ink`]): a character they draw with no ink hides, wherever
//! it stands, but for the spaces and the joiners and selectors above, which
//! draw nothing by nature and are judged by where they stand. Each blank
//! character hides, so a run of them, which would look like a run of spaces,
//! never shows.

use std::ops::Range;

use unicode_joining_type::{JoiningType, get_joining_type};
use unicode_normalization::char::canonical_combining_class;
use unicode_properties::emoji::{UnicodeEmoji, is_regional_indicator};
use unicode_properties::{GeneralCategory as Kind, UnicodeGeneralCategory};

const TEXT_STYLE: char = '\u{fe0e}';
const EMOJI_STYLE: char = '\u{fe0f}';
const NON_JOINER: char = '\u{200c}';
const JOINER: char = '\u{200d}';
const KEYCAP: char = '\u{20e3}';

/// Which characters of a text the field's fonts draw with no ink.
///
/// The app answers with the faces its fields draw in; a test can answer
/// with a fixed list. An answer that reports too much only refuses more.
pub trait Ink: Send + Sync {
    /// The byte ranges in `text` of the characters drawn with no ink, one
    /// per character, each starting where its character starts: a range
    /// over several characters counts only the first. Spaces and joiners
    /// may be among them.
    fn inkless(&self, text: &str) -> Vec<Range<usize>>;
}

/// Whether a field of one line shows all of `value`, as the module says,
/// with `ink` telling which characters its fonts draw blank.
pub fn on_one_line(value: &str, ink: &dyn Ink) -> bool {
    let chars: Vec<char> = value.chars().collect();
    if !(0..chars.len()).all(|i| shows(&chars, i)) {
        return false;
    }
    let blank = ink.inkless(value);
    value
        .char_indices()
        .all(|(at, c)| drawn_by_nature_blank(c) || !blank.iter().any(|r| r.contains(&at)))
}

/// The characters that draw no ink of their own and show by where they
/// stand: spaces, and the selectors and joiners [`shows`] judges.
fn drawn_by_nature_blank(c: char) -> bool {
    is_space(c) || matches!(c, TEXT_STYLE | EMOJI_STYLE | JOINER | NON_JOINER)
}

/// Whether the character at `i` shows where it stands.
fn shows(chars: &[char], i: usize) -> bool {
    let before = i.checked_sub(1).map(|b| chars[b]);
    let after = chars.get(i + 1).copied();
    match chars[i] {
        c if is_space(c) => [before, after]
            .iter()
            .all(|n| n.is_some_and(|n| !is_space(n))),
        TEXT_STYLE | EMOJI_STYLE => before.is_some_and(|b| {
            pictograph(b) || (matches!(b, '0'..='9' | '#' | '*') && after == Some(KEYCAP))
        }),
        JOINER => joins_emoji(chars, i) || by_virama(true, before, after),
        NON_JOINER => by_virama(false, before, after) || parts_letters(chars, i),
        c => !hidden(c),
    }
}

/// A space, of any width.
fn is_space(c: char) -> bool {
    c.general_category() == Kind::SpaceSeparator
}

/// A character drawn as an emoji, or as a symbol that may be one, which a
/// variation selector or joiner may follow. Not the digits and signs that
/// are emoji only on a keycap, the regional indicators that make flags in
/// pairs, or the skin tones that follow an emoji.
fn pictograph(c: char) -> bool {
    c.is_emoji_char()
        && !c.is_ascii()
        && !is_regional_indicator(c)
        && !('\u{1f3fb}'..='\u{1f3ff}').contains(&c)
}

/// Whether the joiner at `i` joins two emoji, as in 👨‍👩‍👧 or 🏳️‍🌈: an
/// emoji before it, perhaps with its style and skin tone, and one after.
fn joins_emoji(chars: &[char], i: usize) -> bool {
    let mut before = chars[..i]
        .iter()
        .rev()
        .skip_while(|c| **c == EMOJI_STYLE || ('\u{1f3fb}'..='\u{1f3ff}').contains(*c));
    before.next().is_some_and(|c| pictograph(*c))
        && chars.get(i + 1).is_some_and(|c| pictograph(*c))
}

/// Whether a joiner or non-joiner beside a virama chooses how the
/// consonants around it are drawn, as in क्‌ष or ന്‍: after the virama and
/// before a letter, or for a joiner, at a word's end too (ന്‍), or between a
/// letter and the virama (र‍्).
fn by_virama(joiner: bool, before: Option<char>, after: Option<char>) -> bool {
    let virama = |c: char| canonical_combining_class(c) == 9;
    let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
    (before.is_some_and(virama) && (letter(after) || joiner && after.is_none_or(is_space)))
        || (joiner && after.is_some_and(virama) && letter(before))
}

/// Whether the non-joiner at `i` keeps apart two letters that would
/// otherwise join, as in Persian می‌خواهم. Marks between are passed over.
fn parts_letters(chars: &[char], i: usize) -> bool {
    let joining = |c: &&char| get_joining_type(**c) != JoiningType::Transparent;
    let before = chars[..i].iter().rev().find(joining);
    let after = chars[i + 1..].iter().find(joining);
    let joins_on = |c: &char| {
        matches!(
            get_joining_type(*c),
            JoiningType::DualJoining | JoiningType::LeftJoining
        )
    };
    let joins_back = |c: &char| {
        matches!(
            get_joining_type(*c),
            JoiningType::DualJoining | JoiningType::RightJoining
        )
    };
    before.is_some_and(joins_on) && after.is_some_and(joins_back)
}

/// Characters the field drops or shows as nothing: controls, formatting,
/// line and paragraph breaks, private and unassigned code points, and
/// [`blank`] ones.
fn hidden(c: char) -> bool {
    matches!(
        c.general_category(),
        Kind::Control
            | Kind::Format
            | Kind::LineSeparator
            | Kind::ParagraphSeparator
            | Kind::PrivateUse
            | Kind::Unassigned
    ) || blank(c)
}

/// The letters, marks and symbols Unicode gives nothing to show: the rest of
/// its Default_Ignorable_Code_Point, and the empty braille pattern.
fn blank(c: char) -> bool {
    matches!(c,
        '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{ffa0}' | '\u{e0100}'..='\u{e01ef}')
}

#[cfg(test)]
mod tests;
