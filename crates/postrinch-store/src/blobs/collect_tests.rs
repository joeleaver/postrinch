use std::fs;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::super::hex;
use super::*;
use crate::blobs::test_mail::{mail_with, picture};

#[test]
fn retain_deletes_unkept_blobs_past_grace() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let kept = blobs.put(b"kept").unwrap();
    let dropped = blobs.put(b"dropped").unwrap();

    assert_eq!(
        blobs
            .collecting()
            .retain(|h| h == kept, Duration::from_secs(3600))
            .unwrap(),
        0
    );
    let collecting = blobs.collecting();
    blobs.put(b"dropped").unwrap();
    assert_eq!(
        collecting.retain(|h| h == kept, Duration::ZERO).unwrap(),
        0,
        "stored again since the collection began"
    );
    drop(collecting);
    let collecting = blobs.collecting();
    assert_eq!(collecting.retain(|h| h == kept, Duration::ZERO).unwrap(), 1);
    assert!(blobs.get(&kept).unwrap().is_some());
    assert!(blobs.get(&dropped).unwrap().is_none());
}

#[test]
fn a_skeleton_that_stays_keeps_its_parts() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let png = picture(100_000, 1);
    let first = blobs.put_message(&mail_with(&png, "the picture")).unwrap();
    let reply = blobs
        .put_message(&mail_with(&png, "Re: the picture"))
        .unwrap();

    let keep_first = |h: &str| h == first;
    assert_eq!(
        blobs
            .collecting()
            .retain(keep_first, Duration::ZERO)
            .unwrap(),
        1
    );
    assert!(blobs.get(&reply).unwrap().is_none());
    assert_eq!(
        blobs.get(&first).unwrap().unwrap(),
        mail_with(&png, "the picture")
    );

    assert_eq!(
        blobs
            .collecting()
            .retain(|_| false, Duration::ZERO)
            .unwrap(),
        2
    );
    assert!(blobs.files().unwrap().is_empty(), "the part went with it");
}

#[test]
fn a_skeleton_stored_again_while_collecting_keeps_its_parts() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let raw = mail_with(&picture(100_000, 2), "the picture");
    let hash = blobs.put_message(&raw).unwrap();
    let collecting = blobs.collecting();
    blobs.put_message(&raw).unwrap();
    assert_eq!(collecting.retain(|_| false, Duration::ZERO).unwrap(), 0);
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn a_skeleton_stored_again_after_its_parts_were_chosen_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let raw = mail_with(&picture(100_000, 5), "the picture");
    let hash = blobs.put_message(&raw).unwrap();
    let _collecting = blobs.collecting();
    let doomed = blobs.doomed(|_| false, Duration::ZERO).unwrap();
    assert_eq!(doomed.len(), 2, "the skeleton and its part");
    blobs.put_message(&raw).unwrap();
    assert_eq!(blobs.delete(doomed).unwrap(), 0);
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn a_skeleton_whose_part_was_collected_is_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let png = picture(100_000, 3);
    let raw = mail_with(&png, "the picture");
    let hash = blobs.put_message(&raw).unwrap();
    // As a collection that began before does, deleting the part before the
    // skeleton is stored again.
    fs::remove_file(blobs.path_of(&hex(&Sha256::digest(&png)))).unwrap();
    assert_eq!(blobs.put_message(&raw).unwrap(), hash);
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn grace_spares_a_skeleton_and_so_its_old_parts() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let png = picture(100_000, 4);
    let raw = mail_with(&png, "the picture");
    let hash = blobs.put_message(&raw).unwrap();
    // The part came long ago, with another message.
    let part = blobs.path_of(&hex(&Sha256::digest(&png)));
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(7200);
    fs::File::options()
        .write(true)
        .open(&part)
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
    let grace = Duration::from_secs(3600);
    assert_eq!(blobs.collecting().retain(|_| false, grace).unwrap(), 0);
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn a_part_that_is_a_skeleton_keeps_its_own_parts() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    // A message kept split, then forwarded whole as an attachment.
    let inner = mail_with(&picture(100_000, 6), "the picture");
    blobs.put_message(&inner).unwrap();
    let outer = mail_with(&inner, "Fwd: the picture");
    let hash = blobs.put_message(&outer).unwrap();
    let keep = |h: &str| h == hash;
    assert_eq!(blobs.collecting().retain(keep, Duration::ZERO).unwrap(), 0);
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), outer);
}

#[test]
fn a_damaged_skeleton_does_not_stop_a_collection() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let kept = blobs
        .put_message(&mail_with(&picture(100_000, 7), "kept"))
        .unwrap();
    fs::write(blobs.file(&kept, crate::blobs::SKELETON), b"not zstd").unwrap();
    let dropped = blobs.put(b"dropped").unwrap();
    let keep = |h: &str| h == kept;
    // The dropped blob, and the picture only the damaged skeleton named.
    assert_eq!(blobs.collecting().retain(keep, Duration::ZERO).unwrap(), 2);
    assert!(!blobs.contains(&dropped));
}

/// Set a file's modification time back two hours.
fn age(path: &std::path::Path) {
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(7200);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
}

#[test]
fn a_whole_file_beside_a_staying_skeleton_goes_alone() {
    // A split interrupted leaves a message's whole file beside its new
    // skeleton: the old whole file goes, the skeleton in its grace stays,
    // and so do the parts it needs.
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let png = picture(100_000, 8);
    let raw = mail_with(&png, "the picture");
    let hash = blobs.put_message(&raw).unwrap();
    let whole = blobs.file(&hash, crate::blobs::WHOLE);
    fs::write(&whole, b"the message, whole").unwrap();
    age(&whole);
    let part = blobs.path_of(&hex(&Sha256::digest(&png)));
    age(&part);
    let grace = Duration::from_secs(3600);
    assert_eq!(blobs.collecting().retain(|_| false, grace).unwrap(), 1);
    assert!(!whole.exists());
    assert!(part.exists(), "the staying skeleton's part");
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn a_message_kept_both_ways_loses_both() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let hash = blobs
        .put_message(&mail_with(&picture(100_000, 9), "the picture"))
        .unwrap();
    fs::write(
        blobs.file(&hash, crate::blobs::WHOLE),
        b"the message, whole",
    )
    .unwrap();
    // The whole file, the skeleton and its picture.
    assert_eq!(
        blobs
            .collecting()
            .retain(|_| false, Duration::ZERO)
            .unwrap(),
        3
    );
    assert!(blobs.files().unwrap().is_empty());
}
