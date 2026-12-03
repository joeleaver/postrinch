//! Names from a social provider, made safe to show.
//!
//! A person's display name, a group's or channel's name, a handle or a role
//! comes from a provider, and so from whoever set it. OFSCP (§5.1.1) asks a
//! client to show a control character in a name as nothing or as a
//! replacement character, and to isolate a name when displaying it, so that a
//! right-to-left name or an embedded override (U+202E and the like) can't
//! reorder the text around it. Every name from a provider is shown through
//! one of the two functions here:
//!
//! - [`name_for_window`] for text the window lays out. Control characters
//!   become U+FFFD, and the name is wrapped in FIRST STRONG ISOLATE … POP
//!   DIRECTIONAL ISOLATE, with the isolates inside it balanced so that
//!   nothing in the name can end that isolation early or carry it past the
//!   name. Bidi controls inside it then act only within the name.
//! - [`plain_name`] for what the agent tools return, and for a name copied
//!   into the person's own data (a group's name offered as a new view's
//!   name). Control characters become U+FFFD and every bidi control is
//!   removed: an agent reads the name as data and has no use for them, and
//!   invisible characters would only make the name differ from the same name
//!   typed back. What the person keeps should not carry a stranger's
//!   overrides either.
//!
//! Either one takes the raw name as the provider gave it. Shorten a name, if
//! it must be shortened, before passing it here, never after: cutting a
//! window name could drop its closing isolate.

/// U+FFFD, shown in place of a control character.
const REPLACEMENT: char = char::REPLACEMENT_CHARACTER;

/// FIRST STRONG ISOLATE: starts an isolate whose direction is that of its
/// first strong character, so a Hebrew name reads right to left and a Latin
/// one left to right, whichever text it sits in.
const FSI: char = '\u{2068}';
/// POP DIRECTIONAL ISOLATE: ends the innermost open isolate.
const PDI: char = '\u{2069}';
/// LEFT-TO-RIGHT ISOLATE and RIGHT-TO-LEFT ISOLATE, the other two isolate
/// initiators.
const LRI: char = '\u{2066}';
const RLI: char = '\u{2067}';

/// The name as the window should show it: control characters replaced, and
/// the whole name isolated for bidirectional text. An empty name stays empty,
/// so a caller's "no name, show the handle" check still works.
pub fn name_for_window(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let mut shown = String::with_capacity(raw.len() + 8);
    shown.push(FSI);
    // Isolates the name itself opened and has not closed yet.
    let mut open = 0usize;
    for c in raw.chars() {
        match c {
            LRI | RLI | FSI => {
                open += 1;
                shown.push(c);
            }
            // A PDI with no isolate of the name's own to close would close
            // the FSI above, letting the rest of the name act on the text
            // after it. Drop it.
            PDI if open == 0 => {}
            PDI => {
                open -= 1;
                shown.push(c);
            }
            c if breaks_isolation(c) => shown.push(REPLACEMENT),
            c => shown.push(c),
        }
    }
    // An isolate the name leaves open would swallow the closing PDI below
    // and carry on into the text after the name. Close each one.
    shown.extend(std::iter::repeat_n(PDI, open));
    shown.push(PDI);
    shown
}

/// The name as an agent tool returns it, or as it is copied into the
/// person's own data: control characters replaced and bidi controls removed.
pub fn plain_name(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !is_bidi_control(c))
        .map(|c| if breaks_isolation(c) { REPLACEMENT } else { c })
        .collect()
}

/// Whether `c` is shown as U+FFFD: a control character (C0, DEL, C1), or a
/// LINE or PARAGRAPH SEPARATOR, which ends the paragraph and so any isolate
/// with it. The other paragraph separators of Unicode's bidi algorithm
/// (LF, CR, U+001C–U+001E, NEL) are control characters already.
fn breaks_isolation(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// The explicit bidirectional formatting characters and the implicit marks:
/// LRE, RLE, PDF, LRO, RLO, LRI, RLI, FSI, PDI, LRM, RLM and ALM.
fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
    )
}

#[cfg(test)]
#[path = "safe_name_tests.rs"]
mod tests;
