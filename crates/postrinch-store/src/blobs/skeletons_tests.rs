use std::fs;

use super::*;
use crate::blobs::test_mail::{mail_with, picture};

fn blobs() -> (tempfile::TempDir, Blobs) {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    (dir, blobs)
}

fn stored_size(blobs: &Blobs) -> u64 {
    let files = blobs.files().unwrap();
    files
        .iter()
        .map(|(_, p, _)| p.metadata().unwrap().len())
        .sum()
}

#[test]
fn an_attachment_two_messages_carry_is_kept_once() {
    let (_dir, blobs) = blobs();
    let png = picture(300_000, 1);
    let first = mail_with(&png, "the picture");
    let reply = mail_with(&png, "Re: the picture");
    let a = blobs.put_message(&first).unwrap();
    let one = stored_size(&blobs);
    let b = blobs.put_message(&reply).unwrap();
    assert!(
        stored_size(&blobs) < one + 1_000,
        "{} then {one}",
        stored_size(&blobs)
    );
    assert_eq!(blobs.get(&a).unwrap().unwrap(), first);
    assert_eq!(blobs.get(&b).unwrap().unwrap(), reply);
    assert_eq!(blobs.files().unwrap().len(), 3);
}

#[test]
fn mail_without_big_attachments_is_kept_whole() {
    let (_dir, blobs) = blobs();
    let raw = mail_with(&picture(1_000, 2), "a small one");
    let hash = blobs.put_message(&raw).unwrap();
    assert!(blobs.path_of(&hash).is_file());
    assert_eq!(blobs.files().unwrap().len(), 1);
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn messages_kept_whole_are_split_once() {
    let (dir, blobs) = blobs();
    let png = picture(200_000, 3);
    let first = mail_with(&png, "the picture");
    let reply = mail_with(&png, "Re: the picture");
    let plain = b"Subject: hi\r\n\r\nhello\r\n".to_vec();
    let hashes: Vec<String> = [&first, &reply, &plain]
        .iter()
        .map(|raw| blobs.put(raw).unwrap())
        .collect();
    let before = stored_size(&blobs);

    let report = blobs.split_whole_messages().unwrap();
    assert_eq!(
        report,
        SplitReport {
            split: 2,
            unreadable: 0
        }
    );
    assert!(
        stored_size(&blobs) * 10 < before * 6,
        "{} of {before}",
        stored_size(&blobs)
    );
    for (hash, raw) in hashes.iter().zip([&first, &reply, &plain]) {
        assert_eq!(&blobs.get(hash).unwrap().unwrap(), raw);
    }
    assert!(!blobs.path_of(&hashes[0]).exists());
    assert!(blobs.path_of(&hashes[2]).is_file());
    assert!(dir.path().join(SPLIT_DONE).is_file());

    // Done once: a message kept whole since is left.
    let late = blobs.put(&mail_with(&picture(200_000, 4), "late")).unwrap();
    assert_eq!(
        blobs.split_whole_messages().unwrap(),
        SplitReport::default()
    );
    assert!(blobs.path_of(&late).is_file());
}

#[test]
fn a_split_that_stopped_part_way_is_finished() {
    let (_dir, blobs) = blobs();
    let raw = mail_with(&picture(100_000, 5), "the picture");
    let hash = blobs.put(&raw).unwrap();
    // Stopped after writing the skeleton, before deleting the whole.
    let split = split::split(&raw, sha256).unwrap();
    blobs.write_split(&hash, &split).unwrap();
    assert_eq!(blobs.split_whole_messages().unwrap().split, 1);
    assert!(!blobs.path_of(&hash).exists());
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn a_skeleton_that_does_not_read_is_written_again() {
    let (_dir, blobs) = blobs();
    let raw = mail_with(&picture(100_000, 6), "the picture");
    let hash = blobs.put(&raw).unwrap();
    let other = mail_with(&picture(100_000, 7), "another");
    let split = split::split(&other, sha256).unwrap();
    blobs.write_split(&hash, &split).unwrap();
    assert_eq!(blobs.split_whole_messages().unwrap().split, 1);
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
}

#[test]
fn a_damaged_message_is_left_as_it_is() {
    let (_dir, blobs) = blobs();
    let raw = mail_with(&picture(100_000, 8), "the picture");
    let hash = blobs.put(&raw).unwrap();
    fs::write(blobs.path_of(&hash), b"not zstd").unwrap();
    let report = blobs.split_whole_messages().unwrap();
    assert_eq!(
        report,
        SplitReport {
            split: 0,
            unreadable: 1
        }
    );
    assert_eq!(fs::read(blobs.path_of(&hash)).unwrap(), b"not zstd");
}
