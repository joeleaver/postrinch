use postrinch_store::DraftMedia;

use super::*;
use crate::social_media::draft;
use crate::ui::social_test_window::Window;

const ADA: &str = "ada@a.example";
const BEA: &str = "bea@b.example";

fn file(account: &str, name: &str) -> Media {
    let media = DraftMedia::File {
        path: PathBuf::from("/home/me").join(name),
        mime: Some("image/png".into()),
    };
    draft(account, "c1", &media).unwrap()
}

/// The file `media` set out with `to` waiting for it, as a click asks.
fn set_out(state: State, media: &Media, to: To) -> u64 {
    let attempt = state
        .error
        .start(to.action(), Object::new(media.key.clone()));
    state.social.files.set_out(&media.key, Job { to, attempt })
}

fn waiting(files: FilesUi, key: &str) -> Vec<To> {
    files.loads.with(|l| {
        let load = l.by_key.get(key);
        load.map(|load| load.jobs.iter().map(|job| job.to.clone()).collect())
            .unwrap_or_default()
    })
}

#[test]
fn what_is_asked_of_a_file_on_its_way_waits_for_it() {
    let w = Window::open(Vec::new());
    let (state, files) = (w.state, w.state.social.files);
    let media = file(ADA, "stage.png");
    let id = set_out(state, &media, To::Copy);
    let saved = To::Save(PathBuf::from("/home/me/saved.png"));
    // Save… while Copy reads it, and Copy asked again.
    state.get_social_file(&media, saved.clone());
    state.get_social_file(&media, To::Copy);
    assert_eq!(waiting(files, &media.key), [To::Copy, saved]);

    // Both hear how it went.
    state.got_social_file(media.clone(), id, Ok(Err(Trouble::Gone)));
    assert!(waiting(files, &media.key).is_empty());
    let stands = files.states.with(|s| s.get(&media.key).cloned());
    assert_eq!(stands, Some(FileState::Not(Trouble::Gone)));
}

#[test]
fn a_removed_accounts_files_are_forgotten() {
    let w = Window::open(Vec::new());
    let (state, files) = (w.state, w.state.social.files);
    let (ada, gone, bea) = (file(ADA, "a.png"), file(ADA, "b.png"), file(BEA, "c.png"));
    let id = set_out(state, &ada, To::Open);
    files.set(&gone.key, Some(FileState::Not(Trouble::Gone)));
    files.set(&bea.key, Some(FileState::Not(Trouble::Failed)));

    files.forget("Ada@A.example");
    let left: Vec<String> = files.states.with(|s| s.keys().cloned().collect());
    assert_eq!(left, [bea.key.as_str()]);
    assert!(waiting(files, &ada.key).is_empty());
    // What was on its way, coming after, stands for nothing.
    state.got_social_file(ada.clone(), id, Ok(Err(Trouble::Failed)));
    assert_eq!(files.states.with(|s| s.get(&ada.key).cloned()), None);
}
