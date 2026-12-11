use super::*;
use crate::blobs::test_mail::{mail_with, picture};

#[test]
fn round_trips_and_deduplicates() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let a = blobs.put(b"From: ada\r\n\r\nhello").unwrap();
    let again = blobs.put(b"From: ada\r\n\r\nhello").unwrap();
    assert_eq!(a, again);
    assert_eq!(blobs.get(&a).unwrap().unwrap(), b"From: ada\r\n\r\nhello");
    let missing = "0".repeat(64);
    assert_eq!(blobs.get(&missing).unwrap(), None);
    assert!(blobs.get("../etc/passwd").is_err());
}

#[test]
fn stores_compressed_and_refuses_damage() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let text = b"Subject: rota\r\n\r\n".repeat(200);
    let hash = blobs.put(&text).unwrap();
    let path = blobs.path_of(&hash);
    assert!(fs::metadata(&path).unwrap().len() < text.len() as u64 / 4);

    let other = zstd::encode_all(&b"something else"[..], LEVEL).unwrap();
    fs::write(&path, other).unwrap();
    assert_eq!(
        blobs.get(&hash).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    fs::write(&path, b"not zstd").unwrap();
    assert_eq!(
        blobs.get(&hash).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn open_removes_stray_temporaries() {
    let dir = tempfile::tempdir().unwrap();
    let shard = dir.path().join("ab");
    fs::create_dir_all(&shard).unwrap();
    let stray = shard.join("abcd.123.tmp");
    fs::write(&stray, b"partial").unwrap();
    Blobs::open(dir.path().to_path_buf()).unwrap();
    assert!(!stray.exists());
}

#[test]
fn a_message_kept_as_a_skeleton_is_here_and_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let raw = mail_with(&picture(100_000, 1), "the picture");
    let hash = blobs.put_message(&raw).unwrap();
    assert!(blobs.file(&hash, SKELETON).is_file());
    assert!(!blobs.file(&hash, WHOLE).exists());
    assert!(blobs.contains(&hash));
    assert_eq!(blobs.get(&hash).unwrap().unwrap(), raw);
    // Storing the bytes plainly finds them there.
    assert_eq!(blobs.put(&raw).unwrap(), hash);
    assert!(!blobs.file(&hash, WHOLE).exists());

    assert!(blobs.remove(&hash).unwrap());
    assert!(!blobs.contains(&hash));
    assert_eq!(blobs.get(&hash).unwrap(), None);
    assert!(!blobs.remove(&hash).unwrap());
}

#[test]
fn a_skeleton_whose_part_is_damaged_or_gone_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let png = picture(100_000, 2);
    let hash = blobs.put_message(&mail_with(&png, "the picture")).unwrap();
    let part = hex(&Sha256::digest(&png));
    let other = zstd::encode_all(&picture(100_000, 3)[..], LEVEL).unwrap();
    fs::write(blobs.file(&part, WHOLE), other).unwrap();
    let err = blobs.get(&hash).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    fs::remove_file(blobs.file(&part, WHOLE)).unwrap();
    let err = blobs.get(&hash).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("not here"), "{err}");
}

#[test]
fn a_skeleton_that_names_itself_as_its_part_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = Blobs::open(dir.path().to_path_buf()).unwrap();
    let hash = "ab".repeat(32);
    let cut = split::Cut {
        offset: 0,
        sha256: [0xab; 32],
        line_len: 76,
        flags: 0,
    };
    blobs
        .write(&hash, SKELETON, &split::encode_file(&[cut], b""))
        .unwrap();
    let err = blobs.get(&hash).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{err}");
    // Nor does storing it again go round for ever.
    assert!(blobs.refresh(&hash, 0).is_err());
}

#[test]
fn a_hash_is_held_as_its_bytes() {
    let hash = hex(&[0xab; 32]);
    assert_eq!(hash_bytes(&hash), Some([0xab; 32]));
    assert_eq!(hash_bytes(&hash.to_uppercase()), None, "no file has one");
    assert_eq!(hash_bytes(&hash[1..]), None);
    assert_eq!(hash_bytes(&format!("{}zz", &hash[..62])), None);
}
