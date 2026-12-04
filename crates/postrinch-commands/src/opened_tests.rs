use postrinch_model::{Account, Provider};

use super::*;

struct World {
    dir: tempfile::TempDir,
    store: Store,
    opened: Opened,
    me: EmailAddress,
    other: EmailAddress,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let [me, other] =
        ["me@example.org", "other@example.org"].map(|a| EmailAddress::parse(a).unwrap());
    for address in [&me, &other] {
        store
            .put_account(&Account::new(address.clone(), Provider::Google))
            .unwrap();
    }
    let opened = Opened::within(&store, dir.path().join("cache")).unwrap();
    World {
        dir,
        store,
        opened,
        me,
        other,
    }
}

fn id(id: &str) -> ProviderMessageId {
    ProviderMessageId(id.into())
}

#[test]
fn a_removed_accounts_copies_go_and_anothers_stay() {
    let w = world();
    // The same message id in both, as two IMAP accounts can have.
    let mine = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"mine").unwrap();
    let theirs = w
        .opened
        .keep(&w.other, &id("m1"), "a.pdf", b"theirs")
        .unwrap();
    // Opened again, it replaces the read-only copy.
    w.opened.keep(&w.me, &id("m1"), "a.pdf", b"again").unwrap();
    assert_eq!(fs::read(&mine).unwrap(), b"again");
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(mine.exists(), "its account is here");

    w.store.remove_account(&w.me).unwrap();
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(!mine.exists() && !mine.parent().unwrap().parent().unwrap().exists());
    assert_eq!(fs::read(theirs).unwrap(), b"theirs");
}

#[test]
fn no_copy_is_made_once_the_account_is_being_removed() {
    let w = world();
    w.store.begin_removal(&w.me).unwrap();
    assert!(w.opened.keep(&w.me, &id("m1"), "a.pdf", b"late").is_err());
    assert!(!w.dir.path().join("cache").exists());
}

#[test]
fn another_stores_copies_are_left_alone() {
    let w = world();
    let store = Store::open(w.dir.path().join("another")).unwrap();
    store
        .put_account(&Account::new(w.me.clone(), Provider::Google))
        .unwrap();
    let another = Opened::within(&store, w.dir.path().join("cache")).unwrap();
    let theirs = another.keep(&w.me, &id("m1"), "a.pdf", b"x").unwrap();
    w.store.remove_account(&w.me).unwrap();
    w.opened.sweep().unwrap();
    w.opened.sweep_old(w.dir.path()).unwrap();
    assert!(theirs.exists());
}

#[test]
fn copies_earlier_versions_made_go() {
    let w = world();
    let cache = w.dir.path().join("cache");
    let old = cache.join("18f3ab");
    fs::create_dir_all(&old).unwrap();
    write_read_only(&old.join("a.pdf"), b"x").unwrap();
    let temp = w.dir.path().join("temp");
    fs::create_dir_all(temp.join("postrinch-18f3ad.html")).unwrap();
    for name in [
        "postrinch-18f3ab.html",
        "postrinch-18f3ab.png",
        "18f3ab.html",
        "postrinch-a-b.html",
    ] {
        let page = b"<!doctype html><html><head><meta charset=\"utf-8\"><title>T</title>";
        fs::write(temp.join(name), page).unwrap();
    }
    fs::write(temp.join("postrinch-notes.html"), b"<h1>Mine</h1>").unwrap();
    let kept = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"x").unwrap();

    assert_eq!(w.opened.sweep_old(&temp).unwrap(), 0);
    assert!(!old.exists() && kept.exists());
    let mut left: Vec<String> = entries(&temp)
        .unwrap()
        .iter()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "18f3ab.html",
            "postrinch-18f3ab.png",
            "postrinch-18f3ad.html",
            "postrinch-a-b.html",
            "postrinch-notes.html"
        ],
        "only what Postrinch made"
    );
}

/// A copy that cannot be deleted, as one a program has open on Windows,
/// stays until it can, and the rest go.
#[cfg(unix)]
#[test]
fn a_copy_that_cannot_go_yet_goes_the_next_time() {
    use std::os::unix::fs::PermissionsExt;
    let w = world();
    let stuck = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"x").unwrap();
    let free = w.opened.keep(&w.me, &id("m2"), "a.pdf", b"x").unwrap();
    w.store.remove_account(&w.me).unwrap();
    let lock = |mode| {
        let permissions = fs::Permissions::from_mode(mode);
        fs::set_permissions(stuck.parent().unwrap(), permissions).unwrap();
    };
    lock(0o500);
    let left = w.opened.sweep().unwrap();
    if !stuck.exists() {
        return; // Run as root, whom permissions do not stop.
    }
    assert_eq!(left, 1);
    assert!(!free.exists());
    lock(0o700);
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(!stuck.exists());
}

#[cfg(windows)]
#[test]
fn a_copy_a_program_has_open_goes_once_it_is_closed() {
    use std::os::windows::fs::OpenOptionsExt;
    let w = world();
    let held = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"x").unwrap();
    let program = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&held)
        .unwrap();
    w.store.remove_account(&w.me).unwrap();
    assert_eq!(w.opened.sweep().unwrap(), 1);
    drop(program);
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(!held.exists());
}

