//! Which box plays, and what an earlier attempt finds out late.

use serde_json::json;

use super::*;
use crate::social_media::media_of;
use crate::social_test_world::{GENERAL, message};

fn spot(key: &str, in_thread: bool) -> Spot {
    Spot {
        key: key.into(),
        place: GENERAL.into(),
        message: "m1".into(),
        in_thread,
    }
}

/// How the video at `spot` stands, if it is the one playing.
fn stage(video: VideoUi, spot: &Spot) -> Option<Stage> {
    video.at(spot).map(|p| p.stage)
}

/// `video` playing at `spot`, as attempt `attempt`.
fn playing(video: VideoUi, spot: Spot, attempt: u64) {
    video.playing.set(Some(Playing {
        spot,
        attempt,
        stage: Stage::Playing("/cache/talk.mp4".into()),
    }));
}

#[test]
fn only_the_box_clicked_plays_though_its_message_shows_twice() {
    let video = VideoUi::new();
    let (stream, thread) = (spot("a|v1", false), spot("a|v1", true));
    playing(video, stream.clone(), 1);
    assert!(stage(video, &stream).is_some());
    assert_eq!(stage(video, &thread), None);
    assert_eq!(video.attempt(&thread), None);

    // The thread's panel closes: the stream's video plays on.
    video.drawn(stream.clone());
    video.drawn(thread.clone());
    assert!(video.forget(&thread));
    video.settle(&thread);
    assert_eq!(video.attempt(&stream), Some(1));
    // The stream's box goes, and none takes its place: it stops.
    assert!(video.forget(&stream));
    video.settle(&stream);
    assert_eq!(video.playing.get(), None);
}

#[test]
fn a_box_drawn_again_keeps_its_video_playing_where_it_was() {
    let video = VideoUi::new();
    let here = spot("a|v2", false);
    playing(video, here.clone(), 7);
    video.heard(7)(Resume {
        at: 12.5,
        paused: true,
    });
    // A reaction draws the message again: the new box comes before or
    // after the old one goes.
    video.drawn(here.clone());
    video.drawn(here.clone());
    assert!(!video.forget(&here));
    video.settle(&here);
    assert_eq!(video.attempt(&here), Some(7));
    assert!(video.forget(&here));
    video.drawn(here.clone());
    video.settle(&here);
    assert_eq!(video.attempt(&here), Some(7));
    assert_eq!(
        video.resume(7),
        Some(Resume {
            at: 12.5,
            paused: true
        })
    );
    // Another attempt starts afresh, and hears nothing of the old one.
    assert_eq!(video.resume(8), None);
    video.heard(6)(Resume {
        at: 1.0,
        paused: false,
    });
    assert_eq!(video.resume(7).map(|r| r.at), Some(12.5));
    assert!(video.forget(&here));
}

#[test]
fn what_an_earlier_attempt_finds_out_late_is_not_said_of_the_current_one() {
    let video = VideoUi::new();
    let here = spot("a|v3", false);
    playing(video, here.clone(), 3);
    video.set(2, Stage::Not("It could not be downloaded.".into()));
    assert_eq!(
        stage(video, &here),
        Some(Stage::Playing("/cache/talk.mp4".into()))
    );
    video.set(3, Stage::Not("unrecognized file format".into()));
    assert_eq!(
        stage(video, &here),
        Some(Stage::Not("unrecognized file format".into()))
    );
}

/// The video `file` of message `id`, as its box has it.
fn video_in(id: &str, file: &serde_json::Value) -> Media {
    let mut message = message(GENERAL, id, "bob@a.example", 1_700_000_000_000);
    message.message["attachments"] = json!([file]);
    let item = postrinch_commands::SocialItem {
        message,
        posted: true,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    };
    media_of(&item).remove(0)
}

#[test]
fn one_file_in_two_messages_plays_in_the_box_clicked_alone() {
    let file = json!({ "id": "att_1", "mime": "video/mp4", "url": "https://cdn.example/att_1",
                       "size": 1024, "filename": "talk.mp4", "hash": "sha256:abc" });
    // Its hash says it is the same file in both.
    let (first, second) = (video_in("m1", &file), video_in("m2", &file));
    assert_eq!(first.key, second.key, "the same file");
    let (clicked, other) = (
        Spot::of(&first, false).unwrap(),
        Spot::of(&second, false).unwrap(),
    );
    assert_ne!(clicked, other);
    let video = VideoUi::new();
    playing(video, clicked.clone(), 1);
    assert!(stage(video, &clicked).is_some());
    assert_eq!(stage(video, &other), None);
}

#[test]
fn two_windows_keep_their_boxes_and_places_apart() {
    let (one, two) = (VideoUi::new(), VideoUi::new());
    let here = spot("a|v4", false);
    // The same box is drawn in each; each plays it, as attempt 1.
    one.drawn(here.clone());
    two.drawn(here.clone());
    playing(one, here.clone(), 1);
    playing(two, here.clone(), 1);
    one.heard(1)(Resume {
        at: 4.0,
        paused: false,
    });
    assert_eq!(two.resume(1), None, "where the first window's player was");
    // The second window's box goes: the first's does not keep it playing.
    assert!(two.forget(&here));
    two.settle(&here);
    assert_eq!(two.playing.get(), None);
    assert_eq!(one.attempt(&here), Some(1));
}
