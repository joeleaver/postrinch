use super::*;

const BOB: &str = "Bob@far.example";

fn key() -> String {
    social_account_key(BOB)
}

fn stands(faces: FacesUi) -> Option<Face> {
    faces.faces.with(|f| f.get(&key()).cloned())
}

fn picture(name: &str) -> Picture {
    let src = register_rgba(name, 2, 2, vec![255u8; 16]).unwrap();
    Picture {
        src,
        name: name.into(),
    }
}

/// A picture registered as `name`, shown as `user`'s face: its source.
pub(crate) fn shown(faces: FacesUi, user: &str, name: &str) -> String {
    let picture = picture(name);
    let src = picture.src.clone();
    let now = Stands::Read(Instant::now());
    faces.set(&social_account_key(user), Some(picture), now);
    src
}

#[test]
fn a_face_is_shown_by_any_spelling_of_its_person() {
    let faces = FacesUi::new();
    assert_eq!(faces.src(BOB), None);
    let src = shown(faces, "bob@FAR.example", "face-test-spelling");
    assert_eq!(faces.src(BOB), Some(src));
}

#[test]
fn a_face_is_read_again_only_once_it_is_stale() {
    let faces = FacesUi::new();
    // No engine in a test: what is asked for is not left on its way.
    faces.want(BOB);
    assert_eq!(stands(faces), None);

    let fresh = [
        Stands::Reading(7),
        Stands::Read(Instant::now()),
        Stands::Failed(Instant::now()),
    ];
    for stands_now in fresh {
        faces.set(&key(), None, stands_now);
        faces.want(BOB);
        assert_eq!(stands(faces).map(|f| f.stands), Some(stands_now));
    }
    for stale in [
        Stands::Read(Instant::now() - FRESH),
        Stands::Failed(Instant::now() - AGAIN),
    ] {
        faces.set(&key(), None, stale);
        faces.want(BOB);
        assert_eq!(stands(faces), None, "asked for again: {stale:?}");
    }
}

#[test]
fn a_face_read_again_keeps_its_picture_until_the_new_one_is_here() {
    let faces = FacesUi::new();
    let old = picture("face-test-old");
    faces.set(&key(), Some(old.clone()), Stands::Reading(3));

    // A read no longer asked for: what it brought is let go of.
    faces.answered(key(), 2, Ok(Some(picture("face-test-late"))));
    assert_eq!(faces.src(BOB), Some(old.src.clone()));
    assert!(!unregister_rgba("face-test-late"));

    // It failed: the old one stays.
    faces.answered(key(), 3, Err("unreachable".into()));
    let face = stands(faces).unwrap();
    assert_eq!(face.picture, Some(old.clone()));
    assert!(matches!(face.stands, Stands::Failed(_)));

    // A new one: it takes the old one's place, and the old one goes.
    faces.set(&key(), Some(old), Stands::Reading(4));
    let new = picture("face-test-new");
    faces.answered(key(), 4, Ok(Some(new.clone())));
    assert_eq!(faces.src(BOB), Some(new.src.clone()));
    assert!(!unregister_rgba("face-test-old"));

    // None any more: the letter again.
    faces.set(&key(), Some(new), Stands::Reading(5));
    faces.answered(key(), 5, Ok(None));
    assert_eq!(faces.src(BOB), None);
    assert!(!unregister_rgba("face-test-new"));
}

#[test]
fn a_face_forgotten_lets_its_picture_go() {
    let faces = FacesUi::new();
    shown(faces, BOB, "face-test-forgotten");
    faces.forget(BOB);
    assert_eq!(stands(faces), None);
    assert!(!unregister_rgba("face-test-forgotten"));
}
