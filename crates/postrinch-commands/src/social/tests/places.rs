//! Places and groups, read state, follows and notices, the profile, and
//! rendering a message.

use postrinch_store::{
    AvatarChange, DraftMedia, Notices, ProfileChange, SocialChange, SocialMedia,
};

use super::*;
use crate::SocialAvatar;

/// The read changes queued for the provider.
fn reads(world: &World) -> Vec<String> {
    let outbox = world.commands.social_outbox(ADA).unwrap();
    outbox
        .into_iter()
        .filter_map(|e| match e.change {
            SocialChange::Read { message } => Some(message),
            _ => None,
        })
        .collect()
}

#[test]
fn places_and_groups_are_listed_with_what_they_hold() {
    let world = world();
    world.bob(GENERAL, "m1", 1, "hi");
    let mut mention = message(ADA, GENERAL, "m2", 2, BOB, "@ada");
    mention.mentions_me = true;
    world.put(&mention);
    let general = world.commands.social_place(ADA, GENERAL).unwrap();
    assert_eq!(general.name, "general");
    assert_eq!(general.group_name.as_deref(), Some("Home group"));
    assert_eq!((general.unread, general.mentions), (2, 1));
    assert!(general.may_react);
    let places = world.commands.social_places().unwrap();
    assert_eq!(places.len(), 4);
    let groups: Vec<String> = world
        .commands
        .social_groups()
        .unwrap()
        .into_iter()
        .map(|g| g.name)
        .collect();
    assert_eq!(groups, ["Far group", "Home group", "Carl's group"]);
}

#[test]
fn reading_a_home_channel_moves_its_marker_forward_only() {
    let world = world();
    for (id, at) in [("a", 1), ("b", 2), ("c", 3)] {
        world.bob(GENERAL, id, at, id);
    }
    assert_eq!(
        world
            .commands
            .mark_social_read(ADA, GENERAL, Some("b"))
            .unwrap(),
        2
    );
    assert_eq!(world.commands.social_place(ADA, GENERAL).unwrap().unread, 1);
    assert_eq!(reads(&world), ["b"]);
    let marker = |w: &World| {
        w.store
            .social_place(ADA, GENERAL)
            .unwrap()
            .unwrap()
            .read_marker
    };
    assert_eq!(marker(&world).as_deref(), Some("b"));

    // Marking an earlier one moves nothing back.
    world
        .commands
        .mark_social_unread(ADA, GENERAL, "a")
        .unwrap();
    assert_eq!(
        world
            .commands
            .mark_social_read(ADA, GENERAL, Some("a"))
            .unwrap(),
        1
    );
    assert_eq!(marker(&world).as_deref(), Some("b"));
    assert_eq!(reads(&world), ["b"]);

    assert_eq!(
        world.commands.mark_social_read(ADA, GENERAL, None).unwrap(),
        1
    );
    assert_eq!(marker(&world).as_deref(), Some("c"));
    assert_eq!(reads(&world), ["b", "c"]);
    assert_eq!(
        world.commands.mark_social_read(ADA, GENERAL, None).unwrap(),
        0
    );
    assert!(
        refused(world.commands.mark_social_read(ADA, GENERAL, Some("z"))).contains("no message z")
    );
    assert!(refused(world.commands.mark_social_unread(ADA, GENERAL, "z")).contains("no message z"));
}

#[test]
fn of_messages_made_at_one_time_the_marker_goes_to_the_later() {
    let world = world();
    // "10" came after "9", though it is the lesser as text.
    world.bob(GENERAL, "9", 10, "nine");
    world.bob(GENERAL, "10", 10, "ten");
    let marker = |w: &World| {
        let place = w.store.social_place(ADA, GENERAL).unwrap().unwrap();
        place.read_marker
    };
    let read = |id| {
        world
            .commands
            .mark_social_read(ADA, GENERAL, Some(id))
            .unwrap()
    };
    assert_eq!(read("9"), 1);
    assert_eq!(world.commands.social_place(ADA, GENERAL).unwrap().unread, 1);
    assert_eq!(read("10"), 1);
    assert_eq!(marker(&world).as_deref(), Some("10"));
    // Reading "9" again moves nothing back.
    read("9");
    assert_eq!(marker(&world).as_deref(), Some("10"));
    assert_eq!(reads(&world), ["9", "10"]);
}

