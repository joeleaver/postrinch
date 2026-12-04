//! The Mark of the Web: on Windows, a file saved from what someone sent is
//! marked as from the Internet, so that the system and the programs that
//! open it treat it so (SmartScreen, Office's Protected View). It is the
//! file's `Zone.Identifier` stream, as browsers and mail programs write it.
//! Other systems have no such mark.

use std::path::Path;

/// What the mark says: from the Internet zone.
#[cfg(any(windows, test))]
const MARK: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";

/// Mark the file at `path` as from the Internet. A drive whose file system
/// keeps no streams (FAT, a network share) cannot be marked: that is said
/// in the log, and the file stays saved.
pub fn from_internet(path: &Path) {
    if let Err(error) = mark(path) {
        tracing::warn!(%error, path = %path.display(), "a saved file was not marked as from the Internet");
    }
}

#[cfg(windows)]
fn mark(path: &Path) -> std::io::Result<()> {
    std::fs::write(stream_of(path), MARK)
}

#[cfg(not(windows))]
fn mark(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The path of the mark's stream of the file at `path`.
#[cfg(any(windows, test))]
fn stream_of(path: &Path) -> std::path::PathBuf {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    stream.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_the_files_zone_stream() {
        let path = Path::new("saved").join("stage.png");
        let stream = stream_of(&path);
        assert_eq!(
            stream.file_name().and_then(|n| n.to_str()),
            Some("stage.png:Zone.Identifier")
        );
        assert!(MARK.contains("ZoneId=3"));
    }

    #[cfg(windows)]
    #[test]
    fn a_saved_file_is_marked_as_from_the_internet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stage.png");
        std::fs::write(&path, b"picture").unwrap();
        from_internet(&path);
        let said = std::fs::read_to_string(stream_of(&path)).unwrap();
        assert!(
            said.starts_with("[ZoneTransfer]") && said.contains("ZoneId=3"),
            "{said:?}"
        );
        // The file itself is as it was.
        assert_eq!(std::fs::read(&path).unwrap(), b"picture");
    }
}
