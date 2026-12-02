use super::*;

#[test]
fn the_persons_own_build_is_a_full_path_to_a_file() {
    assert_eq!(own(None), None);
    assert_eq!(own(Some(PathBuf::new())), None);
    let relative = own(Some(PathBuf::from("libmpv.so.2"))).unwrap();
    assert!(relative.unwrap_err().contains("full path"));
    let dir = tempfile::tempdir().unwrap();
    let missing = own(Some(dir.path().join("libmpv.so.2"))).unwrap();
    assert!(missing.unwrap_err().contains("not a file"));
    let file = dir.path().join("libmpv.so.2");
    std::fs::write(&file, b"theirs").unwrap();
    let ready = own(Some(file.clone())).unwrap().unwrap();
    assert_eq!(
        ready,
        Ready {
            path: file,
            licenses: None,
            own: true
        }
    );
    // Theirs is not checked against what Postrinch carries.
    assert_eq!(checked(&ready).unwrap(), ready.path);
}

#[test]
fn a_copy_that_is_not_installed_unpacks_into_its_cache() {
    let cache = Path::new("/home/someone/.cache");
    assert_eq!(
        cache_root(cache),
        Path::new("/home/someone/.cache/postrinch/video")
    );
}
