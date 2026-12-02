//! The files of a bundle laid end to end, before compression. Shared by
//! `build.rs`, which writes it, and the library, which reads it back.
//!
//! The format: [`MAGIC`], the number of files (`u32`), then for each its
//! name's length (`u16`), its name (UTF-8, `/` between folders, relative),
//! its length (`u64`) and its bytes. Numbers are little-endian.

/// What a pack starts with.
pub const MAGIC: &[u8; 8] = b"LMPVBND1";

/// One file of a bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the bundle's folder, with `/` between folders.
    pub name: String,
    pub bytes: Vec<u8>,
}

/// `entries` as one pack.
#[allow(dead_code)] // The library writes packs only in its tests.
pub fn write(entries: &[Entry]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let count = u32::try_from(entries.len()).expect("fewer than 2^32 files");
    out.extend_from_slice(&count.to_le_bytes());
    for entry in entries {
        assert!(
            name_is_plain(&entry.name),
            "{:?} is no plain name",
            entry.name
        );
        let len = u16::try_from(entry.name.len()).expect("a name under 64 KiB");
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(entry.name.as_bytes());
        out.extend_from_slice(&(entry.bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&entry.bytes);
    }
    out
}

/// The files of `pack`, or why it is not one.
#[allow(dead_code)] // build.rs only writes.
pub fn read(pack: &[u8]) -> Result<Vec<Entry>, String> {
    let mut rest = pack
        .strip_prefix(MAGIC.as_slice())
        .ok_or("it does not start as a bundle does")?;
    let count = u32::from_le_bytes(take(&mut rest, 4)?.try_into().expect("4 bytes"));
    let mut entries = Vec::new();
    for _ in 0..count {
        let len = u16::from_le_bytes(take(&mut rest, 2)?.try_into().expect("2 bytes"));
        let name = std::str::from_utf8(take(&mut rest, len.into())?)
            .map_err(|_| "a name is not UTF-8")?
            .to_owned();
        if !name_is_plain(&name) {
            return Err(format!("{name:?} is not a plain relative name"));
        }
        let size = u64::from_le_bytes(take(&mut rest, 8)?.try_into().expect("8 bytes"));
        let size = usize::try_from(size).map_err(|_| "a file is too large")?;
        let bytes = take(&mut rest, size)?.to_vec();
        entries.push(Entry { name, bytes });
    }
    if !rest.is_empty() {
        return Err("there is more after its last file".into());
    }
    Ok(entries)
}

fn take<'a>(rest: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
    if rest.len() < n {
        return Err("it ends inside a file".into());
    }
    let (head, tail) = rest.split_at(n);
    *rest = tail;
    Ok(head)
}

/// Is `name` relative, without `.` or `..` parts, empty parts or anything a
/// file system could read as a drive, a stream or a device?
pub fn name_is_plain(name: &str) -> bool {
    !name.is_empty()
        && name.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.ends_with('.')
                && !part.ends_with(' ')
                && part
                    .chars()
                    .all(|c| !c.is_control() && !"\\:*?\"<>|".contains(c))
        })
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
