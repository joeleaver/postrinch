//! Giving up what a provider refused: a post goes, and an edit or a delete
//! leaves the message as it was.

use postrinch_store::SocialContent;

use super::*;

fn refuse_last(world: &World) -> String {
    let id = world.store.social_outbox(ADA).unwrap().pop().unwrap();
    world
        .store
        .social_change_refused(ADA, &id.client_id, "too long")
        .unwrap();
    id.client_id
}

#[test]
fn a_refused_post_given_up_disappears() {
    let world = world();
    let draft = world.draft(GENERAL, None, ContentKind::Chat, "hi");
    world.commands.send_social(&draft).unwrap();
    let id = refuse_last(&world);
    let page = || {
        world
            .commands
            .social_place_page(ADA, GENERAL, None, 10)
            .unwrap()
            .items
    };
    assert!(page()[0].pending.as_ref().unwrap().refused);
    assert!(world.commands.give_up_social_change(ADA, &id).unwrap());
    assert!(page().is_empty());
}

#[test]
fn a_refused_edit_or_delete_given_up_leaves_the_message_as_it_was() {
    let world = world();
    let mut mine = message(ADA, GENERAL, "mine", 1, ADA, "first");
    mine.unread = false;
    world.put(&mine);
    let shown = || {
        world
            .commands
            .social_place_page(ADA, GENERAL, None, 10)
            .unwrap()
            .items
            .remove(0)
    };
    let content = SocialContent {
        body: "second".into(),
        title: None,
        tags: Vec::new(),
        cover: None,
        attachments: Vec::new(),
    };
    world
        .commands
        .edit_social_message(ADA, GENERAL, "mine", &content)
        .unwrap();
    let edit = refuse_last(&world);
    assert_eq!(shown().pending.unwrap().client_id, edit);
    assert!(world.commands.give_up_social_change(ADA, &edit).unwrap());
    assert_eq!(shown().message, mine);

    world
        .commands
        .delete_social_message(ADA, GENERAL, "mine")
        .unwrap();
    let delete = refuse_last(&world);
    assert!(shown().message.deleted);
    assert!(world.commands.give_up_social_change(ADA, &delete).unwrap());
    let back = shown();
    assert_eq!(back.message, mine);
    assert_eq!(back.pending, None);
}
