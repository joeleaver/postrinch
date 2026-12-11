//! Base64 laid out in lines, as a cut records it (split.rs), written a
//! piece at a time to a sink rather than built whole: rebuilding a message
//! writes it into the message, and checking a split compares it with the
//! message as it goes, so neither holds the text of an attachment.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// The lines end in CRLF rather than LF.
pub(crate) const FLAG_CRLF: u8 = 1;
/// The last line ends in a line ending too.
pub(crate) const FLAG_LAST_EOL: u8 = 2;

/// Bytes encoded at a time: a multiple of 3, so the pieces' base64 is the
/// whole's, with padding only at the very end.
const CHUNK: usize = 3 * 1024;

fn eol(flags: u8) -> &'static [u8] {
    if flags & FLAG_CRLF != 0 {
        b"\r\n"
    } else {
        b"\n"
    }
}

/// Writes `bytes` in base64 to `sink`, in lines of `line_len` characters
/// with the line ending `flags` gives between them, and after the last
/// when `flags` has [`FLAG_LAST_EOL`]. Stops as soon as `sink` returns
/// `false`, and returns whether every piece was taken.
///
/// `line_len` must not be 0.
pub(crate) fn lay_out(
    bytes: &[u8],
    line_len: u32,
    flags: u8,
    mut sink: impl FnMut(&[u8]) -> bool,
) -> bool {
    let line_len = line_len as usize;
    debug_assert!(line_len > 0, "a line holds at least one character");
    let eol = eol(flags);
    let mut text = [0u8; CHUNK / 3 * 4];
    // Characters written on the current line.
    let mut column = 0;
    for chunk in bytes.chunks(CHUNK) {
        let len = STANDARD
            .encode_slice(chunk, &mut text)
            .expect("the buffer holds a chunk's base64");
        let mut rest = &text[..len];
        while !rest.is_empty() {
            // A line ending goes in only once another character follows it.
            if column == line_len {
                if !sink(eol) {
                    return false;
                }
                column = 0;
            }
            let take = rest.len().min(line_len - column);
            if !sink(&rest[..take]) {
                return false;
            }
            column += take;
            rest = &rest[take..];
        }
    }
    if column > 0 && flags & FLAG_LAST_EOL != 0 {
        return sink(eol);
    }
    true
}

/// How many bytes [`lay_out`] writes for `len` bytes.
pub(crate) fn laid_out_len(len: usize, line_len: u32, flags: u8) -> usize {
    let text = len.div_ceil(3) * 4;
    let lines = text.div_ceil(line_len as usize);
    let eols = match lines {
        0 => 0,
        n if flags & FLAG_LAST_EOL != 0 => n,
        n => n - 1,
    };
    text + eols * eol(flags).len()
}

/// Whether `text` starts with `bytes` laid out as [`lay_out`] lays them.
pub(crate) fn starts_with_laid_out(text: &[u8], bytes: &[u8], line_len: u32, flags: u8) -> bool {
    let mut rest = text;
    lay_out(bytes, line_len, flags, |piece| {
        match rest.strip_prefix(piece) {
            Some(after) => {
                rest = after;
                true
            }
            None => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout as the store made it before it was written in pieces:
    /// the whole text, cut into lines.
    fn whole(bytes: &[u8], line_len: u32, flags: u8) -> Vec<u8> {
        let text = STANDARD.encode(bytes);
        let lines: Vec<&[u8]> = text.as_bytes().chunks(line_len as usize).collect();
        let mut out = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            out.extend_from_slice(line);
            if i + 1 < lines.len() || flags & FLAG_LAST_EOL != 0 {
                out.extend_from_slice(eol(flags));
            }
        }
        out
    }

    fn written(bytes: &[u8], line_len: u32, flags: u8) -> Vec<u8> {
        let mut out = Vec::new();
        assert!(lay_out(bytes, line_len, flags, |piece| {
            out.extend_from_slice(piece);
            true
        }));
        out
    }

    #[test]
    fn pieces_make_the_whole_layout() {
        // Lengths around the chunk size and its padding, line lengths that
        // divide a chunk's text and that do not.
        let bytes: Vec<u8> = (0..3 * CHUNK + 7).map(|i| (i * 31 % 251) as u8).collect();
        for len in [
            0,
            1,
            2,
            3,
            57,
            CHUNK - 1,
            CHUNK,
            CHUNK + 1,
            2 * CHUNK + 2,
            bytes.len(),
        ] {
            for line_len in [1, 4, 63, 76, 77, 4096, 5000] {
                for flags in [0, FLAG_CRLF, FLAG_LAST_EOL, FLAG_CRLF | FLAG_LAST_EOL] {
                    let expected = whole(&bytes[..len], line_len, flags);
                    let got = written(&bytes[..len], line_len, flags);
                    assert_eq!(
                        got, expected,
                        "len {len}, line_len {line_len}, flags {flags}"
                    );
                    assert_eq!(laid_out_len(len, line_len, flags), expected.len());
                    assert!(starts_with_laid_out(
                        &expected,
                        &bytes[..len],
                        line_len,
                        flags
                    ));
                }
            }
        }
    }

    #[test]
    fn a_text_that_differs_anywhere_does_not_start_with_the_layout() {
        let bytes: Vec<u8> = (0..CHUNK * 2).map(|i| (i % 256) as u8).collect();
        let text = whole(&bytes, 76, FLAG_CRLF | FLAG_LAST_EOL);
        for at in [0, 75, 76, 77, text.len() / 2, text.len() - 1] {
            let mut changed = text.clone();
            changed[at] ^= 1;
            assert!(!starts_with_laid_out(
                &changed,
                &bytes,
                76,
                FLAG_CRLF | FLAG_LAST_EOL
            ));
        }
        assert!(!starts_with_laid_out(
            &text[..text.len() - 1],
            &bytes,
            76,
            FLAG_CRLF | FLAG_LAST_EOL
        ));
        // Longer is fine: the text goes on past the attachment.
        let mut longer = text.clone();
        longer.extend_from_slice(b"--boundary--\r\n");
        assert!(starts_with_laid_out(
            &longer,
            &bytes,
            76,
            FLAG_CRLF | FLAG_LAST_EOL
        ));
    }

    #[test]
    fn a_sink_that_refuses_stops_the_writing() {
        let mut calls = 0;
        assert!(!lay_out(&[0; 1000], 76, 0, |_| {
            calls += 1;
            calls < 3
        }));
        assert_eq!(calls, 3);
    }
}
