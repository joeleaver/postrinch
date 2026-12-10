//! The files every package carries beside the three programs (README and
//! licenses, `shipped.txt`), built into the window so that every install
//! holds them: `--install` writes them, and so does each start of an
//! installed window, since an update is applied by the window it replaces,
//! and an older one moves only the programs.

use std::path::Path;

use crate::busy;

/// Each file's name in a package and an install, and what it holds.
pub(crate) const SHIPPED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/shipped.rs"));

/// Put every shipped file in `dir` as this build carries it. A file that
/// already holds that is left as it is, so a start usually writes nothing.
pub(crate) fn write_into(dir: &Path) -> Result<(), String> {
    for (name, body) in SHIPPED {
        let path = dir.join(name);
        if std::fs::read(&path).is_ok_and(|held| held == *body) {
            continue;
        }
        // Through a file beside it, so a reader never sees half of one.
        let incoming = path.with_extension("incoming");
        std::fs::write(&incoming, body)
            .map_err(|e| format!("writing {}: {e}", incoming.display()))?;
        busy::retry(|| std::fs::rename(&incoming, &path))
            .map_err(|e| format!("putting {} in place: {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codecs_licenses_and_postrinch_s_own_are_shipped() {
        let names: Vec<&str> = SHIPPED.iter().map(|(name, _)| *name).collect();
        for name in [
            "README.md",
            "LICENSE-MIT",
            "LICENSE-APACHE",
            "LICENSE-IBM-Plex.txt",
            "LICENSE-Noto-Emoji.txt",
            "LICENSE-OpenH264.txt",
            "LICENSE-libvpx.txt",
            "PATENTS-libvpx.txt",
            "LICENSE-Opus.txt",
        ] {
            assert!(names.contains(&name), "{name} is not shipped: {names:?}");
        }
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "two shipped files share a name");
        assert!(SHIPPED.iter().all(|(_, body)| !body.is_empty()));
        let openh264 = SHIPPED.iter().find(|(n, _)| *n == "LICENSE-OpenH264.txt");
        let text = String::from_utf8_lossy(openh264.expect("listed").1);
        assert!(text.contains("Cisco"), "not OpenH264's license: {text}");
    }

    #[test]
    fn every_shipped_file_is_written_and_a_changed_one_put_right() {
        let dir = tempfile::tempdir().unwrap();
        write_into(dir.path()).unwrap();
        for (name, body) in SHIPPED {
            assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), *body);
        }
        let (name, body) = SHIPPED[0];
        std::fs::write(dir.path().join(name), "changed by hand").unwrap();
        write_into(dir.path()).unwrap();
        assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), body);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let mut shipped: Vec<String> = SHIPPED.iter().map(|(n, _)| n.to_string()).collect();
        shipped.sort();
        assert_eq!(left, shipped, "nothing but the shipped files is left");
    }
}
