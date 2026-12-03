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

use super::mime;

const SKELETON_MAGIC: &[u8] = b"postrinch skeleton 1\n";
/// Bodies smaller than this stay in the skeleton: past it, cutting saves
/// nearly all there is to save (3.02 of 3.05 GB on a real store) with a
/// fifth of the files.
pub(crate) const MIN_CUT: usize = 64 * 1024;
const FLAG_CRLF: u8 = 1;
const FLAG_LAST_EOL: u8 = 2;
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
    (rebuild(&split.cuts, &split.skeleton, |i| Ok(split.parts[i].clone())).ok()? == raw)
        .then_some(split)
}

/// A base64 body that can be cut out: where it is, how it is laid out, and
/// its decoded bytes.
struct Found {
    range: Range<usize>,
    line_len: u32,
    flags: u8,
    decoded: Vec<u8>,
}

/// The run of base64 lines at the start of `body`, if it is big enough and
/// encoding its bytes again gives it back.
fn cut(raw: &[u8], body: Range<usize>) -> Option<Found> {
    let text = &raw[body.clone()];
    let first_end = text.iter().position(|&b| b == b'\n').unwrap_or(text.len());
    let crlf = first_end > 0 && text[first_end - 1] == b'\r' && first_end < text.len();
    let line_len = if crlf { first_end - 1 } else { first_end };
    if line_len == 0 {
        return None;
    }
    // The base64 lines, up to the first that is not one.
    let mut data = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let end = text[at..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(text.len(), |i| at + i);
        let line = text[at..end].strip_suffix(b"\r").unwrap_or(&text[at..end]);
        if line.is_empty() || !line.iter().all(|&b| is_base64(b)) {
            break;
        }
        data.extend_from_slice(line);
        at = (end + 1).min(text.len());
    }
    if data.len() < MIN_CUT {
        return None;
    }
    let decoded = STANDARD.decode(&data).ok()?;
    let line_len = u32::try_from(line_len).ok()?;
    let crlf_flag = if crlf { FLAG_CRLF } else { 0 };
    for flags in [crlf_flag | FLAG_LAST_EOL, crlf_flag] {
        let encoded = encode(&decoded, line_len, flags);
        if text.starts_with(&encoded) {
            return Some(Found {
                range: body.start..body.start + encoded.len(),
                line_len,
                flags,
                decoded,
            });
        }
    }
    None
}

fn is_base64(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')
}

/// `bytes` in base64, laid out as a cut says.
fn encode(bytes: &[u8], line_len: u32, flags: u8) -> Vec<u8> {
    let text = STANDARD.encode(bytes);
    let eol: &[u8] = if flags & FLAG_CRLF != 0 {
        b"\r\n"
    } else {
        b"\n"
    };
    let lines: Vec<&[u8]> = text.as_bytes().chunks(line_len as usize).collect();
    let mut out = Vec::with_capacity(text.len() + lines.len() * 2);
    for (i, line) in lines.iter().enumerate() {
        out.extend_from_slice(line);
        if i + 1 < lines.len() || flags & FLAG_LAST_EOL != 0 {
            out.extend_from_slice(eol);
        }
    }
    out
}

/// The message `cuts` and `skeleton` make, with `part(i)` giving the
/// decoded bytes of cut `i`.
pub(crate) fn rebuild(
    cuts: &[Cut],
    skeleton: &[u8],
    mut part: impl FnMut(usize) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(skeleton.len() * 2);
    let mut copied = 0usize;
    for (i, cut) in cuts.iter().enumerate() {
        let offset = usize::try_from(cut.offset)
            .ok()
            .filter(|&o| o >= copied && o <= skeleton.len())
            .ok_or_else(|| damaged("a cut is out of order"))?;
        if cut.line_len == 0 {
            return Err(damaged("a cut has no line length"));
        }
        out.extend_from_slice(&skeleton[copied..offset]);
        out.extend_from_slice(&encode(&part(i)?, cut.line_len, cut.flags));
        copied = offset;
    }
    out.extend_from_slice(&skeleton[copied..]);
    Ok(out)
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
