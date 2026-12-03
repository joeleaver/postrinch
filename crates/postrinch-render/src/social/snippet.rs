//! A draft's first words as plain text, for its row in a list (the
//! authoring mockup's Drafts): its Markdown read as a reader would, the
//! title an article's body gives itself left out, pictures by their
//! captions not at all, and blocks run together on one line.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

/// The first words of `text`, a Markdown body, at most `most` characters
/// of them, cut at a word with "…" where there is more. With `titled`, a
/// leading level-1 heading is the post's title and is left out.
pub fn markdown_snippet(text: &str, titled: bool, most: usize) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    // Inside the leading heading, or a picture's caption.
    let mut skipping = 0usize;
    let mut first = true;
    let mut length = 0usize;
    let mut more = false;
    for event in Parser::new(text) {
        let starts = std::mem::take(&mut first);
        match event {
            Event::Start(Tag::Heading { level, .. })
                if starts && titled && level == pulldown_cmark::HeadingLevel::H1 =>
            {
                skipping += 1;
            }
            Event::Start(Tag::Image { .. }) => skipping += 1,
            Event::End(TagEnd::Heading(_) | TagEnd::Image) if skipping > 0 => skipping -= 1,
            Event::Text(t) | Event::Code(t) if skipping == 0 => {
                for (n, piece) in t.split(char::is_whitespace).enumerate() {
                    if n > 0 {
                        end_word(&mut words, &mut word, &mut length);
                    }
                    word.push_str(piece);
                }
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::TableCell
                | TagEnd::BlockQuote(_),
            ) => {
                end_word(&mut words, &mut word, &mut length);
            }
            _ => {}
        }
        if length > most {
            more = true;
            break;
        }
    }
    end_word(&mut words, &mut word, &mut length);
    let mut out = String::new();
    for w in words {
        let sep = usize::from(!out.is_empty());
        if out.chars().count() + sep + w.chars().count() > most {
            more = true;
            break;
        }
        if sep == 1 {
            out.push(' ');
        }
        out.push_str(&w);
    }
    if more {
        out.push('\u{2026}');
    }
    out
}

/// A word ends: it joins `words`, counted in `length`.
fn end_word(words: &mut Vec<String>, word: &mut String, length: &mut usize) {
    if word.is_empty() {
        return;
    }
    *length += word.chars().count() + 1;
    words.push(std::mem::take(word));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_go_and_blocks_run_together() {
        let body =
            "Part *three* ended\nwith a [filter](https://e.example).\n\n- that `sounded` right";
        assert_eq!(
            markdown_snippet(body, false, 200),
            "Part three ended with a filter. that sounded right"
        );
    }

    #[test]
    fn an_articles_title_and_its_pictures_are_left_out() {
        let body = "# Ladder filters\n\n![The sweep](attachment:draft.0)\n\nNotes on the envelope.";
        assert_eq!(markdown_snippet(body, true, 200), "Notes on the envelope.");
        // A memo has no title: its heading is what it says.
        assert_eq!(
            markdown_snippet(body, false, 200),
            "Ladder filters Notes on the envelope."
        );
        // Only a leading heading is a title.
        assert_eq!(
            markdown_snippet("Intro.\n\n# Later", true, 200),
            "Intro. Later"
        );
    }

    #[test]
    fn a_long_one_is_cut_at_a_word() {
        let body = "Part three ended with a filter that sounded right and cost too much";
        assert_eq!(
            markdown_snippet(body, false, 20),
            "Part three ended\u{2026}"
        );
        assert_eq!(markdown_snippet("", false, 20), "");
    }
}
