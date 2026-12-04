use postrinch_store::{SocialAccount, SocialAccountState, SocialChange, Store};

use super::*;
use crate::social_accounts;

fn picture(side: u32) -> Picture {
    Picture {
        id: PICTURES.fetch_add(1, Ordering::Relaxed),
        image: Arc::new(RgbaImage::new(side, side)),
        shown: String::new(),
    }
}

#[test]
fn a_picture_read_late_replaces_no_newer_one() {
    let ui = ProfileUi::new();
    ui.actor.set(Some("ada@a.example".into()));
    let first = ui.giving().unwrap();
    let second = ui.giving().unwrap();
    // The first, read last of the two or before the second, is dropped.
    ui.read(first, Ok(picture(4)));
    assert!(ui.picture.get().is_none() && ui.reading.get());
    let newer = picture(8);
    ui.read(second, Ok(newer.clone()));
    ui.not_taken(first, "unreadable".into());
    assert_eq!(ui.picture.get(), Some(newer));
    assert!(!ui.reading.get() && ui.error.get().is_none());
    ui.saving.set(true);
    assert!(ui.busy() && ui.giving().is_none());
    ui.saving.set(false);
    let third = ui.giving().unwrap();
    ui.close();
    ui.read(third, Ok(picture(4)));
    assert_eq!(ui.picture.get(), None);
}

#[test]
fn nothing_moves_while_save_crops() {
    let ui = ProfileUi::new();
    ui.crop.set(Some(Crop::new(400, 200)));
    ui.saving.set(true);
    let before = ui.crop.get();
    ui.drag((-10.0, 0.0), (5.0, 0.0));
    ui.zoom_to(50.0);
    assert_eq!(ui.crop.get(), before);
    assert_eq!(ui.zoom.get(), 0.0);
    ui.saving.set(false);
    ui.drag((-10.0, 0.0), (5.0, 0.0));
    assert_ne!(ui.crop.get(), before);
}

#[test]
fn a_picture_read_clears_a_paste_that_failed_meanwhile() {
    let ui = ProfileUi::new();
    ui.actor.set(Some(ADA.into()));
    let generation = ui.giving().unwrap();
    ui.error
        .set(Some("The pasted picture could not be read".into()));
    ui.read(generation, Ok(picture(4)));
    assert_eq!(ui.error.get(), None);
}

const ADA: &str = "ada@a.example";

fn store() -> (tempfile::TempDir, Store, Commands) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store
        .put_social_account(&SocialAccount {
            actor: ADA.into(),
            state: SocialAccountState::Active,
            profile: None,
            settings: None,
            key_id: None,
            added: None,
            read_guessed: Default::default(),
            keeps_read_markers: false,
        })
        .unwrap();
    let commands = Commands::new(store.clone());
    (dir, store, commands)
}

fn named(name: &str) -> ProfileChange {
    ProfileChange {
        display_name: Some(name.into()),
        ..ProfileChange::default()
    }
}

/// Queue a change of the name to `name`; its client id.
fn queue(store: &Store, commands: &Commands, name: &str) -> String {
    commands.change_social_profile(ADA, &named(name)).unwrap();
    store.social_outbox(ADA).unwrap().pop().unwrap().client_id
}

fn refuse(store: &Store, id: &str) {
    store.social_change_refused(ADA, id, "taken").unwrap();
}

fn row(commands: &Commands) -> SocialAccountRow {
    social_accounts::rows(commands).unwrap().remove(0)
}

#[test]
fn saving_gives_up_the_refused_change_the_page_showed() {
    let (_dir, store, commands) = store();
    refuse(&store, &queue(&store, &commands, "Root"));
    let ui = ProfileUi::new();
    ui.open(&row(&commands));
    ui.put(&commands, ADA, named("Ada"), None).unwrap().unwrap();
    let left = store.social_outbox(ADA).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].change, SocialChange::Profile(named("Ada")));
}

#[test]
fn saving_keeps_a_change_refused_since_the_page_was_read() {
    let (_dir, store, commands) = store();
    let id = queue(&store, &commands, "Root");
    let row = row(&commands);
    let ui = ProfileUi::new();
    // Once before the dialog opens, and once while it is open.
    refuse(&store, &id);
    ui.open(&row);
    let later = queue(&store, &commands, "Admin");
    refuse(&store, &later);
    ui.put(&commands, ADA, ProfileChange::default(), None)
        .unwrap()
        .unwrap();
    let left = store.social_outbox(ADA).unwrap();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|e| e.refused));
}