#[test]
fn a_message_id_makes_a_plain_folder() {
    assert_eq!(folder_for("../18f3:ab"), "18f3ab");
    assert_eq!(folder_for(".."), "message");
}

#[test]
fn copies_still_there_when_the_account_is_added_again_go() {
    let w = world();
    let old = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"old").unwrap();
    w.store.remove_account(&w.me).unwrap();
    w.store
        .put_account(&Account::new(w.me.clone(), Provider::Google))
        .unwrap();
    let new = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"new").unwrap();
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(!old.exists() && new.exists());
}

/// What a link among the copies leads to is not Postrinch's.
#[cfg(unix)]
#[test]
fn only_the_link_goes_not_what_it_leads_to() {
    let w = world();
    let copy = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"x").unwrap();
    let mine = w.dir.path().join("mine");
    fs::create_dir(&mine).unwrap();
    fs::write(mine.join("notes"), b"mine").unwrap();
    let link = copy.parent().unwrap().join("link");
    std::os::unix::fs::symlink(&mine, &link).unwrap();
    w.store.remove_account(&w.me).unwrap();
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(fs::symlink_metadata(link).is_err() && !copy.exists());
    assert_eq!(fs::read(mine.join("notes")).unwrap(), b"mine");
}

#[cfg(unix)]
#[test]
fn folders_that_are_links_are_not_followed() {
    let w = world();
    let mine = w.dir.path().join("mine");
    for at in ["cache", "store", "account"] {
        let copy = w.opened.keep(&w.me, &id("m1"), "a.pdf", b"x").unwrap();
        let of_message = copy.parent().unwrap();
        let folder = match at {
            "cache" => &w.opened.cache,
            "store" => &w.opened.folder,
            _ => of_message.parent().unwrap(),
        };
        fs::create_dir_all(mine.join("18f3ab")).unwrap();
        remove(folder);
        std::os::unix::fs::symlink(&mine, folder).unwrap();
        assert!(w.opened.keep(&w.me, &id("m1"), "a.pdf", b"x").is_err());
        if at != "account" {
            assert!(w.opened.sweep().is_err());
        }
        if at == "cache" {
            assert!(w.opened.sweep_old(w.dir.path()).is_err());
        }
        assert!(mine.join("18f3ab").exists(), "{at}");
        fs::remove_file(folder).unwrap();
    }
}

#[test]
fn a_social_accounts_copies_go_with_it() {
    let w = world();
    let keep = |actor: &str, id: &str, name: &str| {
        w.opened.keep_social(actor, "a.example", id, name, b"bytes")
    };
    assert!(keep("ada@a.example", "att_1", "a.pdf").is_err());
    for actor in ["ada@a.example", "carl@a.example"] {
        let account = postrinch_store::SocialAccount {
            actor: actor.into(),
            state: postrinch_store::SocialAccountState::Active,
            profile: None,
            settings: None,
            key_id: None,
            added: None,
            read_guessed: Default::default(),
            keeps_read_markers: false,
        };
        w.store.put_social_account(&account).unwrap();
    }
    // Ids told apart by case, or by what a folder cannot say, do not share
    // a copy, and a name leads nowhere else.
    let one = keep("ada@a.example", "att_1", "../../a.pdf").unwrap();
    let two = keep("ada@a.example", "ATT_1", "a.pdf").unwrap();
    let three = keep("ada@a.example", "../att_1", "a.exe. ").unwrap();
    let carls = keep("carl@a.example", "att_1", "a.pdf").unwrap();
    assert!(one != two && one.ends_with("a.pdf"));
    assert!(three.ends_with("a.exe"));
    for path in [&one, &two, &three, &carls] {
        assert!(path.starts_with(&w.opened.folder), "{path:?}");
        assert!(fs::metadata(path).unwrap().permissions().readonly());
    }
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(one.exists() && carls.exists());

    w.store.remove_social_account("ada@a.example").unwrap();
    w.opened.sweep().unwrap();
    assert!(!one.exists() && carls.exists());
    assert!(keep("ada@a.example", "att_1", "a.pdf").is_err());
}

#[test]
fn a_social_accounts_copies_still_there_when_it_is_added_again_go() {
    let w = world();
    let add = |added: i64| {
        let account = postrinch_store::SocialAccount {
            actor: "ada@a.example".into(),
            state: postrinch_store::SocialAccountState::Active,
            profile: None,
            settings: None,
            key_id: None,
            added: Some(added),
            read_guessed: Default::default(),
            keeps_read_markers: false,
        };
        w.store.put_social_account(&account).unwrap();
    };
    let keep = |bytes: &[u8]| {
        w.opened
            .keep_social("ada@a.example", "a.example", "att_1", "a.pdf", bytes)
            .unwrap()
    };
    add(1_700_000_000_000);
    // Open in a program on Windows as the account was removed, it stayed.
    let old = keep(b"old");
    w.store.remove_social_account("ada@a.example").unwrap();
    add(1_700_000_500_000);
    let new = keep(b"new");
    assert_eq!(w.opened.sweep().unwrap(), 0);
    assert!(!old.exists() && new.exists());
}
