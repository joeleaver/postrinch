//! A raw message kept as a skeleton and its big attachments, so that an
//! attachment many messages carry (a picture quoted down a long thread) is
//! kept once.
//!
//! The skeleton is the message with each big base64 body cut out; each cut
//! records where it was and how the body was laid out (line length, line
//! ending, whether the last line ended), and the attachment's decoded bytes
//! are a blob of their own, named by their SHA-256. Rebuilding encodes them
//! again and puts them back. A message is only kept split when that
//! rebuilds it exactly; otherwise it is kept whole.
//!
//! A skeleton file (`<hash>.zsk`, zstd) holds, uncompressed:
//! `SKELETON_MAGIC`, a u32 count of cuts, then per cut (in order) the u64
//! offset in the skeleton where it goes, the 32-byte SHA-256 of its decoded
//! bytes, a u32 line length and a flags byte; then the skeleton's bytes.
//! Integers are big-endian.

use std::io::{self, Read};
use std::ops::Range;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::lines::{self, FLAG_CRLF, FLAG_LAST_EOL};
use super::mime::{self, memchr};

const SKELETON_MAGIC: &[u8] = b"postrinch skeleton 1\n";
/// Bodies smaller than this stay in the skeleton: past it, cutting saves
/// nearly all there is to save (3.02 of 3.05 GB on a real store) with a
/// fifth of the files.
pub(crate) const MIN_CUT: usize = 64 * 1024;
const CUT_LEN: usize = 8 + 32 + 4 + 1;

/// Where an attachment goes back, and how it was laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cut {
    pub offset: u64,
    pub sha256: [u8; 32],
    pub line_len: u32,
    pub flags: u8,
}

/// A message split, with the decoded bytes of each cut.
pub(crate) struct Split {
    pub cuts: Vec<Cut>,
    pub skeleton: Vec<u8>,
    pub parts: Vec<Vec<u8>>,
}

/// `raw` split at its big base64 bodies, or `None` when it has none that
/// rebuild exactly.
///
/// Holds the skeleton and the decoded attachments, and no other copy of
/// the message: each body is decoded a piece at a time, and the split is
/// checked against `raw` by writing it out as [`rebuild`] does and
/// comparing as it goes.
pub(crate) fn split(raw: &[u8], sha256: impl Fn(&[u8]) -> [u8; 32]) -> Option<Split> {
    let mut cuts = Vec::new();
    let mut parts = Vec::new();
    let mut skeleton = Vec::with_capacity(raw.len() / 4);
    let mut copied = 0;
    for body in mime::base64_bodies(raw) {
        let Some(found) = cut(raw, body) else {
            continue;
        };
        skeleton.extend_from_slice(&raw[copied..found.range.start]);
        cuts.push(Cut {
            offset: skeleton.len() as u64,
            sha256: sha256(&found.decoded),
            line_len: found.line_len,
            flags: found.flags,
        });
        parts.push(found.decoded);
        copied = found.range.end;
    }
    if cuts.is_empty() {
        return None;
    }
    skeleton.extend_from_slice(&raw[copied..]);
    let split = Split {
        cuts,
        skeleton,
        parts,
    };
    // Kept split only when it is the message.
    is_message(&split, raw).then_some(split)
}

/// Whether `split` rebuilds to exactly `raw`. Each cut's layout is
/// already checked against its text, so this is the backstop: the one
/// check that the stored pieces are the message, whatever a bug in the
/// cutting might do.
fn is_message(split: &Split, raw: &[u8]) -> bool {
    let mut rest = raw;
    let same = write_out(
        &split.cuts,
        &split.skeleton,
        |i| Ok(split.parts[i].as_slice()),
        |piece| match rest.strip_prefix(piece) {
            Some(after) => {
                rest = after;
                true
            }
            None => false,
        },
    );
    matches!(same, Ok(true)) && rest.is_empty()
}

/// A base64 body that can be cut out: where it is, how it is laid out, and
/// its decoded bytes.
struct Found {
    range: Range<usize>,
    line_len: u32,
    flags: u8,
    decoded: Vec<u8>,
}

/// Base64 characters decoded at a time: a multiple of 4.
const DECODE_CHUNK: usize = 4096;

/// The run of base64 lines at the start of `body`, if it is big enough and
/// encoding its bytes again gives it back.
fn cut(raw: &[u8], body: Range<usize>) -> Option<Found> {
    let text = &raw[body.clone()];
    let first_end = memchr(b'\n', text).unwrap_or(text.len());
    let crlf = first_end > 0 && text[first_end - 1] == b'\r' && first_end < text.len();
    let line_len = if crlf { first_end - 1 } else { first_end };
    if line_len == 0 {
        return None;
    }
    // The base64 lines, up to the first that is not one: first how many
    // characters they hold, so nothing is decoded for a small body.
    let chars: usize = base64_lines(text).map(<[u8]>::len).sum();
    if chars < MIN_CUT {
        return None;
    }
    let mut decoded = Vec::with_capacity(chars / 4 * 3);
    let mut chunk = [0u8; DECODE_CHUNK];
    let mut filled = 0;
    for mut line in base64_lines(text) {
        while !line.is_empty() {
            let take = line.len().min(DECODE_CHUNK - filled);
            chunk[filled..filled + take].copy_from_slice(&line[..take]);
            filled += take;
            line = &line[take..];
            if filled == DECODE_CHUNK {
                STANDARD.decode_vec(&chunk[..], &mut decoded).ok()?;
                filled = 0;
            }
        }
    }
    STANDARD.decode_vec(&chunk[..filled], &mut decoded).ok()?;
    let line_len = u32::try_from(line_len).ok()?;
    let crlf_flag = if crlf { FLAG_CRLF } else { 0 };
    for flags in [crlf_flag | FLAG_LAST_EOL, crlf_flag] {
        if lines::starts_with_laid_out(text, &decoded, line_len, flags) {
            return Some(Found {
                range: body.start..body.start + lines::laid_out_len(decoded.len(), line_len, flags),
                line_len,
                flags,
                decoded,
            });
        }
    }
    None
}

