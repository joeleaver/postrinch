use super::*;
use unicode_bidi::BidiInfo;

/// Every explicit bidi formatting character and implicit mark.
const BIDI_CONTROLS: [char; 12] = [
    '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', // LRE RLE PDF LRO RLO
    '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', // LRI RLI FSI PDI
    '\u{200E}', '\u{200F}', '\u{061C}', // LRM RLM ALM
];

/// Every control character: C0, DEL and C1.
fn controls() -> impl Iterator<Item = char> {
    ('\u{0}'..='\u{1F}')
        .chain(['\u{7F}'])
        .chain('\u{80}'..='\u{9F}')
}

#[test]
fn an_ordinary_name_is_only_wrapped() {
    assert_eq!(
        name_for_window("Ada Lovelace"),
        "\u{2068}Ada Lovelace\u{2069}"
    );
    assert_eq!(plain_name("Ada Lovelace"), "Ada Lovelace");
    assert_eq!(name_for_window("שלום"), "\u{2068}שלום\u{2069}");
    assert_eq!(plain_name("שלום"), "שלום");
}

#[test]
fn an_empty_name_stays_empty() {
    assert_eq!(name_for_window(""), "");
    assert_eq!(plain_name(""), "");
}

#[test]
fn every_control_character_becomes_a_replacement() {
    for c in controls() {
        let raw = format!("a{c}b");
        assert_eq!(
            name_for_window(&raw),
            "\u{2068}a\u{FFFD}b\u{2069}",
            "{:?}",
            c
        );
        assert_eq!(plain_name(&raw), "a\u{FFFD}b", "{:?}", c);
    }
}

#[test]
fn line_and_paragraph_separators_become_replacements() {
    for c in ['\u{2028}', '\u{2029}'] {
        let raw = format!("a{c}b");
        assert_eq!(name_for_window(&raw), "\u{2068}a\u{FFFD}b\u{2069}");
        assert_eq!(plain_name(&raw), "a\u{FFFD}b");
    }
}

#[test]
fn other_characters_pass_through() {
    // Letters of several scripts, emoji with joiners, a combining mark, a
    // non-breaking space: none of them is a control.
    let raw = "Zoë 👩‍💻 عمر\u{00A0}李";
    assert_eq!(plain_name(raw), raw);
    assert_eq!(name_for_window(raw), format!("\u{2068}{raw}\u{2069}"));
}

#[test]
fn agents_get_no_bidi_controls() {
    for c in BIDI_CONTROLS {
        assert_eq!(plain_name(&format!("a{c}b")), "ab", "{:?}", c);
    }
    assert_eq!(plain_name("\u{202E}evil\u{202C}.exe"), "evil.exe");
}

#[test]
fn an_override_stays_inside_the_name() {
    // RLO stays (it acts only within the isolate), the name is wrapped.
    assert_eq!(
        name_for_window("\u{202E}gnp.exe"),
        "\u{2068}\u{202E}gnp.exe\u{2069}"
    );
}

#[test]
fn a_stray_pdi_is_dropped() {
    // It would otherwise close the wrapping FSI and free the RLO after it.
    assert_eq!(
        name_for_window("a\u{2069}\u{202E}b"),
        "\u{2068}a\u{202E}b\u{2069}"
    );
}

#[test]
fn an_isolate_left_open_is_closed() {
    for open in ['\u{2066}', '\u{2067}', '\u{2068}'] {
        assert_eq!(
            name_for_window(&format!("a{open}{open}b")),
            format!("\u{2068}a{open}{open}b\u{2069}\u{2069}\u{2069}")
        );
    }
}

#[test]
fn balanced_isolates_are_kept() {
    let raw = "a\u{2067}b\u{2068}c\u{2069}\u{2069}d";
    assert_eq!(name_for_window(raw), format!("\u{2068}{raw}\u{2069}"));
}

/// The window's text in visual order, with every bidi control taken out.
fn visual(text: &str) -> String {
    let info = BidiInfo::new(text, None);
    assert_eq!(info.paragraphs.len(), 1, "one paragraph: {text:?}");
    let para = &info.paragraphs[0];
    info.reorder_line(para, para.range.clone())
        .chars()
        .filter(|c| !BIDI_CONTROLS.contains(c))
        .collect()
}

/// Shows `raw` between `before` and `after`, the way the window would, and
/// checks two things in visual order: the name's characters sit together,
/// and the text around it is ordered exactly as it is around an empty
/// isolate, so nothing in the name has moved it. `before` and `after` must
/// share no character with the name.
fn assert_isolated(before: &str, raw: &str, after: &str) {
    let shown = name_for_window(raw);
    let name_chars: Vec<char> = shown
        .chars()
        .filter(|c| !BIDI_CONTROLS.contains(c))
        .collect();
    assert!(
        !before
            .chars()
            .chain(after.chars())
            .any(|c| name_chars.contains(&c)),
        "test text overlaps the name"
    );

    let seen = visual(&format!("{before}{shown}{after}"));
    let positions: Vec<usize> = seen
        .chars()
        .enumerate()
        .filter(|(_, c)| name_chars.contains(c))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(positions.len(), name_chars.len(), "{raw:?}");
    if let (Some(first), Some(last)) = (positions.first(), positions.last()) {
        assert_eq!(
            last - first + 1,
            positions.len(),
            "name split up: {raw:?} in {seen:?}"
        );
    }

    let around: String = seen.chars().filter(|c| !name_chars.contains(c)).collect();
    let around_empty = visual(&format!("{before}\u{2068}\u{2069}{after}"));
    assert_eq!(around, around_empty, "text around {raw:?} reordered");
}

/// Names that try to reorder the text around them.
fn hostile_names() -> Vec<String> {
    let mut names: Vec<String> = vec![
        "\u{202E}Eve".into(),
        "Eve\u{202E}".into(),
        "\u{202B}Eve".into(),
        "\u{202D}שלום".into(),
        "שלום".into(),
        "שלום\u{00A0}7".into(),
        "Eve\u{2069}\u{202E}".into(),
        "\u{2069}\u{2069}\u{202E}Eve".into(),
        "\u{2067}Eve".into(),
        "\u{2068}שלום".into(),
        "\u{2066}\u{2067}\u{2068}Eve".into(),
        "Eve\u{202C}\u{202C}\u{202C}".into(),
        "\u{200F}Eve".into(),
        "Eve\u{2029}\u{202E}".into(),
        "Eve\n\u{202E}".into(),
        "\u{85}\u{202E}Eve".into(),
        "\u{2067}\u{2069}\u{2069}\u{202E}Eve".into(),
    ];
    // Every bidi control on its own, before and after a name.
    for c in BIDI_CONTROLS {
        names.push(format!("{c}Eve"));
        names.push(format!("Eve{c}"));
    }
    // Deep nesting, past the algorithm's depth limit of 125.
    names.push(format!("{}Eve", "\u{2067}".repeat(130)));
    names.push(format!("{}Eve", "\u{202E}".repeat(130)));
    names
}

#[test]
fn no_name_reorders_the_text_around_it() {
    let around = [
        ("From ", ": 42 x"),
        ("[", "] 12"),
        ("אבג ", " 12 דה"),
        ("12 ", " אבג"),
    ];
    for raw in hostile_names() {
        for (before, after) in around {
            assert_isolated(before, &raw, after);
        }
    }
}
