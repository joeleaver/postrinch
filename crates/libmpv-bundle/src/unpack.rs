//! Writing a bundle out, checking it, and clearing away the others.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::pack::{self, hex};
use crate::{Bundle, Error, Unpacked};

/// What an unfinished unpack's folder starts with.
const PARTIAL: &str = ".partial-";

/// How old an unfinished unpack must be before it is taken for one that was
/// cut short rather than one going on in another process.
const ABANDONED: Duration = Duration::from_secs(10 * 60);

pub(crate) fn unpack(bundle: &Bundle, root: &Path) -> Result<Unpacked, Error> {
    let io = |path: &Path| {
        let path = path.to_owned();
        move |error| Error::Io { path, error }
    };
    fs::create_dir_all(root).map_err(io(root))?;
    let root = std::path::absolute(root).map_err(io(root))?;
    let dir = root.join(&bundle.id);
    let unpacked = Unpacked {
        library: dir.join(&bundle.library),
        dir: dir.clone(),
    };
    if dir.exists() {
        if check(bundle, &dir).is_ok() {
            return Ok(unpacked);
        }
        // Not whole, or changed: written again from what is compiled in.
        fs::remove_dir_all(&dir).map_err(io(&dir))?;
    }
    let partial = root.join(format!("{PARTIAL}{}-{}", bundle.id, std::process::id()));
    if partial.exists() {
        fs::remove_dir_all(&partial).map_err(io(&partial))?;
    }
    let written = write(bundle, &partial).and_then(|()| check(bundle, &partial));
    if let Err(e) = written {
        let _ = fs::remove_dir_all(&partial);
        return Err(e);
    }
    if let Err(error) = rename(&partial, &dir) {
        let _ = fs::remove_dir_all(&partial);
        // Another process put it there first.
        if check(bundle, &dir).is_err() {
            return Err(Error::Io { path: dir, error });
        }
    }
    Ok(unpacked)
}

/// How long a folder's rename waits out another program holding a file
/// in it, and how often it tries.
const HELD_FOR: Duration = Duration::from_secs(3);
const HELD_TRIES: u32 = 30;

/// Rename the folder `from` to `to`. On Windows a virus scanner or the
/// search indexer may hold a file just written for a moment, and the rename
/// is refused meanwhile: it is tried again, for a few seconds, while `to`
/// is not there.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 1;
    loop {
        match fs::rename(from, to) {
            Err(e)
                if e.kind() == io::ErrorKind::PermissionDenied
                    && tries < HELD_TRIES
                    && !to.exists() =>
            {
                tries += 1;
                std::thread::sleep(HELD_FOR / HELD_TRIES);
            }
            done => return done,
        }
    }
}

/// Write `bundle`'s files into `dir`, which is made.
fn write(bundle: &Bundle, dir: &Path) -> Result<(), Error> {
    let packed = zstd::decode_all(bundle.compressed)
        .map_err(|e| Error::Damaged(format!("it does not decompress: {e}")))?;
    let entries = pack::read(&packed).map_err(Error::Damaged)?;
    for entry in entries {
        let path = dir.join(&entry.name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| Error::Io {
                path: parent.to_owned(),
                error,
            })?;
        }
        fs::write(&path, &entry.bytes).map_err(|error| Error::Io { path, error })?;
    }
    Ok(())
}

/// Is each of `bundle`'s files in `dir` the one compiled in?
fn check(bundle: &Bundle, dir: &Path) -> Result<(), Error> {
    for (name, want) in &bundle.files {
        let path = dir.join(name);
        let bytes = fs::read(&path).map_err(|error| Error::Io {
            path: path.clone(),
            error,
        })?;
        if hex(&Sha256::digest(&bytes)) != *want {
            return Err(Error::Changed { path });
        }
    }
    Ok(())
}

/// What [`Bundle::remove_others`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Removed {
    /// The folders taken away.
    pub removed: Vec<PathBuf>,
    /// Those that could not be, and why: in use, most likely.
    pub kept: Vec<(PathBuf, String)>,
}

pub(crate) fn remove_others(bundle: &Bundle, root: &Path) -> Removed {
    let mut done = Removed::default();
    let Ok(entries) = fs::read_dir(root) else {
        return done;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_dir()) || name == bundle.id {
            continue;
        }
        let other = is_id(name);
        let abandoned = name.starts_with(PARTIAL) && !recent(&path, now);
        if !(other || abandoned) {
            // Not a folder of ours.
            continue;
        }
        match fs::remove_dir_all(&path) {
            Ok(()) => done.removed.push(path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => done.kept.push((path, e.to_string())),
        }
    }
    done
}

/// Is `name` a bundle's folder?
fn is_id(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Was `path` changed less than [`ABANDONED`] before `now`?
fn recent(path: &Path, now: SystemTime) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|at| now.duration_since(at).unwrap_or_default() < ABANDONED)
}

#[cfg(test)]
pub(crate) fn partial_name(id: &str, pid: u32) -> String {
    format!("{PARTIAL}{id}-{pid}")
}
