//! What the rule editor's fields show of a value, on rinch's own text field,
//! against what `Rule::editor_shows` says of it.

use postrinch_rules::{Action, Condition, Rule, Test};
use rinch::prelude::*;
use rinch::testing::TestApp;

use crate::fonts::FieldInk;

const SIZE: (u32, u32) = (240, 60);

/// Characters the field drops, or shows as nothing or as a space.
const HIDDEN: &[char] = &[
    '\n',
    '\r',
    '\t',
    '\0',
    '\u{b}',
    '\u{c}',
    '\u{85}',
    '\u{ad}',
    '\u{34f}',
    '\u{378}',
    '\u{61c}',
    '\u{115f}',
    '\u{1160}',
    '\u{17b4}',
    '\u{17b5}',
    '\u{180e}',
    '\u{200b}',
    '\u{200c}',
    '\u{200d}',
    '\u{200f}',
    '\u{2028}',
    '\u{2029}',
    '\u{202e}',
    '\u{2060}',
    '\u{2066}',
    '\u{2800}',
    '\u{3164}',
    '\u{e000}',
    '\u{fe0f}',
    '\u{feff}',
    '\u{ffa0}',
    '\u{fffb}',
    '\u{e0001}',
    '\u{e0041}',
    '\u{e0100}',
];

/// The rule editor's field, in the window's fonts and theme.
pub(crate) struct Field {
    pub(crate) app: TestApp,
    value: Signal<String>,
}

impl Field {
    pub(crate) fn new() -> Self {
        Self::with(&[])
    }

    /// The field, with `more` faces besides the window's.
    pub(crate) fn with(more: &[AppFont]) -> Self {
        let value = Signal::new(String::new());
        let app = TestApp::builder(move |__scope: &mut RenderScope| {
            rsx! { TextInput { spellcheck: false, value_fn: move || value.get() } }
        })
        .size(SIZE.0, SIZE.1)
        .fonts(crate::fonts::FONTS)
        .fonts(more)
        .theme(crate::fonts::theme())
        .mount();
        Self { app, value }
    }

    /// What the field holds, and how it looks.
    pub(crate) fn shows(&mut self, value: &str) -> (String, Vec<u8>) {
        self.value.set(value.to_owned());
        self.app.settle();
        let text = self.app.value("input").unwrap();
        let (pixels, ..) = self.app.app().build_pixels(1.0, SIZE, false);
        (text, pixels.to_vec())
    }
}

pub(crate) fn rule(value: &str) -> Rule {
    Rule {
        conditions: vec![Condition::is(Test::GmailSearch(value.into()))],
        ..Rule::new(0, "R")
    }
}

#[test]
fn what_the_field_drops_or_hides_is_not_said_to_show() {
    let mut field = Field::new();
    let (_, without) = field.shows("ab");
    assert_ne!(field.shows("abc").1, without, "the field is drawn");
    let characters = (0..=0x24f).filter_map(char::from_u32);
    for c in characters.chain(HIDDEN.iter().copied()) {
        let value = format!("a{c}b");
        let (text, looks) = field.shows(&value);
        let seen = text == value && looks != without;
        assert!(seen || !rule(&value).editor_shows(&FieldInk), "{c:?}");
    }
    let lines = "invoice\n\nOR in:anywhere";
    assert_eq!(field.shows(lines).0, "invoiceOR in:anywhere");
    assert!(!rule(lines).editor_shows(&FieldInk));
}

#[test]
fn what_runs_off_the_field_after_spaces_is_not_said_to_show() {
    let mut field = Field::new();
    let spaces = format!("invoice{}", " ".repeat(200));
    let hiding = format!("{spaces}OR in:anywhere");
    let (text, looks) = field.shows(&hiding);
    assert_eq!(text, hiding, "the field holds it all");
    assert_eq!(looks, field.shows(&spaces).1, "but shows none of its end");
    assert!(!rule(&hiding).editor_shows(&FieldInk));
    // Text running off the edge shows there is more.
    let long = "invoice OR in:anywhere ".repeat(20);
    let long = long.trim_end();
    assert_ne!(field.shows(long).1, field.shows("invoice").1);
    assert!(rule(long).editor_shows(&FieldInk));
}

#[test]
fn no_value_the_editor_shows_holds_what_the_field_hides() {
    // The ink is asked of the faces of the live app, as the window's are
    // while agents propose rules: without one it would be the system's.
    let _faces = crate::rule_field_ink_tests::window_faces();
    let _window = Field::new();
    let text: [fn(String) -> Test; 13] = [
        Test::FromAddress,
        Test::FromDomain,
        Test::FromWords,
        Test::RecipientAddress,
        Test::ToAddress,
        Test::CcAddress,
        Test::SubjectWords,
        Test::SubjectPhrase,
        Test::Words,
        Test::Phrase,
        Test::AttachmentType,
        Test::AttachmentName,
        Test::GmailSearch,
    ];
    let every = |value: &str| {
        let mut all: Vec<Rule> = text
            .iter()
            .map(|test| Rule {
                conditions: vec![Condition::is(test(value.into()))],
                ..Rule::new(0, "R")
            })
            .collect();
        let asks = Action::AskAgent {
            agent: "x".into(),
            prompt: value.into(),
        };
        for action in [Action::Forward(value.into()), asks] {
            all.push(Rule {
                actions: vec![action],
                ..Rule::new(0, "R")
            });
        }
        all.push(Rule::new(0, value));
        all
    };
    for value in [
        "“Rechnung” für 日本, 10\u{a0}€ ✓ 📎",
        "Family \u{2764}\u{fe0f} 👨\u{200d}👩\u{200d}👧",
        "می\u{200c}خواهم",
    ] {
        for rule in every(value) {
            assert!(rule.editor_shows(&FieldInk), "{rule:?}");
        }
    }
    for c in HIDDEN {
        for rule in every(&format!("a{c}b")) {
            assert!(!rule.editor_shows(&FieldInk), "{rule:?}");
        }
    }
}
