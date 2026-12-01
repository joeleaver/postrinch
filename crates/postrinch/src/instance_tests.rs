use super::*;
use std::sync::mpsc::channel;

#[test]
fn a_second_start_shows_the_running_window_with_its_token() {
    let dir = tempfile::tempdir().unwrap();
    let (tell, told) = channel();
    listen(dir.path(), move |token| tell.send(token).unwrap()).unwrap();
    ask(dir.path(), Some("leave".into())).unwrap();
    assert_eq!(told.recv().unwrap(), Some("leave".to_owned()));
    ask(dir.path(), None).unwrap();
    assert_eq!(told.recv().unwrap(), None);
}

#[test]
fn a_window_over_another_store_is_not_asked() {
    let (ours, theirs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    listen(theirs.path(), |_| panic!("shown for another store")).unwrap();
    assert!(ask(ours.path(), None).is_err());
}

#[test]
fn a_wrong_key_shows_nothing_and_the_window_still_listens() {
    let dir = tempfile::tempdir().unwrap();
    let (tell, told) = channel();
    listen(dir.path(), move |token| tell.send(token).unwrap()).unwrap();
    let right = std::fs::read(path(dir.path())).unwrap();
    let mut place: Place = serde_json::from_slice(&right).unwrap();
    place.key = "0".repeat(32);
    std::fs::write(path(dir.path()), serde_json::to_vec(&place).unwrap()).unwrap();
    assert!(ask(dir.path(), None).is_err());
    assert!(told.try_recv().is_err());
    std::fs::write(path(dir.path()), right).unwrap();
    ask(dir.path(), None).unwrap();
    assert!(told.recv().is_ok());
}

#[test]
fn what_a_window_that_ended_left_is_not_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    // A port nothing listens on: taken, then let go of.
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|l| l.local_addr())
        .unwrap()
        .port();
    let left = Place {
        port,
        key: "k".into(),
        pid: 1,
    };
    std::fs::write(path(dir.path()), serde_json::to_vec(&left).unwrap()).unwrap();
    assert!(ask(dir.path(), None).is_err());
}

#[cfg(unix)]
#[test]
fn only_the_person_reads_the_key() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(path(dir.path()), b"{}").unwrap();
    listen(dir.path(), |_| {}).unwrap();
    let mode = std::fs::metadata(path(dir.path()))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}
