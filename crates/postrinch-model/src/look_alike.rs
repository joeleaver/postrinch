//! Whether two names would look the same in the window.
//!
//! A person's name comes from their profile, so anyone can take another's
//! name, or one that only looks like it: the same letters from another
//! script (a Cyrillic "а" for a Latin "a"), different case, or the same
//! name with invisible characters in it. Where the window names a person
//! by name alone, it adds their address when another person it knows has a
//! name that looks alike, so the two can be told apart.
//!
//! Two names look alike when their UTS #39 confusable skeletons are equal,
//! once characters that draw nothing are taken out, letter case is set
//! aside and runs of spaces count as one.

use unicode_security::confusable_detection::skeleton;

use crate::safe_name::plain_name;

/// Whether `a` and `b` would look the same, or nearly so, as names.
pub fn names_look_alike(a: &str, b: &str) -> bool {
    seen(a) == seen(b)
}

/// What can be seen of `name`, in a form where names that look alike are
/// equal.
fn seen(name: &str) -> String {
    let visible: String = plain_name(name)
        .chars()
        .filter(|&c| !draws_nothing(c))
        .collect();
    let spaced = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    // The skeleton first, so that a capital I still meets the small l it
    // looks like; then case is set aside.
    skeleton(&spaced).flat_map(char::to_lowercase).collect()
}

/// Unicode's default-ignorable code points: characters that draw nothing
/// where a font has no glyph for them (zero-width spaces and joiners, the
/// soft hyphen, variation selectors, tags and the like).
fn draws_nothing(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_name_looks_alike() {
        assert!(names_look_alike("Bob Tanaka", "Bob Tanaka"));
    }

    #[test]
    fn case_and_spacing_do_not_tell_names_apart() {
        assert!(names_look_alike("Bob Tanaka", "bob  TANAKA"));
        assert!(names_look_alike(" Bob Tanaka", "Bob Tanaka "));
    }

    #[test]
    fn invisible_characters_do_not_tell_names_apart() {
        assert!(names_look_alike("Bob Tanaka", "Bo\u{200B}b Tana\u{00AD}ka"));
        assert!(names_look_alike("Bob", "\u{2068}Bob\u{2069}"));
        assert!(names_look_alike("Bob", "Bob\u{FE0F}\u{E0041}"));
    }

    #[test]
    fn letters_of_another_script_that_look_the_same_do_not_either() {
        // Cyrillic а and о for the Latin ones.
        assert!(names_look_alike("Bob Tanaka", "B\u{043E}b T\u{0430}naka"));
        // A capital I for a small l.
        assert!(names_look_alike("Alice", "AIice"));
    }

    #[test]
    fn different_names_do_not_look_alike() {
        assert!(!names_look_alike("Bob Tanaka", "Rob Tanaka"));
        assert!(!names_look_alike("Bob", "Bobby"));
        assert!(!names_look_alike("Bob", ""));
    }
}
