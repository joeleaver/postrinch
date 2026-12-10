//! The install: a folder of the person's own holding the three programs, the
//! files shipped beside them (`shipped`) and the marker, plus its place on the desktop (`desktop`): on Linux links on
//! the PATH and a menu entry, on Windows a Start-menu entry, the PATH and
//! Apps & features.

use std::path::{Path, PathBuf};

use crate::desktop::{self, Icons};
use crate::{CURRENT, MARKER, PROGRAMS, exe};
use crate::{busy, shipped};

/// The folder `--install` puts Postrinch in: `~/.local/share/postrinch-app`
/// on Linux, `%LOCALAPPDATA%\Programs\Postrinch` on Windows. Mail and
/// settings live elsewhere, so removing one never touches the other.
pub fn install_dir() -> Option<PathBuf> {
    let base = dirs::data_local_dir()?;
    Some(if cfg!(windows) {
        base.join("Programs").join("Postrinch")
    } else {
        base.join("postrinch-app")
    })
}

/// The managed install the running program is in, if it is in one.
pub fn managed_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let dir = exe.parent()?.to_path_buf();
    dir.join(MARKER).is_file().then_some(dir)
}

/// Where the running window unpacks its video library: in its install,
/// where the uninstall and Apps & features' size know it, when it is an
/// installed one.
pub fn video_dir() -> Option<PathBuf> {
    managed_dir().map(|dir| dir.join(crate::VIDEO))
}

/// What [`install`] did.
#[derive(Debug)]
pub struct Installed {
    /// The install folder.
    pub dir: PathBuf,
    /// Sentences for the person: what was left alone, what changed that
    /// they should know of. `--install` runs before logging starts, so the
    /// caller prints them.
    pub notes: Vec<String>,
}

/// `postrinch --install`: copy the three programs from the running one's
/// folder into [`install_dir`] with the files shipped beside them, mark it,
/// and put it on the PATH and in the menu.
pub fn install(icons: &Icons) -> Result<Installed, String> {
    let dir = install_dir().ok_or("this system has no local data folder to install into")?;
    let exe_path = std::env::current_exe().map_err(|e| format!("finding this program: {e}"))?;
    let from = exe_path.parent().ok_or("this program has no folder")?;
    put_in(from, &dir)?;
    let notes = desktop::integrate(&dir, icons)?;
    Ok(Installed { dir, notes })
}

/// Fill `dir` from the package unpacked in `from`: the three programs, the
/// README and licenses this build carries (`shipped`), and the marker.
fn put_in(from: &Path, dir: &Path) -> Result<(), String> {
    let missing: Vec<String> = PROGRAMS
        .iter()
        .map(|name| exe(name))
        .filter(|name| !from.join(name).is_file())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "{} must be beside this program in {}: the three are installed together",
            missing.join(" and "),
            from.display()
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let same = |a: &Path, b: &Path| {
        a.canonicalize()
            .ok()
            .is_some_and(|a| b.canonicalize().ok() == Some(a))
    };
    if !same(from, dir) {
        for name in PROGRAMS.map(exe) {
            copy_over(&from.join(&name), &dir.join(&name))?;
        }
    }
    shipped::write_into(dir)?;
    write_marker(dir, CURRENT)
}

pub(crate) fn write_marker(dir: &Path, version: &str) -> Result<(), String> {
    let body = serde_json::json!({ "version": version }).to_string();
    std::fs::write(dir.join(MARKER), body).map_err(|e| format!("writing the install marker: {e}"))
}

/// Copy `from` to `to` through a file beside `to`, so a running `to` is
/// never half written.
fn copy_over(from: &Path, to: &Path) -> Result<(), String> {
    let tmp = to.with_extension("incoming");
    // One an earlier, interrupted install left, perhaps held a moment.
    match busy::retry(|| std::fs::remove_file(&tmp)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("removing {}: {e}", tmp.display()));
        }
        _ => {}
    }
    std::fs::copy(from, &tmp).map_err(|e| format!("copying {}: {e}", from.display()))?;
    replace_file(&tmp, to)
}

