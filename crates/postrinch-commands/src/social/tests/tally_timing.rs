//! How long a view's tally, the notices, reading a place's newest unread
//! message (to read it all) and a conversation's last message take, over
//! many places of many unread messages: `cargo test --release -p
//! postrinch-commands social_tally_time -- --ignored --nocapture`, with
//! `TMPDIR` on a tmpfs
//! (`/dev/shm/...`) so that building the store's thousands of messages is
//! not waiting on the disk. Not run by default: a time is a measure to
//! read, not a check to pass on a shared runner.

use std::time::{Duration, Instant};

use postrinch_store::SocialView;

use super::*;
use crate::{ALL_CHANNELS, DRAFTS, HOME, MENTIONS, MESSAGES};

/// A world of `places` channels of Ada's home group and as many private
/// conversations, each with `unread` unread messages from Bob, a reply
/// of Ada's to every tenth (read, being hers), a mention in every
/// twentieth, a memo in every fifth.
fn busy(places: usize, unread: usize) -> World {
    let world = world();
    for p in 0..places {
        let id = format!("{GENERAL}-{p}");
        world
            .store
            .put_social_place(&channel(ADA, &id, GROUP, &format!("c{p}"), true))
            .unwrap();
        world
            .store
            .put_social_place(&conversation(ADA, &format!("dm{p}")))
            .unwrap();
    }
    for p in 0..places {
        for place in [format!("{GENERAL}-{p}"), format!("dm{p}")] {
            for at in 0..unread {
                let mut m = message(ADA, &place, &format!("m{at}"), at as i64, BOB, "hello");
                m.mentions_me = at % 20 == 0;
                if at % 5 == 0 {
                    m.kind = "memo".into();
                }
                world.put(&m);
                if at % 10 == 0 {
                    let mut reply =
                        message(ADA, &place, &format!("r{at}"), at as i64, ADA, "hi there");
                    reply.parent = Some(m.id.clone());
                    world.put(&reply);
                }
            }
        }
    }
    world
}

/// A view of Ada's of every channel, showing what Bob wrote with "hello",
/// of every kind: a filter that reads what messages say.
fn searched_view(world: &World, places: usize) -> String {
    let mut view = blank_view(world);
    view.places = (0..places)
        .map(|p| postrinch_store::PlaceRef {
            account: ADA.into(),
            id: format!("{GENERAL}-{p}"),
        })
        .collect();
    view.filters.search = "from:bob hello".into();
    view.filters.kinds = Vec::new();
    world.commands.save_social_view(&view).unwrap().id
}

/// A blank view of Ada's, to fill in.
fn blank_view(world: &World) -> SocialView {
    let mut view = world.commands.social_view(HOME).unwrap().view;
    view.id = String::new();
    view.name = "Bob says hello".into();
    view
}

/// The tallies of `views`, as the sidebar reads every view's on each load.
fn tallies(world: &World, views: &[&str]) -> Duration {
    let started = Instant::now();
    for id in views {
        world.commands.social_view_tally(id).unwrap();
    }
    started.elapsed()
}

/// The tallies of `views`, first and then on average again.
fn timed_tallies(what: &str, which: &str, world: &World, views: &[&str]) {
    // The first after the store opens reads each place's timeline.
    println!("{what}: {which}, first: {:?}", tallies(world, views));
    let runs = 5;
    let took: Duration = (0..runs).map(|_| tallies(world, views)).sum();
    println!("{what}: {which}, again: {:?} each", took / runs);
}

#[test]
#[ignore = "a measure, run by hand in a release build"]
fn social_tally_time() {
    for (places, unread) in [(10usize, 200usize), (50, 200)] {
        let world = busy(places, unread);
        let own = searched_view(&world, places);
        let total = 2 * places * unread;
        let what = format!("{} places, {total} unread", 2 * places);
        let built_in = [HOME, MENTIONS, MESSAGES, DRAFTS, ALL_CHANNELS];
        timed_tallies(&what, "built-in views' tallies", &world, &built_in);
        timed_tallies(&what, "a tally by words", &world, &[&own]);

        let started = Instant::now();
        let conversations = world.commands.social_conversations().unwrap();
        assert_eq!(conversations.len(), places + 1);
        println!(
            "{what}: conversations' last messages: {:?}",
            started.elapsed()
        );

        let started = Instant::now();
        world.commands.social_notices(0, 10).unwrap();
        println!("{what}: notices: {:?}", started.elapsed());

        // Reading each place all, as "read all" does: its newest unread.
        let started = Instant::now();
        for p in 0..places {
            for place in [format!("{GENERAL}-{p}"), format!("dm{p}")] {
                let marked = world.commands.mark_social_read(ADA, &place, None).unwrap();
                assert_eq!(marked, unread);
            }
        }
        println!("{what}: read all, each place: {:?}", started.elapsed());
    }
}
