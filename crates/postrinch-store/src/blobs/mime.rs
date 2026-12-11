//! Where a raw message's base64 bodies are: the byte ranges of the leaves
//! of its MIME tree whose `Content-Transfer-Encoding` is base64.
//!
//! Only as much of MIME as finding them takes: headers, multipart
//! boundaries, and messages attached whole (`message/rfc822`). What this
//! gets wrong costs nothing but space: a split is kept only when the
//! message it rebuilds is the message, byte for byte (split.rs).

use std::ops::Range;

/// Deeper nesting than this is not looked into.
const MAX_DEPTH: usize = 32;

/// The byte ranges of `raw`'s base64 leaf bodies, in order. A range runs
/// from the first byte after the part's headers to the end of the part
/// (the line ending before the next boundary belongs to the boundary).
pub(crate) fn base64_bodies(raw: &[u8]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    entity(raw, 0..raw.len(), 0, &mut out);
    out
}

fn entity(raw: &[u8], span: Range<usize>, depth: usize, out: &mut Vec<Range<usize>>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Some(body_start) = headers_end(raw, span.clone()) else {
        return;
    };
    let headers = Headers::parse(&raw[span.start..body_start]);
    let body = body_start..span.end;
    let content_type = headers.content_type.as_deref().unwrap_or("");
    let media = media_type(content_type);
    if media.starts_with("multipart/") {
        if let Some(boundary) = param(content_type, "boundary") {
            for part in multipart_parts(raw, body, boundary.as_bytes()) {
                entity(raw, part, depth + 1, out);
            }
        }
        return;
    }
    let encoding = headers.encoding.as_deref().unwrap_or("").trim();
    if encoding.eq_ignore_ascii_case("base64") {
        out.push(body);
    } else if media == "message/rfc822" {
        entity(raw, body, depth + 1, out);
    }
}

/// The offset just past the blank line that ends the headers in `span`.
fn headers_end(raw: &[u8], span: Range<usize>) -> Option<usize> {
    let mut line_start = span.start;
    while line_start < span.end {
        let line_end = memchr(b'\n', &raw[line_start..span.end]).map(|i| line_start + i + 1)?;
        let line = &raw[line_start..line_end];
        if line == b"\n" || line == b"\r\n" {
            return Some(line_end);
        }
        line_start = line_end;
    }
    None
}

#[derive(Default)]
struct Headers {
    content_type: Option<String>,
    encoding: Option<String>,
}

impl Headers {
    fn parse(block: &[u8]) -> Self {
        let mut headers = Self::default();
        let text = String::from_utf8_lossy(block);
        // Unfold: a line that begins with white space continues the last.
        let mut fields: Vec<String> = Vec::new();
        for line in text.split('\n') {
            let line = line.trim_end_matches('\r');
            if line.starts_with([' ', '\t']) {
                if let Some(last) = fields.last_mut() {
                    last.push(' ');
                    last.push_str(line.trim_start());
                }
            } else if !line.is_empty() {
                fields.push(line.to_owned());
            }
        }
        for field in fields {
            let Some((name, value)) = field.split_once(':') else {
                continue;
            };
            let name = name.trim();
            if name.eq_ignore_ascii_case("content-type") && headers.content_type.is_none() {
                headers.content_type = Some(value.trim().to_owned());
            } else if name.eq_ignore_ascii_case("content-transfer-encoding")
                && headers.encoding.is_none()
            {
                headers.encoding = Some(value.trim().to_owned());
            }
        }
        headers
    }
}

