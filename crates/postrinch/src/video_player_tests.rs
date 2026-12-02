//! The library this build carries, unpacked as the app unpacks it, plays a
//! clip through the player the app makes. It needs a build made with
//! `LIBMPV_BUNDLE_DIR` and a clip in `POSTRINCH_TEST_CLIP`
//! (tools/libmpv/test/clips.sh makes them); CI's video job gives both and
//! sets `POSTRINCH_REQUIRE_VIDEO`, so that there it cannot pass by skipping.
//! A single test, because a library once loaded stays for the process.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use rinch::video::{PlaybackState, poll_active_players, try_use_video_player_with};

use super::{load, options};

/// The clip to play, or why this test has nothing to do.
fn given() -> Result<(libmpv_bundle::Bundle, PathBuf), &'static str> {
    let bundle = libmpv_bundle::bundled().ok_or("this build carries no libmpv")?;
    let clip = std::env::var_os("POSTRINCH_TEST_CLIP").ok_or("POSTRINCH_TEST_CLIP is not set")?;
    Ok((bundle, PathBuf::from(clip)))
}

/// Poll the player until `done` says so, for up to ten seconds; the state
/// it ended in.
fn until(
    player: &rinch::video::VideoPlayer,
    done: impl Fn(&rinch::video::VideoPlayer) -> bool,
) -> PlaybackState {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) && !done(player) {
        if let PlaybackState::Error(_) = player.state.get() {
            break;
        }
        poll_active_players();
        std::thread::sleep(Duration::from_millis(4));
    }
    player.state.get()
}

#[test]
fn the_carried_library_unpacks_and_plays_a_clip() {
    let (bundle, clip) = match given() {
        Ok(given) => given,
        Err(why) => {
            let required = std::env::var_os("POSTRINCH_REQUIRE_VIDEO").is_some();
            assert!(!required, "POSTRINCH_REQUIRE_VIDEO is set, but {why}");
            eprintln!("SKIPPED: {why}");
            return;
        }
    };
    let root = tempfile::tempdir().unwrap();
    // Under a canonical folder, as an installed copy's is (`\\?\C:\…` on
    // Windows: postrinch-update's `managed_dir`).
    let root = std::fs::canonicalize(root.path()).unwrap();
    let unpacked = bundle.unpack(&root).unwrap();
    load(unpacked.library()).unwrap();

    // By its absolute path, as the app gives it (never `\\?\` on Windows).
    assert!(clip.is_absolute() && clip.is_file(), "{}", clip.display());
    let player = try_use_video_player_with(clip.to_str().unwrap(), &options()).unwrap();
    player.set_volume(0.0);
    let state = until(&player, |p| p.position.get() > 0.2);
    assert_eq!(state, PlaybackState::Playing);
    assert!(player.duration.get() > 0.5, "{}", player.duration.get());

    player.pause();
    let state = until(&player, |p| p.state.get() == PlaybackState::Paused);
    assert_eq!(state, PlaybackState::Paused);
    // A seek while paused gets to the picture there (rinch#3133): `seeking`
    // stays true until it does, and then the position is the one libmpv
    // says it landed on, not only the one asked for.
    let at = player.position.get();
    player.seek(at + 0.3);
    assert!(player.seeking.get());
    until(&player, |p| !p.seeking.get());
    assert!(!player.seeking.get(), "the seek while paused never landed");
    assert_eq!(player.state.get(), PlaybackState::Paused);
    assert!(
        player.position.get() > at + 0.25,
        "{at} → {}",
        player.position.get()
    );

    player.play();
    let state = until(&player, |p| p.state.get() == PlaybackState::Ended);
    assert_eq!(state, PlaybackState::Ended);
    player.cleanup();
}
