//! The library video is played with (DESIGN.md, "Video"): the libmpv this
//! program carries (`libmpv-bundle`), unpacked at start into a folder named
//! by its hash, in the install when this copy is installed; or the person's
//! own build, named by [`OWN`], as the LGPL lets them use one.
//!
//! Nothing here loads it: that is the player's, after a click on Play
//! (`video_player`). Without a library, video is a file's card.

use std::path::{Path, PathBuf};

/// The environment variable that names the person's own build of libmpv,
/// by its absolute path, in place of the one Postrinch carries.
pub const OWN: &str = "POSTRINCH_LIBMPV";

/// Where the library stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Library {
    /// Being unpacked, at start.
    Preparing,
    /// There to be loaded when a video is played.
    Ready(Ready),
    /// None: why, for About.
    Missing(String),
}

/// A library to load.
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    /// The library itself, absolute.
    pub path: PathBuf,
    /// The licenses of what is in it; `None` for the person's own.
    pub licenses: Option<PathBuf>,
    /// The person's own build, not the one Postrinch carries.
    pub own: bool,
}

impl Library {
    pub fn ready(&self) -> Option<&Ready> {
        match self {
            Library::Ready(ready) => Some(ready),
            _ => None,
        }
    }
}

/// Make the library ready to load, on whatever thread: the person's own if
/// they named one, else the carried one, unpacked and checked, the folders
/// of others taken away. Called at start, off the window's thread.
pub fn prepare() -> Library {
    match own(std::env::var_os(OWN).map(PathBuf::from)) {
        Some(Ok(ready)) => return Library::Ready(ready),
        Some(Err(why)) => return Library::Missing(why),
        None => {}
    }
    let Some(bundle) = libmpv_bundle::bundled() else {
        return Library::Missing("this build of Postrinch carries no video library".into());
    };
    let Some(root) = root() else {
        return Library::Missing("this system has no folder to unpack the video library to".into());
    };
    let ready = match bundle.unpack(&root) {
        Ok(unpacked) => Library::Ready(Ready {
            path: unpacked.library().to_owned(),
            licenses: Some(unpacked.licenses()),
            own: false,
        }),
        Err(e) => {
            tracing::warn!("video plays nowhere: {e}");
            Library::Missing(format!("the video library could not be unpacked: {e}"))
        }
    };
    let removed = bundle.remove_others(&root);
    for (path, why) in removed.kept {
        tracing::info!("{} stays until it is not in use: {why}", path.display());
    }
    if let Err(e) = postrinch_update::record_size() {
        tracing::warn!("the install's size is not recorded: {e}");
    }
    ready
}

/// The carried library, checked again just before it is loaded: the file
/// in its folder must still be the one this program carries.
pub fn checked(ready: &Ready) -> Result<PathBuf, String> {
    if ready.own {
        return Ok(ready.path.clone());
    }
    let bundle = libmpv_bundle::bundled().ok_or("this build carries no video library")?;
    let root = root().ok_or("this system has no folder for the video library")?;
    let unpacked = bundle.unpack(&root).map_err(|e| e.to_string())?;
    Ok(unpacked.library().to_owned())
}

/// The person's own build, when [`OWN`] names one.
fn own(named: Option<PathBuf>) -> Option<Result<Ready, String>> {
    let path = named.filter(|p| !p.as_os_str().is_empty())?;
    Some(if !path.is_absolute() {
        Err(format!("{OWN} must be a full path, not {}", path.display()))
    } else if !path.is_file() {
        Err(format!(
            "{OWN} names {}, which is not a file",
            path.display()
        ))
    } else {
        Ok(Ready {
            path,
            licenses: None,
            own: true,
        })
    })
}

/// Where the carried library is unpacked: in the install, or for a copy
/// that is not installed, in Postrinch's cache.
fn root() -> Option<PathBuf> {
    postrinch_update::video_dir().or_else(|| Some(cache_root(&dirs::cache_dir()?)))
}

fn cache_root(cache: &Path) -> PathBuf {
    cache.join("postrinch").join("video")
}

/// Set the C library's numbers to "C" (a point before decimals), which
/// libmpv needs, before anything else runs: it is not safe beside other
/// threads. Rust starts that way and nothing in the window changes it;
/// this makes sure.
pub fn numeric_locale_c() {
    #[cfg(unix)]
    // SAFETY: the first call in main, before any other thread exists; the
    // string is NUL-terminated and outlives the call.
    unsafe {
        libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
    }
}

#[cfg(test)]
#[path = "video_library_tests.rs"]
mod tests;
