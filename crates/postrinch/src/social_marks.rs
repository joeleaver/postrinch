//! The composer's buttons for the common Markdown marks (docs/ofscp.md
//! "Writing", the authoring mockup's B, I, ⟨⟩, 🔗, ❝ and ☰): each wraps the
//! selected text, or starts the mark at the caret, and says where the
//! selection goes after. Offsets are UTF-16 code units, as a text field's
//! selection is.

/// A mark a button puts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Code,
    Link,
    Quote,
    List,
}

impl Mark {
    /// Every button, in the mockup's order, with what it shows and its
    /// tooltip.
    pub const ALL: [(Mark, &'static str, &'static str); 6] = [
        (Mark::Bold, "B", "Bold"),
        (Mark::Italic, "I", "Italic"),
        (Mark::Code, "\u{27e8}\u{27e9}", "Code"),
        (Mark::Link, "\u{1f517}", "Link"),
        (Mark::Quote, "\u{275d}", "Quote"),
        (Mark::List, "\u{2630}", "List"),
    ];
}

/// `text` with `mark` put around the selection `start..end`, and the new
/// selection: the words marked, or the caret inside an empty mark.
pub fn apply(text: &str, start: usize, end: usize, mark: Mark) -> (String, usize, usize) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = end.min(units.len());
    let start = start.min(end);
    let before = String::from_utf16_lossy(&units[..start]);
    let chosen = String::from_utf16_lossy(&units[start..end]);
    let after = String::from_utf16_lossy(&units[end..]);
    let len = |s: &str| s.encode_utf16().count();
    match mark {
        Mark::Bold | Mark::Italic | Mark::Code => {
            let m = match mark {
                Mark::Bold => "**",
                Mark::Italic => "_",
                _ => "`",
            };
            let out = format!("{before}{m}{chosen}{m}{after}");
            let from = start + len(m);
            (out, from, from + len(&chosen))
        }
        Mark::Link => {
            // [words](|): the caret where the address goes.
            let out = format!("{before}[{chosen}](){after}");
            let at = start + 1 + len(&chosen) + 2;
            (out, at, at)
        }
        Mark::Quote | Mark::List => {
            let prefix = if mark == Mark::Quote { "> " } else { "- " };
            // From the start of the selection's first line.
            let line_start = before.rfind('\n').map_or(0, |i| i + 1);
            let head = &before[..line_start];
            let lead = &before[line_start..];
            let lines: Vec<String> = format!("{lead}{chosen}")
                .split('\n')
                .map(|l| format!("{prefix}{l}"))
                .collect();
            let marked = lines.join("\n");
            let out = format!("{head}{marked}{after}");
            let from = len(head) + len(prefix) + len(lead);
            let to = len(head) + len(&marked);
            (out, from.min(to), to)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_marks_wrap_the_selection_and_keep_it_selected() {
        assert_eq!(
            apply("make it so", 5, 7, Mark::Bold),
            ("make **it** so".into(), 7, 9)
        );
        assert_eq!(
            apply("make it so", 5, 7, Mark::Italic),
            ("make _it_ so".into(), 6, 8)
        );
        assert_eq!(
            apply("run cpal", 4, 8, Mark::Code),
            ("run `cpal`".into(), 5, 9)
        );
    }

    #[test]
    fn with_nothing_selected_the_caret_goes_inside_the_mark() {
        assert_eq!(apply("go ", 3, 3, Mark::Bold), ("go ****".into(), 5, 5));
    }

    #[test]
    fn a_link_puts_the_caret_where_its_address_goes() {
        assert_eq!(
            apply("see docs", 4, 8, Mark::Link),
            ("see [docs]()".into(), 11, 11)
        );
    }

    #[test]
    fn quote_and_list_mark_each_line_from_its_start() {
        assert_eq!(
            apply("intro\none\ntwo", 7, 13, Mark::List),
            ("intro\n- one\n- two".into(), 9, 17)
        );
        assert_eq!(
            apply("said so", 0, 0, Mark::Quote),
            ("> said so".into(), 2, 2)
        );
    }

    #[test]
    fn offsets_count_utf16_units_and_are_kept_in_range() {
        // "🔥" is two UTF-16 units.
        assert_eq!(
            apply("🔥 hot", 3, 6, Mark::Bold),
            ("🔥 **hot**".into(), 5, 8)
        );
        assert_eq!(apply("abc", 9, 2, Mark::Code).0, "ab``c");
    }
}
