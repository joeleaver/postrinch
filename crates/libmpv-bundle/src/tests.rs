use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::pack::{self, Entry, hex};
use crate::unpack::partial_name;
use crate::{Bundle, Error};

/// A bundle of `files`, made as `build.rs` makes one.
fn bundle_of(files: &[(&str, &[u8])]) -> Bundle {
    let entries: Vec<Entry> = files
        .iter()
        .map(|(name, bytes)| Entry {
            name: (*name).to_owned(),
            bytes: bytes.to_vec(),
        })
        .collect();
    let packed = pack::write(&entries);
    let compressed = zstd::encode_all(packed.as_slice(), 3).unwrap();
    Bundle {
        compressed: Vec::leak(compressed),
        id: hex(&Sha256::digest(&packed))[..32].to_owned(),
        library: "libmpv.so.2".into(),
        size: entries.iter().map(|e| e.bytes.len() as u64).sum(),
        files: entries
            .iter()
            .map(|e| (e.name.clone(), hex(&Sha256::digest(&e.bytes))))
            .collect(),
    }
}

fn sample() -> Bundle {
    bundle_of(&[
        ("libmpv.so.2", b"the library"),
        ("licenses/mpv/LICENSE", b"LGPL"),
        ("licenses/README.txt", b"read me"),
    ])
}

#[test]
fn a_pack_reads_back_as_written_and_nothing_else_reads_as_one() {
    let entries = vec![
        Entry {
            name: "a".into(),
            bytes: vec![1, 2, 3],
        },
        Entry {
            name: "b/c".into(),
            bytes: vec![],
        },
    ];
    let packed = pack::write(&entries);
    assert_eq!(pack::read(&packed).unwrap(), entries);
    assert!(pack::read(b"not a bundle").is_err());
    assert!(pack::read(&packed[..packed.len() - 1]).is_err());
    let mut longer = packed.clone();
    longer.push(0);
    assert!(pack::read(&longer).is_err());
}

#[test]
fn a_name_that_could_leave_the_folder_is_not_read() {
    for name in [
        "../x", "/x", "a//b", "a/./b", "C:x", "a\\b", "", "x.", "x ", "nul\u{0}",
    ] {
        assert!(!pack::name_is_plain(name), "{name:?}");
    }
    assert!(pack::name_is_plain("licenses/ffmpeg/COPYING.LGPLv2.1"));
    // Written by hand, as `write` refuses it.
    let mut packed = pack::MAGIC.to_vec();
    packed.extend_from_slice(&1u32.to_le_bytes());
    packed.extend_from_slice(&4u16.to_le_bytes());
    packed.extend_from_slice(b"../x");
    packed.extend_from_slice(&0u64.to_le_bytes());
    assert!(pack::read(&packed).is_err());
}

#[test]
fn unpacking_writes_each_file_into_a_folder_named_by_the_bundle() {
    let root = tempfile::tempdir().unwrap();
    let bundle = sample();
    let unpacked = bundle.unpack(&root.path().join("video")).unwrap();
    assert_eq!(unpacked.dir(), root.path().join("video").join(bundle.id()));
    assert!(unpacked.library().is_absolute());
    assert_eq!(fs::read(unpacked.library()).unwrap(), b"the library");
    assert_eq!(
        fs::read(unpacked.licenses().join("mpv/LICENSE")).unwrap(),
        b"LGPL"
    );
    assert_eq!(bundle.size(), 22);
    // Nothing left under a temporary name.
    assert_eq!(names(&root.path().join("video")), vec![bundle.id()]);
}

#[test]
fn a_whole_folder_is_used_again_and_a_changed_one_is_written_again() {
    let root = tempfile::tempdir().unwrap();
    let bundle = sample();
    let first = bundle.unpack(root.path()).unwrap();
    let before = fs::metadata(first.library()).unwrap().modified().unwrap();
    assert_eq!(bundle.unpack(root.path()).unwrap(), first);
    assert_eq!(
        fs::metadata(first.library()).unwrap().modified().unwrap(),
        before
    );

    fs::write(first.library(), b"someone else's library").unwrap();
    let again = bundle.unpack(root.path()).unwrap();
    assert_eq!(fs::read(again.library()).unwrap(), b"the library");

    fs::remove_file(again.licenses().join("README.txt")).unwrap();
    let again = bundle.unpack(root.path()).unwrap();
    assert_eq!(
        fs::read(again.licenses().join("README.txt")).unwrap(),
        b"read me"
    );
}