/// Move `new` over `dest`. On Linux and macOS a rename: a running `dest`
/// keeps its open file. Windows will not replace a running program, but it
/// will rename one, so the old file steps aside to `*.old` first (removed
/// at the next start). A file another process holds for a moment (Defender
/// scanning it) is waited for (`busy`).
pub(crate) fn replace_file(new: &Path, dest: &Path) -> Result<(), String> {
    if cfg!(windows) && dest.exists() {
        let old = dest.with_extension("old");
        match busy::retry(|| std::fs::remove_file(&old)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("removing {}: {e}", old.display()));
            }
            _ => {}
        }
        busy::retry(|| std::fs::rename(dest, &old))
            .map_err(|e| format!("moving {} aside: {e}", dest.display()))?;
    }
    busy::retry(|| std::fs::rename(new, dest))
        .map_err(|e| format!("putting {} in place: {e}", dest.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("making {} runnable: {e}", dest.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `--install` leaves from an unpacked package: the programs, the
    /// README and every license beside them (OpenH264's BSD license must
    /// travel with a program carrying it), and the marker.
    #[test]
    fn an_install_holds_the_programs_their_licenses_and_the_marker() {
        let package = tempfile::tempdir().unwrap();
        for name in PROGRAMS.map(exe) {
            std::fs::write(package.path().join(&name), name.as_bytes()).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Postrinch");
        put_in(package.path(), &install).unwrap();
        let mut held: Vec<String> = std::fs::read_dir(&install)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        held.sort();
        let mut expected: Vec<String> = PROGRAMS.map(exe).to_vec();
        expected.extend(shipped::SHIPPED.iter().map(|(name, _)| name.to_string()));
        expected.push(MARKER.to_owned());
        expected.sort();
        assert_eq!(held, expected);
        assert!(held.contains(&"LICENSE-OpenH264.txt".to_owned()));
        let cli = std::fs::read_to_string(install.join(exe("postrinch-cli"))).unwrap();
        assert_eq!(cli, exe("postrinch-cli"));
    }

    #[test]
    fn an_install_refuses_a_package_without_all_three_programs() {
        let package = tempfile::tempdir().unwrap();
        std::fs::write(package.path().join(exe("postrinch")), "").unwrap();
        let install = package.path().join("install");
        let refused = put_in(package.path(), &install).unwrap_err();
        assert!(refused.contains(&exe("postrinch-mcp")), "{refused}");
        assert!(!install.exists());
    }

    #[test]
    fn a_file_is_replaced_whole_and_runnable() {
        let dir = tempfile::tempdir().unwrap();
        let (new, dest) = (dir.path().join("new"), dir.path().join("dest"));
        std::fs::write(&dest, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        replace_file(&new, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "new");
        assert!(!new.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    /// What "Restart to update" does to the window that asks for it: the
    /// program is replaced while it runs. Windows refuses to overwrite a
    /// running program, so it is moved aside to `*.old` first.
    #[test]
    fn a_running_program_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(exe("running"));
        // This test binary, copied, running its own test that only sleeps.
        std::fs::copy(std::env::current_exe().unwrap(), &dest).unwrap();
        let mut running = crate::process::tests::sleeping(&dest);
        let new = dir.path().join("new");
        std::fs::write(&new, "new").unwrap();
        let replaced = replace_file(&new, &dest);
        running.kill().unwrap();
        running.wait().unwrap();
        replaced.unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "new");
        assert_eq!(dest.with_extension("old").exists(), cfg!(windows));
    }

    /// The update's rename while a scanner holds the program: it waits
    /// for the scanner to let go rather than failing the update.
    #[cfg(windows)]
    #[test]
    fn a_program_held_for_a_moment_is_still_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (new, dest) = (dir.path().join("new"), dir.path().join(exe("program")));
        std::fs::write(&dest, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        let held = crate::busy::tests::hold(&dest, std::time::Duration::from_millis(300));
        replace_file(&new, &dest).unwrap();
        held.join().unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "new");
    }
}