/// The base64 lines at the start of `text`, each without its line ending,
/// up to the first empty line or one that is not base64.
fn base64_lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= text.len() {
            return None;
        }
        let end = memchr(b'\n', &text[at..]).map_or(text.len(), |i| at + i);
        let line = text[at..end].strip_suffix(b"\r").unwrap_or(&text[at..end]);
        if line.is_empty() || !line.iter().all(|&b| is_base64(b)) {
            at = text.len();
            return None;
        }
        at = (end + 1).min(text.len());
        Some(line)
    })
}

fn is_base64(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')
}

/// The message `cuts` and `skeleton` make, with `part(i)` giving the
/// decoded bytes of cut `i`.
pub(crate) fn rebuild(
    cuts: &[Cut],
    skeleton: &[u8],
    mut part: impl FnMut(usize) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(skeleton.len() * 2);
    write_out(cuts, skeleton, &mut part, |piece| {
        out.extend_from_slice(piece);
        true
    })?;
    Ok(out)
}

/// Writes the message `cuts` and `skeleton` make to `sink`, a piece at a
/// time, with `part(i)` giving the decoded bytes of cut `i`. Returns
/// whether `sink` took every piece; fails when the cuts are damaged.
fn write_out<P: AsRef<[u8]>>(
    cuts: &[Cut],
    skeleton: &[u8],
    mut part: impl FnMut(usize) -> io::Result<P>,
    mut sink: impl FnMut(&[u8]) -> bool,
) -> io::Result<bool> {
    let mut copied = 0usize;
    for (i, cut) in cuts.iter().enumerate() {
        let offset = usize::try_from(cut.offset)
            .ok()
            .filter(|&o| o >= copied && o <= skeleton.len())
            .ok_or_else(|| damaged("a cut is out of order"))?;
        if cut.line_len == 0 {
            return Err(damaged("a cut has no line length"));
        }
        if !sink(&skeleton[copied..offset]) {
            return Ok(false);
        }
        if !lines::lay_out(part(i)?.as_ref(), cut.line_len, cut.flags, &mut sink) {
            return Ok(false);
        }
        copied = offset;
    }
    Ok(sink(&skeleton[copied..]))
}

/// A skeleton file's contents, before compression.
pub(crate) fn encode_file(cuts: &[Cut], skeleton: &[u8]) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(SKELETON_MAGIC.len() + 4 + cuts.len() * CUT_LEN + skeleton.len());
    out.extend_from_slice(SKELETON_MAGIC);
    out.extend_from_slice(&(cuts.len() as u32).to_be_bytes());
    for cut in cuts {
        out.extend_from_slice(&cut.offset.to_be_bytes());
        out.extend_from_slice(&cut.sha256);
        out.extend_from_slice(&cut.line_len.to_be_bytes());
        out.push(cut.flags);
    }
    out.extend_from_slice(skeleton);
    out
}

/// The cuts at the head of a skeleton file, read from `file` (its
/// uncompressed contents), which is left at the skeleton's first byte.
pub(crate) fn read_cuts(file: &mut impl Read) -> io::Result<Vec<Cut>> {
    let mut magic = vec![0; SKELETON_MAGIC.len()];
    file.read_exact(&mut magic)?;
    if magic != SKELETON_MAGIC {
        return Err(damaged("not a skeleton"));
    }
    let mut count = [0; 4];
    file.read_exact(&mut count)?;
    let count = u32::from_be_bytes(count) as usize;
    // Each cut is an attachment of at least MIN_CUT bytes of the message.
    if count > 1 << 20 {
        return Err(damaged("too many cuts"));
    }
    let mut cuts = Vec::with_capacity(count);
    for _ in 0..count {
        let mut entry = [0; CUT_LEN];
        file.read_exact(&mut entry)?;
        let (offset, rest) = entry.split_at(8);
        let (sha256, rest) = rest.split_at(32);
        let (line_len, flags) = rest.split_at(4);
        cuts.push(Cut {
            offset: u64::from_be_bytes(offset.try_into().expect("8 bytes")),
            sha256: sha256.try_into().expect("32 bytes"),
            line_len: u32::from_be_bytes(line_len.try_into().expect("4 bytes")),
            flags: flags[0],
        });
    }
    Ok(cuts)
}

fn damaged(why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("skeleton damaged: {why}"),
    )
}

#[cfg(test)]
#[path = "split_tests.rs"]
mod tests;