#[test]
fn a_damaged_bundle_writes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let mut bundle = sample();
    bundle.compressed = b"not zstd";
    assert!(matches!(bundle.unpack(root.path()), Err(Error::Damaged(_))));
    assert!(names(root.path()).is_empty());

    // Whole, but not what its hashes say.
    let mut bundle = sample();
    bundle.files[0].1 = "0".repeat(64);
    assert!(matches!(
        bundle.unpack(root.path()),
        Err(Error::Changed { .. })
    ));
    assert!(names(root.path()).is_empty());
}

#[test]
fn other_bundles_and_abandoned_unpacks_go_and_nothing_else() {
    let root = tempfile::tempdir().unwrap();
    let old = bundle_of(&[("libmpv.so.2", b"an older library")]);
    let new = sample();
    old.unpack(root.path()).unwrap();
    new.unpack(root.path()).unwrap();
    let theirs = root.path().join("notes");
    fs::create_dir(&theirs).unwrap();
    fs::write(
        root.path().join("0123456789abcdef0123456789abcdef"),
        b"a file",
    )
    .unwrap();
    let going_on = root.path().join(partial_name(new.id(), 1));
    fs::create_dir(&going_on).unwrap();
    let abandoned = root.path().join(partial_name(old.id(), 2));
    fs::create_dir(&abandoned).unwrap();
    set_old(&abandoned);

    let done = new.remove_others(root.path());
    let mut removed = done.removed.clone();
    removed.sort();
    let mut want = vec![root.path().join(old.id()), abandoned];
    want.sort();
    assert_eq!(removed, want);
    assert!(done.kept.is_empty());
    let mut left = names(root.path());
    left.sort();
    let mut expected = vec![
        new.id().to_owned(),
        "notes".to_owned(),
        "0123456789abcdef0123456789abcdef".to_owned(),
        partial_name(new.id(), 1),
    ];
    expected.sort();
    assert_eq!(left, expected);
    // A root that is not there is nothing to do.
    assert_eq!(
        new.remove_others(&root.path().join("missing")),
        Default::default()
    );
}

#[test]
fn this_build_has_no_bundle_unless_one_was_given() {
    let given = option_env!("LIBMPV_BUNDLE_DIR").is_some_and(|d| !d.is_empty());
    assert_eq!(crate::bundled().is_some(), given);
}

#[test]
fn the_bundle_built_in_unpacks_whole() {
    let Some(bundle) = crate::bundled() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let unpacked = bundle.unpack(root.path()).unwrap();
    let library = fs::read(unpacked.library()).unwrap();
    let magic: &[u8] = if cfg!(windows) { b"MZ" } else { b"\x7fELF" };
    assert!(library.starts_with(magic));
    assert!(unpacked.licenses().join("README.txt").is_file());
    let size: u64 = bundle
        .files
        .iter()
        .map(|(name, _)| fs::metadata(unpacked.dir().join(name)).unwrap().len())
        .sum();
    assert_eq!(size, bundle.size());
}

/// Windows refuses to rename a folder while a file in it is open without
/// sharing deletion, as a virus scanner may hold one just written.
#[cfg(windows)]
#[test]
fn a_folder_held_for_a_moment_is_still_renamed() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = tempfile::tempdir().unwrap();
    let (from, to) = (root.path().join("from"), root.path().join("to"));
    fs::create_dir(&from).unwrap();
    fs::write(from.join("libmpv-2.dll"), b"x").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(from.join("libmpv-2.dll"))
        .unwrap();
    // Held, the rename is refused: what the retry waits out.
    let refused = fs::rename(&from, &to).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    let scanner = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        drop(held);
    });
    crate::unpack::rename(&from, &to).unwrap();
    scanner.join().unwrap();
    assert!(to.join("libmpv-2.dll").is_file() && !from.exists());
}

fn names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// Make `dir` look an hour old.
fn set_old(dir: &Path) {
    let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(dir)
            .unwrap()
    };
    #[cfg(not(windows))]
    let file = fs::File::open(dir).unwrap();
    file.set_modified(hour_ago).unwrap();
}
