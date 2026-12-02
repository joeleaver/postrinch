//! Private conversations as Messages lists them.

use super::*;

/// The place ids listed, in order.
fn listed(commands: &Commands) -> Vec<String> {
    let list = commands.social_conversations().unwrap();
    list.into_iter().map(|c| c.place.place.id).collect()
}

fn last(world: &World) -> crate::SocialLast {
    let list = world.commands.social_conversations().unwrap();
    let dm = list.into_iter().find(|c| c.place.place.id == DM).unwrap();
    dm.last.expect("something was said")
}

#[test]
fn the_one_something_was_last_said_in_comes_first() {
    let world = world();
    world
        .store
        .put_social_place(&conversation(ADA, "dm_zoe"))
        .unwrap();
    world
        .store
        .put_social_place(&conversation(ADA, "dm_new"))
        .unwrap();
    world.bob(DM, "m1", 10, "hi");
    world.bob("dm_zoe", "m2", 20, "hello");
    // Channels are none, however new.
    world.bob(GENERAL, "m3", 30, "news");
    assert_eq!(listed(&world.commands), ["dm_zoe", DM, "dm_new"]);
    world.bob(DM, "m4", 40, "hi again");
    assert_eq!(listed(&world.commands), [DM, "dm_zoe", "dm_new"]);

    let list = world.commands.social_conversations().unwrap();
    assert_eq!(
        (list[0].place.name.as_str(), list[0].place.unread),
        (BOB, 2)
    );
    assert_eq!(list[2].last, None);
}

#[test]
fn it_shows_the_last_thing_said_replies_and_own_among_them() {
    let world = world();
    world.bob(DM, "m1", 10, "first");
    assert_eq!(
        (last(&world).text.as_str(), last(&world).mine),
        ("first", false)
    );
    let mut reply = message(ADA, DM, "m2", 20, ADA, "an answer");
    reply.parent = Some("m1".into());
    world.put(&reply);
    let said = last(&world);
    assert_eq!(
        (said.text.as_str(), said.mine, said.at),
        ("an answer", true, 20)
    );
}

#[test]
fn what_is_still_being_sent_counts() {
    let world = world();
    world.bob(DM, "m1", 10, "first");
    let draft = world.draft(DM, None, ContentKind::Chat, "on its way");
    world.commands.send_social(&draft).unwrap();
    let said = last(&world);
    assert_eq!((said.text.as_str(), said.mine), ("on its way", true));
}

#[test]
fn a_deleted_message_says_nothing_and_files_are_counted() {
    let world = world();
    let mut files = message(ADA, DM, "m1", 10, BOB, "");
    files.message["attachments"] = json!([{ "id": "a" }, { "id": "b" }]);
    world.put(&files);
    assert_eq!((last(&world).text.as_str(), last(&world).files), ("", 2));
    files.deleted = true;
    world.put(&files);
    let said = last(&world);
    assert!(said.deleted && said.text.is_empty() && said.files == 0);
}

#[test]
fn an_agent_sees_those_of_its_accounts_alone() {
    let world = world();
    world
        .store
        .put_social_place(&conversation(CARL, "dm_carl"))
        .unwrap();
    assert_eq!(listed(&world.commands).len(), 2);
    let agent = world.commands.limited(&[], &[CARL]);
    assert_eq!(listed(&agent), ["dm_carl"]);
}
