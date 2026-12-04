//! A video's box as the window draws it, again and away.

use std::time::Duration;

use rinch::testing::TestApp;
use serde_json::json;

use super::*;
use crate::social_media::media_of;
use crate::social_test_world::{GENERAL, message};
use crate::social_video::Playing;

#[test]
fn a_length_reads_as_a_player_shows_it() {
    assert_eq!(length_text(0), "0:00");
    assert_eq!(length_text(102_400), "1:42");
    assert_eq!(length_text(3_723_000), "1:02:03");
}

/// A player is made for the attempt playing, whichever number it has.
#[test]
fn a_player_is_of_the_attempt_playing() {
    let spot = Spot {
        key: "a|v1".into(),
        place: GENERAL.into(),
        message: "m1".into(),
        in_thread: false,
    };
    let at = |attempt, stage| {
        Some(Playing {
            spot: spot.clone(),
            attempt,
            stage,
        })
    };
    let file = || Stage::Playing("/cache/talk.mp4".into());
    assert_eq!(
        playing_file(at(0, file())),
        Some((0, "/cache/talk.mp4".into()))
    );
    assert_eq!(
        playing_file(at(9, file())),
        Some((9, "/cache/talk.mp4".into()))
    );
    assert_eq!(playing_file(at(9, Stage::Downloading(0))), None);
    assert_eq!(playing_file(None), None);
}

/// A video message, as a stream has it.
fn video() -> Media {
    let mut message = message(GENERAL, "m1", "bob@a.example", 1_700_000_000_000);
    message.message["attachments"] = json!([{ "id": "att_1", "mime": "video/mp4",
        "url": "https://cdn.example/att_1", "size": 1024, "filename": "talk.mp4" }]);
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

/// Through the window: a box drawn again in its place keeps its video
/// playing; a box gone with none in its place stops it, once the moment
/// it went in is over: the timer `gone` sets, fired by the window's loop.
#[test]
fn a_box_drawn_again_plays_on_and_one_gone_stops_its_video() {
    let state = State::new();
    let media = video();
    let spot = Spot::of(&media, false).unwrap();
    // Which draw of the box shows: a new key draws it afresh.
    let drawn: Signal<Vec<u32>> = Signal::new(vec![1]);
    let (boxed, at) = (media.clone(), spot.clone());
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div {
                for n in drawn.get() {
                    div { key: n.to_string(), {video_box(__scope, state, boxed.clone(), at.clone())} }
                }
            }
        }
    })
    .size(600, 400)
    .mount();
    let video = state.social.video;
    video.playing.set(Some(Playing {
        spot: spot.clone(),
        attempt: 1,
        stage: Stage::Downloading(0),
    }));
    app.settle();
    assert!(app.query(".spic-up").is_some(), "the box says it downloads");

    // Its message changed: the box is drawn again, the old one goes.
    drawn.set(vec![2]);
    app.settle();
    app.advance_time(Duration::from_millis(10));
    assert_eq!(video.attempt(&spot), Some(1), "it plays on");
    assert_eq!(app.query_all(".svid").len(), 1);

    // Its message goes out of the window: once the moment the box went in
    // is over (a turn of the loop), the video stops.
    drawn.set(Vec::new());
    assert_eq!(video.attempt(&spot), Some(1), "not within the moment");
    app.settle();
    assert!(app.query(".svid").is_none());
    assert_eq!(video.playing.get(), None, "it stops");
}
