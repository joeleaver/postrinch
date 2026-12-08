//! The text of a compose form's To, Cc or Bcc line, as people are offered
//! for it (ui/compose_recipients.rs): which address is being typed, what
//! picking someone writes, and how a pasted list is tidied. The line is
//! plain text, `Name <address>, address, …`, read by
//! `postrinch_model::parse_mailboxes`, which these follow: commas and
//! semicolons separate addresses, but not inside quotes or angle brackets.

use postrinch_commands::PersonEntry;
use postrinch_model::{EmailAddress, Mailbox, format_mailboxes, parse_mailboxes};

/// Where each address of `line` starts: after each separator outside
/// quotes and angle brackets.
fn starts(line: &str) -> Vec<usize> {
    let (mut quoted, mut angled) = (false, false);
    let mut out = vec![0];
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => angled = true,
            '>' if !quoted => angled = false,
            ',' | ';' if !quoted && !angled => out.push(i + 1),
            _ => {}
        }
    }
    out
}

/// The address being typed: what follows the line's last separator, from
/// its first letter. Nothing once it has an angle bracket (it is written
/// out in full) or nothing is typed.
pub fn typing(line: &str) -> &str {
    let last = starts(line).last().copied().unwrap_or(0);
    let part = line[last..].trim_start();
    if part.contains(['<', '>']) {
        ""
    } else {
        part.trim_end()
    }
}

/// The line with `person` in place of the address being typed, followed
/// by a comma and a space for the next one.
pub fn pick(line: &str, person: &PersonEntry) -> String {
    let last = starts(line).last().copied().unwrap_or(0);
    let head = line[..last].trim_end();
    let written = match EmailAddress::parse(&person.address) {
        Ok(address) => format_mailboxes(&[Mailbox::new(person.name.clone(), address)]),
        Err(_) => person.address.clone(),
    };
    if head.is_empty() {
        format!("{written}, ")
    } else {
        // A semicolon before is written as the line writes them: a comma.
        let head = head
            .strip_suffix(';')
            .map_or(head.to_owned(), |h| format!("{h},"));
        format!("{head} {written}, ")
    }
}

/// The addresses on `line` (lowercased), but the one being typed: those
/// that read, as a draft's would.
pub fn on_line(line: &str) -> Vec<String> {
    if typing(line).is_empty() {
        return all_on_line(line);
    }
    let last = starts(line).last().copied().unwrap_or(0);
    all_on_line(&line[..last])
}

/// Every address on `line` that reads (lowercased): what is on a line
/// other than the one being typed in.
pub fn all_on_line(line: &str) -> Vec<String> {
    let marks = starts(line);
    let ends = marks.iter().skip(1).map(|&i| i - 1).chain([line.len()]);
    marks
        .iter()
        .zip(ends)
        .filter_map(|(&from, to)| parse_mailboxes(&line[from..to]).ok())
        .flatten()
        .map(|m| m.address.key())
        .collect()
}

/// Whether going from `before` to `after` put in more than one character
/// at once: a paste (or a drop), never a keystroke.
pub fn pasted(before: &str, after: &str) -> bool {
    let prefix = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let (before_rest, after_rest): (Vec<char>, Vec<char>) = (
        before.chars().skip(prefix).collect(),
        after.chars().skip(prefix).collect(),
    );
    let suffix = before_rest
        .iter()
        .rev()
        .zip(after_rest.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    after_rest.len() - suffix > 1
}

/// `line` in the form the line writes: each address once, `, ` between.
/// Addresses pasted one per line arrive with spaces between them (a
/// single-line field turns line breaks into spaces), so a space after a
/// bare address or a closing `>` separates too.
pub fn tidy(line: &str) -> String {
    let marks = starts(line);
    let ends = marks.iter().skip(1).map(|&i| i - 1).chain([line.len()]);
    let mut parts = Vec::new();
    for (&from, to) in marks.iter().zip(ends) {
        parts.extend(split_spaced(&line[from..to]));
    }
    // An address pasted twice is kept where it first was.
    let mut seen = std::collections::HashSet::new();
    parts.retain(|part| match parse_mailboxes(part).as_deref() {
        Ok([one]) => seen.insert(one.address.key()),
        _ => true,
    });
    parts.join(", ")
}

/// One part between separators, split where an address ends and a space
/// follows.
fn split_spaced(part: &str) -> Vec<String> {
    let (mut quoted, mut angled) = (false, false);
    let mut out = Vec::new();
    let mut current = String::new();
    // Whether the word being read is a bare address, or `current` ended
    // with a closing `>`.
    let (mut at, mut closed) = (false, false);
    for c in part.chars() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => angled = true,
            '>' if !quoted => {
                angled = false;
                closed = true;
            }
            '@' if !quoted && !angled => at = true,
            c if c.is_whitespace() && !quoted && !angled => {
                if at || closed {
                    out.push(std::mem::take(&mut current));
                }
                (at, closed) = (false, false);
            }
            _ => {}
        }
        current.push(c);
    }
    out.push(current);
    out.into_iter()
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect()
}

#[cfg(test)]
#[path = "recipient_line_tests.rs"]
mod tests;
