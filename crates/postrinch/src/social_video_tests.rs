//! Which box plays, and what an earlier attempt finds out late.

use super::*;

fn spot(key: &str, in_thread: bool) -> Spot {
    Spot {
        key: key.into(),
        in_thread,
    }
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
    assert!(video.stage(&stream).is_some());
    assert_eq!(video.stage(&thread), None);
    assert_eq!(video.attempt(&thread), None);

    // The thread's panel closes: the stream's video plays on.
    video.drawn(stream.clone());
    video.drawn(thread.clone());
    assert!(forget(&thread));
    video.settle(&thread);
    assert_eq!(video.attempt(&stream), Some(1));
    // The stream's box goes, and none takes its place: it stops.
    assert!(forget(&stream));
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
    assert!(!forget(&here));
    video.settle(&here);
    assert_eq!(video.attempt(&here), Some(7));
    assert!(forget(&here));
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
    assert!(forget(&here));
}

#[test]
fn what_an_earlier_attempt_finds_out_late_is_not_said_of_the_current_one() {
    let video = VideoUi::new();
    let here = spot("a|v3", false);
    playing(video, here.clone(), 3);
    video.set(2, Stage::Not("It could not be downloaded.".into()));
    assert_eq!(
        video.stage(&here),
        Some(Stage::Playing("/cache/talk.mp4".into()))
    );
    video.set(3, Stage::Not("unrecognized file format".into()));
    assert_eq!(
        video.stage(&here),
        Some(Stage::Not("unrecognized file format".into()))
    );
}