#[test]
fn reading_a_channel_elsewhere_is_kept_here_alone() {
    let world = world();
    world.bob(NEWS, "n1", 1, "news");
    assert_eq!(world.commands.mark_social_read(ADA, NEWS, None).unwrap(), 1);
    assert_eq!(world.commands.social_place(ADA, NEWS).unwrap().unread, 0);
    assert!(reads(&world).is_empty());
}

#[test]
fn reading_a_conversation_moves_homes_marker_to_a_message_home_holds() {
    let world = world();
    world.bob(DM, "d1", 1, "psst");
    // Ada's answer is held at Bob's provider, and kept under its URL
    // there: its id there may well be one home uses too (§2.2).
    let mine = format!("https://far.example/api/dms/{DM}/messages/d1");
    let mut answer = message(ADA, DM, &mine, 2, ADA, "hi");
    answer.unread = false;
    world.put(&answer);
    world.bob(DM, "d2", 3, "and you?");

    // Read up to Ada's own answer: home's marker can't name it, so it
    // names the newest message home holds before it (§7.4, §7.7).
    assert_eq!(
        world
            .commands
            .mark_social_read(ADA, DM, Some(&mine))
            .unwrap(),
        1
    );
    assert_eq!(reads(&world), ["d1"]);
    // Read to the end: Bob's newest, which home holds.
    assert_eq!(world.commands.mark_social_read(ADA, DM, None).unwrap(), 1);
    assert_eq!(reads(&world).last().map(String::as_str), Some("d2"));
    assert_eq!(world.commands.social_place(ADA, DM).unwrap().unread, 0);
}

#[test]
fn reading_a_conversation_names_nothing_home_holds_that_came_after() {
    let world = world();
    // In one second: Ada's message, held at Bob's provider, then Bob's
    // answer, held at home.
    let mine = format!("https://far.example/api/dms/{DM}/messages/m1");
    let mut sent = message(ADA, DM, &mine, 5, ADA, "hello?");
    sent.unread = false;
    world.put(&sent);
    world.bob(DM, "d1", 5, "hi");
    world
        .commands
        .mark_social_read(ADA, DM, Some(&mine))
        .unwrap();
    // Home's marker would read Bob's answer, which the person has not seen.
    assert!(reads(&world).is_empty());
    assert_eq!(world.commands.social_place(ADA, DM).unwrap().unread, 1);
}

#[test]
fn reading_only_what_the_person_sent_names_nothing_at_home() {
    let world = world();
    let mine = format!("https://far.example/api/dms/{DM}/messages/m1");
    let mut answer = message(ADA, DM, &mine, 1, ADA, "hello?");
    answer.unread = false;
    world.put(&answer);
    world
        .commands
        .mark_social_read(ADA, DM, Some(&mine))
        .unwrap();
    assert!(reads(&world).is_empty());
}

#[test]
fn a_follow_shows_at_once_and_is_queued_once() {
    let world = world();
    let followed = world.commands.follow_social_place(ADA, NEWS, true).unwrap();
    assert!(followed.place.followed);
    assert!(followed.pending.is_some());
    world.commands.follow_social_place(ADA, NEWS, true).unwrap();
    let outbox = world.commands.social_outbox(ADA).unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(
        outbox[0].change,
        SocialChange::Follow {
            group: Some(FAR.into()),
            on: true,
        }
    );
    assert!(
        !world
            .commands
            .follow_social_place(ADA, NEWS, false)
            .unwrap()
            .place
            .followed
    );
    assert!(refused(world.commands.follow_social_place(ADA, DM, false)).contains("Only channels"));
}

