//! "Restart to update": the staged programs moved into place together, the
//! new window started, and (at its start) the old one waited out and the
//! files shipped beside the programs put in place (`shipped`).

use std::path::Path;
use std::time::Duration;

use crate::install::{managed_dir, replace_file, write_marker};
use crate::{PROGRAMS, STAGE, WAIT_ENV, exe, newer_than_current, staged_version};

/// How long a restarted window waits for the one it replaces to close. The
/// store takes one opener, so it cannot start before.
const WAIT: Duration = Duration::from_secs(60);

/// First thing in the window, before the store is opened: wait for the
/// process a restart replaces, then tidy what an earlier update left.
/// Answers what to log once logging has started, which it has not yet.
#[must_use = "what it answers is to be logged"]
pub fn at_start() -> Option<String> {
    let mut said = None;
    if let Some(pid) = std::env::var(WAIT_ENV)
        .ok()
        .and_then(|p| p.parse::<u32>().ok())
    {
        // SAFETY: called first in main, before any other thread exists.
        unsafe { std::env::remove_var(WAIT_ENV) };
        if !crate::process::wait_for_exit(pid, WAIT) {
            said = Some(format!(
                "the window this one replaces (pid {pid}) is still open after {}s",
                WAIT.as_secs()
            ));
        }
    }
    if let Some(dir) = managed_dir() {
        clean_up(&dir);
        // An update was applied by the window it replaced, which moved only
        // the programs if it was an older one: the README and licenses this
        // build ships with are put beside them here.
        if let Err(e) = crate::shipped::write_into(&dir) {
            let shipped =
                format!("the files shipped beside the programs are not all in place: {e}");
            said = Some(match said {
                Some(waited) => format!("{waited}; {shipped}"),
                None => shipped,
            });
        }
    }
    #[cfg(windows)]
    crate::win::uninstall::clear_leftovers();
    said
}

fn clean_up(dir: &Path) {
    for name in PROGRAMS {
        let _ = std::fs::remove_file(dir.join(exe(name)).with_extension("old"));
    }
    // A staged update this version has already reached (installed by hand).
    if staged_version(dir).is_some_and(|v| !newer_than_current(&v)) {
        let _ = std::fs::remove_dir_all(dir.join(STAGE));
    }
}

/// Move the staged programs into place, mark the install with their version
/// and start the new window with `args`. The caller closes its window next.
/// Answers the version started.
pub fn apply(args: &[String]) -> Result<String, String> {
    let dir = managed_dir().ok_or("this copy of Postrinch is not an installed one")?;
    let version = staged_version(&dir).ok_or("no update is ready")?;
    let stage = dir.join(STAGE);
    for name in PROGRAMS {
        replace_file(&stage.join(exe(name)), &dir.join(exe(name)))?;
    }
    write_marker(&dir, &version)?;
    // Apps & features shows the version the install's entry says. The
    // update is in place by now, so a registry that will not take the new
    // version is worth a line in the log, not a failed update.
    if let Err(e) = crate::desktop::record_version(&version) {
        tracing::warn!("the update to {version} is installed, but {e}");
    }
    let _ = std::fs::remove_dir_all(&stage);
    std::process::Command::new(dir.join(exe(PROGRAMS[0])))
        .args(args)
        .env(WAIT_ENV, std::process::id().to_string())
        .spawn()
        .map_err(|e| format!("starting {version}: {e}"))?;
    Ok(version)
}