/// `type/subtype`, lower case.
fn media_type(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// A parameter of a header value, unquoted.
fn param(value: &str, name: &str) -> Option<String> {
    for piece in value.split(';').skip(1) {
        let Some((key, val)) = piece.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case(name) {
            continue;
        }
        let val = val.trim();
        let val = match val.strip_prefix('"') {
            Some(rest) => rest.split('"').next().unwrap_or(""),
            None => val.split_whitespace().next().unwrap_or(""),
        };
        return (!val.is_empty()).then(|| val.to_owned());
    }
    None
}

/// The parts between `--boundary` lines in `body`: each from after its
/// delimiter line to before the line ending that precedes the next.
fn multipart_parts(raw: &[u8], body: Range<usize>, boundary: &[u8]) -> Vec<Range<usize>> {
    let mut delimiters = Vec::new(); // (line start, line end, is the close)
    let mut line_start = body.start;
    while line_start < body.end {
        let line_end = memchr(b'\n', &raw[line_start..body.end])
            .map(|i| line_start + i + 1)
            .unwrap_or(body.end);
        let line = &raw[line_start..line_end];
        if let Some(rest) = line
            .strip_prefix(b"--")
            .and_then(|l| l.strip_prefix(boundary))
        {
            let close = rest.starts_with(b"--");
            let rest = if close { &rest[2..] } else { rest };
            if rest.iter().all(|b| b.is_ascii_whitespace()) {
                delimiters.push((line_start, line_end, close));
                if close {
                    break;
                }
            }
        }
        line_start = line_end;
    }
    let mut parts = Vec::new();
    for pair in delimiters.windows(2) {
        let ((_, after_delimiter, close), (next_start, ..)) = (pair[0], pair[1]);
        if close {
            break;
        }
        // The line ending before the next delimiter belongs to it.
        let mut end = next_start;
        if end > after_delimiter && raw[end - 1] == b'\n' {
            end -= 1;
            if end > after_delimiter && raw[end - 1] == b'\r' {
                end -= 1;
            }
        }
        parts.push(after_delimiter..end.max(after_delimiter));
    }
    parts
}

pub(super) fn memchr(needle: u8, haystack: &[u8]) -> Option<usize> {
    haystack.iter().position(|&b| b == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bodies(raw: &str) -> Vec<&str> {
        base64_bodies(raw.as_bytes())
            .into_iter()
            .map(|r| &raw[r])
            .collect()
    }

    #[test]
    fn finds_base64_leaves_of_nested_multiparts() {
        let raw = "From: ada\r\nContent-Type: multipart/mixed; boundary=\"outer\"\r\n\r\n\
            preamble\r\n--outer\r\nContent-Type: multipart/alternative;\r\n boundary=inner\r\n\r\n\
            --inner\r\nContent-Type: text/plain\r\n\r\nhello\r\n\
            --inner\r\nContent-Type: text/html\r\nContent-Transfer-Encoding: BASE64\r\n\r\nPGI+aGk8L2I+\r\n\
            --inner--\r\n\r\n--outer\r\nContent-Type: image/png\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0K\r\nAAAA\r\n\
            --outer--\r\nepilogue\r\n";
        assert_eq!(bodies(raw), ["PGI+aGk8L2I+", "iVBORw0K\r\nAAAA"]);
    }

    #[test]
    fn finds_them_in_attached_messages_and_with_bare_line_feeds() {
        let raw = "Content-Type: multipart/mixed; boundary=b\n\n--b\n\
            Content-Type: message/rfc822\n\nSubject: fwd\nContent-Transfer-Encoding: base64\n\naGVsbG8=\n\
            --b--\n";
        assert_eq!(bodies(raw), ["aGVsbG8="]);
    }

    #[test]
    fn a_single_part_message_is_its_own_leaf() {
        let raw = "Content-Transfer-Encoding: base64\r\n\r\naGVsbG8=\r\n";
        assert_eq!(bodies(raw), ["aGVsbG8=\r\n"]);
        assert!(bodies("Subject: plain\r\n\r\nhi\r\n").is_empty());
        assert!(bodies("no headers end").is_empty());
    }

    #[test]
    fn a_boundary_must_be_a_whole_line() {
        let raw = "Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n\
            Content-Transfer-Encoding: base64\r\n\r\naGk=\r\n--bb\r\nmore\r\n--b--\r\n";
        assert_eq!(bodies(raw), ["aGk=\r\n--bb\r\nmore"]);
    }
}