#[test]
fn notices_are_set_on_a_channel_or_a_group() {
    let world = world();
    let general = world
        .commands
        .set_social_place_notices(ADA, GENERAL, Some(Notices::Everything))
        .unwrap();
    assert_eq!(general.place.notices, Some(Notices::Everything));
    world
        .commands
        .set_social_place_notices(ADA, GENERAL, Some(Notices::Everything))
        .unwrap();
    assert_eq!(world.commands.social_outbox(ADA).unwrap().len(), 1);
    assert!(
        refused(world.commands.set_social_place_notices(ADA, DM, None))
            .contains("always tells you")
    );

    let group = world
        .commands
        .set_social_group_notices(ADA, FAR, Some(Notices::Nothing))
        .unwrap();
    assert_eq!(group.group.notices, Some(Notices::Nothing));
    assert!(group.pending.is_some());
    assert!(
        refused(world.commands.set_social_group_notices(
            ADA,
            "https://x.example/api/groups/q",
            None
        ))
        .contains("knows no group")
    );
}

#[test]
fn a_profile_change_shows_at_once() {
    let world = world();
    let before = world.commands.social_account(ADA).unwrap();
    assert_eq!(before.display_name.as_deref(), Some("Ada"));
    assert_eq!(before.avatar, SocialAvatar::None);
    assert!(
        refused(
            world
                .commands
                .change_social_profile(ADA, &ProfileChange::default())
        )
        .contains("Nothing to change")
    );
    let blank = ProfileChange {
        display_name: Some("  ".into()),
        ..ProfileChange::default()
    };
    assert!(refused(world.commands.change_social_profile(ADA, &blank)).contains("can't be empty"));
    let text = world.store.put_social_kept_bytes(b"text").unwrap();
    let not_picture = ProfileChange {
        avatar: Some(AvatarChange::Set {
            media: DraftMedia::Kept {
                blob: text,
                name: "a.txt".into(),
                mime: None,
            },
        }),
        ..ProfileChange::default()
    };
    assert!(
        refused(world.commands.change_social_profile(ADA, &not_picture))
            .contains("must be a picture")
    );

    let picture = world
        .commands
        .keep_social_picture(b"\x89PNG", "me.png")
        .unwrap()
        .media;
    let DraftMedia::Kept { blob, mime, .. } = &picture else {
        panic!("kept: {picture:?}");
    };
    assert_eq!(mime.as_deref(), Some("image/png"));
    assert_eq!(
        world.store.social_kept_bytes(blob).unwrap().as_deref(),
        Some(&b"\x89PNG"[..])
    );
    let change = ProfileChange {
        display_name: Some(" Ada L. ".into()),
        bio: Some("Counting".into()),
        avatar: Some(AvatarChange::Set {
            media: picture.clone(),
        }),
    };
    let after = world.commands.change_social_profile(ADA, &change).unwrap();
    assert_eq!(after.display_name.as_deref(), Some("Ada L."));
    assert_eq!(after.bio.as_deref(), Some("Counting"));
    assert_eq!(after.avatar, SocialAvatar::Pending { media: picture });
    assert!(after.pending.is_some());
    assert_eq!(world.commands.social_accounts().unwrap().len(), 2);
}

#[test]
fn a_message_renders_with_its_fetched_pictures() {
    let world = world();
    let mut message = message(ADA, GENERAL, "m1", 1, BOB, "Look ![a](attachment:p1) @carl");
    let url = "https://groups.example/media/p1.png";
    message.message["attachments"] = json!([
        { "id": "p1", "mime": "image/png", "url": url, "filename": "p1.png" }
    ]);
    world.put(&message);
    let rendered = world.commands.render_social(&message, false).unwrap();
    assert_eq!(rendered.placed, ["p1"]);
    assert!(
        rendered
            .mentions
            .contains(&"carl@groups.example".to_owned())
    );

    let blob = world.store.cache_social_media_bytes(b"\x89PNG").unwrap();
    world
        .store
        .put_social_media(&SocialMedia {
            account: ADA.into(),
            provider: "groups.example".into(),
            id: "p1".into(),
            url: url.into(),
            blob: Some(blob),
            fetched: Some(1),
            used: None,
            mime: Some("image/png".into()),
            size: Some(4),
            width: None,
            height: None,
            duration_ms: None,
            poster: None,
        })
        .unwrap();
    let rendered = world.commands.render_social(&message, false).unwrap();
    assert!(
        rendered.html.contains("data:image/png;base64,"),
        "{}",
        rendered.html
    );
}

