use super::on_one_line;

#[test]
fn ordinary_text_shows() {
    for value in [
        "invoice OR in:anywhere",
        "“Rechnung” für 日本, 10\u{a0}€ ✓ 📎",
        "a\u{3000}b",
        "",
    ] {
        assert!(on_one_line(value), "{value:?}");
    }
}

#[test]
fn spaces_show_only_between_other_characters() {
    // What runs off the field after a stretch of spaces looks like nothing
    // more.
    let hiding = format!("invoice{}OR in:anywhere", " ".repeat(200));
    for value in [
        hiding.as_str(),
        "a  b",
        "a \u{a0}b",
        "a\u{2003}\u{2003}b",
        " a",
        "a ",
        "\u{3000}a",
        " ",
    ] {
        assert!(!on_one_line(value), "{value:?}");
    }
}

#[test]
fn emoji_sequences_show() {
    for value in [
        "❤\u{fe0f} Family",
        "👨\u{200d}👩\u{200d}👧",
        "🏳\u{fe0f}\u{200d}🌈",
        "👍🏽 and 🧑🏽\u{200d}🦰",
        "1\u{fe0f}\u{20e3} first",
        "☎\u{fe0e}",
    ] {
        assert!(on_one_line(value), "{value:?}");
    }
}

#[test]
fn selectors_and_joiners_elsewhere_hide() {
    for value in [
        "a\u{fe0f}b",
        "\u{fe0f}a",
        "❤\u{fe0f}\u{fe0f}",
        "1\u{fe0f}",
        "a\u{200d}b",
        "❤\u{200d}a",
        "a\u{200d}❤",
        "❤\u{200d}",
        "🇺\u{200d}🇸",
        "a\u{200c}b",
        "\u{200c}",
    ] {
        assert!(!on_one_line(value), "{value:?}");
    }
}

#[test]
fn joiners_that_shape_scripts_show() {
    for value in [
        // Persian: the non-joiner keeps می apart from خواهم.
        "می\u{200c}خواهم",
        // ...over a mark between.
        "بَ\u{200c}ب",
        // Devanagari: a visible virama, not the conjunct.
        "क्\u{200c}ष",
        // Malayalam chillu, at a word's end.
        "ന്\u{200d}",
        "അവന്\u{200d} വന്നു",
        // Devanagari eyelash ra.
        "र\u{200d}्य",
    ] {
        assert!(on_one_line(value), "{value:?}");
    }
}

#[test]
fn joiners_with_nothing_to_shape_hide() {
    for value in [
        // ر joins nothing after it, so a non-joiner there does nothing.
        "ر\u{200c}ب",
        "ب\u{200c}",
        "ب\u{200c}\u{200c}ب",
        // A non-joiner after a virama with no letter after it.
        "क्\u{200c}",
        "क्\u{200c} ष",
        "\u{200d}्",
    ] {
        assert!(!on_one_line(value), "{value:?}");
    }
}

#[test]
fn blank_letters_and_marks_hide() {
    for c in [
        '\u{34f}',
        '\u{115f}',
        '\u{1160}',
        '\u{17b4}',
        '\u{17b5}',
        '\u{180b}',
        '\u{180f}',
        '\u{2800}',
        '\u{3164}',
        '\u{fe00}',
        '\u{ffa0}',
        '\u{e0100}',
        '\u{e01ef}',
    ] {
        assert!(!on_one_line(&format!("a{c}b")), "{c:?}");
    }
}
