//! The name of a file someone sent, made plain: what is shown, offered to
//! save under, and written to disk is one and the same, so that the name
//! the person decides by is the name the file gets.

use crate::file_name;

/// The longest a name is, in bytes: what every file system takes, with
/// room for a number beside it.
const MAX_NAME: usize = 200;

/// What a sender's `name` becomes: its last part, without characters that
/// hide or turn around what comes after them, without those some system
/// reads as more than a name, and neither too long nor a device's.
pub fn received_name(name: &str) -> String {
    let shown: String = file_name(name)
        .chars()
        .filter(|c| !is_hidden(*c))
        .map(|c| match c {
            // Windows reads `a.txt:b.exe` as another file, and takes none
            // of the others.
            ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect();
    // Windows drops dots and spaces at the end: `a.exe. ` is `a.exe`.
    let shown = shown.trim().trim_end_matches(['.', ' ']);
    if shown.is_empty() {
        return "attachment".into();
    }
    let name = shortened(shown);
    if is_device(&name) {
        format!("_{name}")
    } else {
        name
    }
}

/// Characters that show nothing themselves: those that turn the direction
/// of the text around, join or part letters, mark bytes, fill a space with
/// nothing, or are tags.
fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// `name` at most [`MAX_NAME`] bytes, its extension kept.
fn shortened(name: &str) -> String {
    if name.len() <= MAX_NAME {
        return name.to_owned();
    }
    let ext = match name.rsplit_once('.') {
        Some((_, ext)) if ext.len() <= 16 => format!(".{ext}"),
        _ => String::new(),
    };
    let mut end = MAX_NAME - ext.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{ext}", name[..end].trim_end_matches(['.', ' ']))
}

/// Whether Windows takes `name` for a device, whatever its extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |of: &str| {
        stem.strip_prefix(of).is_some_and(|n| {
            let mut n = n.chars();
            matches!(n.next(), Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'))
                && n.next().is_none()
        })
    };
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::is_program;

    #[test]
    fn a_plain_name_stays_as_it_is() {
        for name in [
            "setlist.pdf",
            "Été 2026 (final).tar.gz",
            "写真.jpg",
            "notes",
        ] {
            assert_eq!(received_name(name), name);
        }
        assert_eq!(received_name("../../.bashrc"), ".bashrc");
        assert_eq!(received_name("C:\\Windows\\a.pdf"), "a.pdf");
    }

    #[test]
    fn nothing_hides_what_a_file_is() {
        // Reads as "invoice_exe.pdf" turned around.
        let turned = received_name("invoice_\u{202e}fdp.exe");
        assert_eq!(turned, "invoice_fdp.exe");
        assert!(is_program(&turned, "application/pdf"));
        assert_eq!(received_name("a\u{200b}\u{2066}b.txt"), "ab.txt");
        assert_eq!(received_name("a.txt:evil.exe"), "a.txt_evil.exe");
        for ended in [
            "setup.exe.",
            "setup.exe. ",
            "setup.exe\u{200b}",
            "setup.exe\u{a0}.",
        ] {
            assert_eq!(received_name(ended), "setup.exe", "{ended:?}");
        }
        assert_eq!(received_name("..."), "attachment");
        assert_eq!(received_name("\u{202e}"), "attachment");
    }

    #[test]
    fn a_devices_or_an_endless_name_is_made_a_files() {
        assert_eq!(received_name("con.txt"), "_con.txt");
        assert_eq!(received_name("LPT1"), "_LPT1");
        assert_eq!(received_name("console.txt"), "console.txt");
        let long = received_name(&format!("{}.pdf", "é".repeat(300)));
        assert!(long.len() <= MAX_NAME && long.ends_with("é.pdf"), "{long}");
    }
}