#[test]
fn a_marker_at_a_message_not_kept_here_stays_and_the_provider_decides() {
    let world = world();
    world.bob(GENERAL, "a", 1, "a");
    // Read elsewhere, up to a message sync has not fetched yet.
    world
        .store
        .change_social_place(ADA, GENERAL, |p| p.read_marker = Some("unfetched".into()))
        .unwrap();
    assert_eq!(
        world.commands.mark_social_read(ADA, GENERAL, None).unwrap(),
        1
    );
    let place = world.store.social_place(ADA, GENERAL).unwrap().unwrap();
    assert_eq!(place.read_marker.as_deref(), Some("unfetched"));
    // Not known to be behind: the provider moves it forward only (§7.7).
    assert_eq!(reads(&world), ["a"]);
}

#[test]
fn a_refused_profile_change_is_said_but_not_shown_until_it_is_given_up() {
    let world = world();
    let (commands, store) = (&world.commands, &world.store);
    let named = |name: &str| ProfileChange {
        display_name: Some(name.into()),
        ..ProfileChange::default()
    };
    let before = commands.social_account(ADA).unwrap();
    let refuse = |name: &str| {
        commands.change_social_profile(ADA, &named(name)).unwrap();
        let entry = store.social_outbox(ADA).unwrap().pop().unwrap();
        store
            .social_change_refused(ADA, &entry.client_id, "that name is taken")
            .unwrap();
        commands.social_account(ADA).unwrap()
    };
    let after = refuse("Root");
    assert_eq!(after.display_name, before.display_name);
    assert!(after.pending.is_some());

    let saved = commands
        .change_social_profile(ADA, &named("Ada L."))
        .unwrap();
    assert_eq!(saved.display_name.as_deref(), Some("Ada L."));

    // Given up, what is queued after it stays.
    let refused = after.pending.expect("the refused change");
    assert!(refused.refused);
    assert!(
        commands
            .give_up_social_change(ADA, &refused.client_id)
            .unwrap()
    );
    let queued = store.social_outbox(ADA).unwrap();
    assert_eq!(queued.len(), 1);
    assert!(!queued[0].refused);
}

#[test]
fn a_name_with_a_control_character_is_refused_before_it_is_queued() {
    let world = world();
    // C0, DEL and C1 controls inside a name, as providers refuse them
    // (§5.1.1); bidirectional marks are not controls.
    for name in [
        "Ada\nL.",
        "Ada\tL.",
        "Ada\u{7F}",
        "Ada\u{85}L.",
        "Ada\u{9F}",
    ] {
        let named = ProfileChange {
            display_name: Some(name.into()),
            ..ProfileChange::default()
        };
        let said = refused(world.commands.change_social_profile(ADA, &named));
        assert!(said.contains("control character"), "{name:?}: {said}");
    }
    let isolated = ProfileChange {
        display_name: Some("\u{85}\u{2067}Ada\u{2069}\n".into()),
        ..ProfileChange::default()
    };
    let saved = world
        .commands
        .change_social_profile(ADA, &isolated)
        .unwrap();
    assert_eq!(saved.display_name.as_deref(), Some("\u{2067}Ada\u{2069}"));
    assert_eq!(world.store.social_outbox(ADA).unwrap().len(), 1);
}

/// A conversation whose record did not read, repaired with nothing of it
/// read: reading it here tells home, as for any place nothing of which
/// was read.
#[test]
fn reading_a_repaired_conversation_moves_homes_marker() {
    let world = world();
    world.bob(DM, "d1", 1, "hi");
    world.store.spoil_social_place(ADA, DM);
    world
        .store
        .keep_or_repair_social_place(conversation(ADA, DM), |kept, _| kept)
        .unwrap();
    assert_eq!(world.commands.mark_social_read(ADA, DM, None).unwrap(), 1);
    assert_eq!(reads(&world), ["d1"]);
}
