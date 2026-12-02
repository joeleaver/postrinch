//! A libmpv built into the program that plays video with it, so that the
//! program alone carries it: an updater that moves only programs moves the
//! library too.
//!
//! At build time (`build.rs`), the library and its `licenses/` are packed,
//! compressed with zstd and included in the program, with the SHA-256 of
//! each file. At run time, [`Bundle::unpack`] writes them out into a folder
//! of their own, named by the hash of all they hold, and checks every file
//! against the hash compiled in, whether it wrote it now or found it there.
//! A folder is written under a temporary name and renamed into place, so a
//! folder under its own name is whole. [`Bundle::remove_others`] takes away
//! the folders of other bundles once nothing uses them.
//!
//! Nothing here loads the library: the caller hands [`Unpacked::library`],
//! an absolute path, to whatever loads it. Nothing here is of any one
//! program either: where the folders go is the caller's to say.

mod pack;
mod unpack;

use std::path::{Path, PathBuf};

pub use unpack::Removed;

/// What `build.rs` compiles in.
struct Parts {
    compressed: &'static [u8],
    /// The folder's name: hex of the SHA-256 of the whole pack, shortened.
    id: &'static str,
    /// The library's name in the folder.
    library: &'static str,
    /// What the files come to, unpacked.
    size: u64,
    /// Each file's name and SHA-256, in hex.
    files: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/bundle.rs"));

/// The bundle built into this program, if one was.
pub fn bundled() -> Option<Bundle> {
    BUNDLE.as_ref().map(Bundle::of)
}

/// A bundle: a library and its licenses, compressed.
#[derive(Debug, Clone)]
pub struct Bundle {
    compressed: &'static [u8],
    id: String,
    library: String,
    size: u64,
    files: Vec<(String, String)>,
}

impl Bundle {
    fn of(parts: &Parts) -> Self {
        Self {
            compressed: parts.compressed,
            id: parts.id.to_owned(),
            library: parts.library.to_owned(),
            size: parts.size,
            files: parts
                .files
                .iter()
                .map(|(n, h)| ((*n).to_owned(), (*h).to_owned()))
                .collect(),
        }
    }

    /// The name of its folder, made of hex digits.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What its files come to, unpacked, in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Its files in `root`, in the folder [`Bundle::id`] names: those there
    /// already if each is the one compiled in, else written again. `root`
    /// is made if it is not there.
    pub fn unpack(&self, root: &Path) -> Result<Unpacked, Error> {
        unpack::unpack(self, root)
    }

    /// Take away what other bundles, and unpacks that were cut short, left
    /// in `root`. A folder something still uses (a library loaded from it,
    /// on Windows) stays, to go next time; so does an unpack that may still
    /// be going on.
    pub fn remove_others(&self, root: &Path) -> Removed {
        unpack::remove_others(self, root)
    }
}

/// A bundle written out, every file checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpacked {
    dir: PathBuf,
    library: PathBuf,
}

impl Unpacked {
    /// The folder, absolute.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The library, absolute: what to load.
    pub fn library(&self) -> &Path {
        &self.library
    }

    /// The folder of the licenses of everything in the library.
    pub fn licenses(&self) -> PathBuf {
        self.dir.join("licenses")
    }
}

/// Why a bundle could not be unpacked.
#[derive(Debug)]
pub enum Error {
    /// Reading or writing the folder failed.
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
    /// What is compiled in is not a whole bundle.
    Damaged(String),
    /// A file is not the one compiled in, after it was written.
    Changed { path: PathBuf },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Error::Damaged(why) => write!(f, "the bundled library is damaged: {why}"),
            Error::Changed { path } => write!(
                f,
                "{} changed after it was written, so it was not used",
                path.display()
            ),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests;
