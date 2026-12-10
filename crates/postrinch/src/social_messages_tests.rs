use postrinch_store::{PlaceCursors, SocialPlace};

use super::*;
use crate::social_people::{Known, key, name_of};

pub const ADA: &str = "ada@groups.example";
pub const BOB: &str = "bob@far.example";

pub fn last(text: &str, mine: bool) -> SocialLast {
    SocialLast {
        text: text.into(),
        mine,
        at: 1,
        deleted: false,
        files: 0,
    }
}

pub fn with(id: &str, who: &str) -> SocialConversation {
    let place = SocialPlace {
        account: ADA.into(),
        id: id.into(),
        kind: PlaceKind::Conversation,
        group: None,
        followed: true,
        last_activity: None,
        object: serde_json::json!({}),
        cursors: PlaceCursors::default(),
        read_marker: None,
        notices: None,
        muted: false,
    };
    SocialConversation {
        place: SocialPlaceInfo {
            place,
            name: who.into(),
            group_name: None,
            unread: 0,
            mentions: 0,
            may_post: Vec::new(),
            may_reply: Vec::new(),
            may_reply_to: None,
            may_react: true,
            may_moderate: false,
            call_powers: postrinch_commands::CallPowers::default(),
            group_owner: None,
            pending: None,
        },
        last: None,
    }
}

#[test]
fn the_last_line_says_whose_it_is_and_what_is_not_text() {
    assert_eq!(last_line(None), "");
    assert_eq!(last_line(Some(&last("hi", false))), "hi");
    assert_eq!(last_line(Some(&last("hi", true))), "You: hi");
    let files = |n| SocialLast {
        files: n,
        ..last("", true)
    };
    assert_eq!(last_line(Some(&files(1))), "You: 1 file");
    assert_eq!(last_line(Some(&files(3))), "You: 3 files");
    let gone = SocialLast {
        deleted: true,
        ..last("", false)
    };
    assert_eq!(last_line(Some(&gone)), "Deleted message");
}

#[test]
fn presence_that_is_not_known_shows_nothing() {
    assert_eq!(presence_word(None), "");
    assert_eq!(presence_class(None), "sdm-dot none");
    assert_eq!(presence_class(Some(Availability::Offline)), "sdm-dot none");
    assert_eq!(presence_class(Some(Availability::Away)), "sdm-dot away");
}

#[test]
fn a_person_is_called_by_their_profile_or_else_their_handle() {
    let mut people = crate::social_people::People::new();
    assert_eq!(name_of(&people, ADA, BOB), "bob");
    let known = Known {
        name: Some("Bob Tanaka".into()),
        bio: None,
        presence: None,
    };
    people.insert(key("Ada@Groups.example", BOB), known);
    assert_eq!(name_of(&people, ADA, BOB), "Bob Tanaka");
    // Another account sees for itself.
    assert_eq!(name_of(&people, "ada@far.example", BOB), "bob");
}

/// Messages open on Bob's and Zoe's conversations, Bob's the newest.
pub fn messages() -> State {
    let world = crate::social_test_world::world();
    let state = State::new();
    let (bob, zoe) = (with("dm_bob", BOB), with("dm_zoe", "zoe@far.example"));
    state
        .social
        .views
        .set(world.commands.social_views().unwrap());
    state.social.open.set(MESSAGES.into());
    let places = vec![zoe.place.clone(), bob.place.clone()];
    state.social.places.set((MESSAGES.into(), places));
    state.social.conversations.set(Some(vec![bob, zoe]));
    state
}

fn shown(state: State) -> Option<String> {
    state.open_conversation().map(|p| p.place.id)
}

#[test]
fn it_opens_at_the_newest_and_stays_there() {
    let state = messages();
    state.keep_conversation();
    assert_eq!(shown(state).as_deref(), Some("dm_bob"));
    // Zoe writes: she comes first, and what is open stays open.
    state
        .social
        .conversations
        .update(|list| list.as_mut().unwrap().reverse());
    assert_eq!(shown(state).as_deref(), Some("dm_bob"));
}

#[test]
fn a_conversation_chosen_before_is_kept() {
    let state = messages();
    let zoe = place_ref(&with("dm_zoe", "zoe@far.example").place);
    state.social.tab.set(Some(zoe));
    state.keep_conversation();
    assert_eq!(shown(state).as_deref(), Some("dm_zoe"));
}

#[test]
fn when_the_one_shown_is_gone_another_is() {
    let state = messages();
    state.keep_conversation();
    let zoe = with("dm_zoe", "zoe@far.example");
    state
        .social
        .places
        .set((MESSAGES.into(), vec![zoe.place.clone()]));
    state.social.conversations.set(Some(vec![zoe]));
    assert_eq!(shown(state).as_deref(), Some("dm_zoe"));
}

#[test]
fn one_chosen_before_it_is_listed_is_waited_for() {
    let state = messages();
    state.keep_conversation();
    let zoe = with("dm_zoe", "zoe@far.example");
    let bob = with("dm_bob", BOB);
    // Zoe is new: what is listed does not have her yet.
    state
        .social
        .places
        .set((MESSAGES.into(), vec![bob.place.clone()]));
    assert_eq!(shown(state).as_deref(), Some("dm_bob"));
    state.choose_social_tab(Some(place_ref(&zoe.place)));
    assert_eq!(shown(state), None, "not Bob's in its place");
    // Nor when other news loads first.
    state.social.conversations.set(Some(vec![bob.clone()]));
    assert_eq!(shown(state), None);
    state
        .social
        .places
        .set((MESSAGES.into(), vec![bob.place.clone(), zoe.place]));
    assert_eq!(shown(state).as_deref(), Some("dm_zoe"));
    // Once it was shown, and is gone, another is.
    state
        .social
        .places
        .set((MESSAGES.into(), vec![bob.place.clone()]));
    assert_eq!(shown(state).as_deref(), Some("dm_bob"));
}

#[test]
fn a_composer_names_the_person() {
    let state = messages();
    let bob = with("dm_bob", BOB).place;
    assert_eq!(state.social_place_label(&bob), "\u{2068}bob\u{2069}");
    let known = Known {
        name: Some("Bob Tanaka".into()),
        bio: None,
        presence: None,
    };
    state
        .social
        .people
        .update(|p| drop(p.insert(key(ADA, BOB), known)));
    assert_eq!(state.social_place_label(&bob), "\u{2068}Bob Tanaka\u{2069}");
}

/// Someone `ADA` knows, named `name`.
fn named(state: State, user: &str, name: &str) {
    let known = Known {
        name: Some(name.into()),
        bio: None,
        presence: None,
    };
    state
        .social
        .people
        .update(|p| drop(p.insert(key(ADA, user), known)));
}

#[test]
fn a_composer_tells_apart_two_people_whose_names_look_alike() {
    const MALLORY: &str = "mallory@evil.example";
    let state = messages();
    let bob = with("dm_bob", BOB).place;
    let mallory = with("dm_mallory", MALLORY).place;
    named(state, BOB, "Bob Tanaka");
    named(state, MALLORY, "Carol");
    assert_eq!(state.social_place_label(&bob), "\u{2068}Bob Tanaka\u{2069}");
    // Mallory takes a name that only looks like Bob's: a Cyrillic о, a
    // zero-width space, and case.
    named(state, MALLORY, "B\u{043E}b\u{200B} TANAKA");
    let isolated = |s: &str| format!("\u{2068}{s}\u{2069}");
    assert_eq!(
        state.social_place_label(&bob),
        format!(
            "{} ({})",
            isolated("Bob Tanaka"),
            isolated("@bob@far.example")
        )
    );
    assert_eq!(
        state.social_place_label(&mallory),
        format!(
            "{} ({})",
            isolated("B\u{043E}b\u{200B} TANAKA"),
            isolated("@mallory@evil.example")
        )
    );
    // Known by another account, a name is no one's here.
    state.social.people.update(|p| {
        let known = p.remove(&key(ADA, MALLORY)).unwrap();
        p.insert(key("ada@other.example", MALLORY), known);
    });
    assert_eq!(state.social_place_label(&bob), "\u{2068}Bob Tanaka\u{2069}");
}

/// A name taken from another's handle, before that one's profile is read,
/// is told apart too.
#[test]
fn a_name_like_anothers_handle_is_told_apart() {
    let state = messages();
    let bob = with("dm_bob", BOB).place;
    state
        .social
        .people
        .update(|p| drop(p.insert(key(ADA, BOB), Known::default())));
    named(state, "mallory@evil.example", "bob");
    assert_eq!(
        state.social_place_label(&bob),
        "\u{2068}bob\u{2069} (\u{2068}@bob@far.example\u{2069})"
    );
}

#[test]
fn with_several_accounts_it_says_which_is_meant() {
    use crate::social_new_message::tests::account;
    use postrinch_store::SocialAccountState::Active;
    let two = [account(ADA, Active), account("ada@far.example", Active)];
    assert_eq!(row_to(&two, ADA), None);
    assert_eq!(
        row_to(&two, "ada@far.example").as_deref(),
        Some("to @ada@far.example \u{b7} ")
    );
    assert_eq!(
        head_line("@bob@far.example", "", 1, ADA),
        "@bob@far.example"
    );
    assert_eq!(
        head_line("@bob@far.example", "online", 2, ADA),
        "@bob@far.example \u{b7} online \u{b7} you are @ada@groups.example"
    );
}

#[test]
fn a_conversation_chosen_not_listed_is_opening_or_gone_with_its_account() {
    use postrinch_store::SocialAccountState::Active;

    use crate::social_new_message::tests::account;

    let state = messages();
    let accounts = state.social.messages.accounts;
    accounts.set(vec![account(ADA, Active)]);
    let listed = state.social.conversations.get().unwrap()[0]
        .place
        .place
        .clone();
    state.choose_social_tab(Some(PlaceRef {
        account: listed.account.clone(),
        id: listed.id.clone(),
    }));
    assert_eq!(state.awaited_conversation(), None, "listed: shown");
    let new = PlaceRef {
        account: ADA.into(),
        id: "dm_new".into(),
    };
    state.choose_social_tab(Some(new.clone()));
    assert_eq!(state.awaited_conversation(), Some(Awaited::Opening));
    accounts.set(Vec::new());
    // Accounts not (yet) loaded: none is known gone.
    assert_eq!(state.awaited_conversation(), Some(Awaited::Opening));
    state.social.messages.accounts_known.set(true);
    assert_eq!(state.awaited_conversation(), Some(Awaited::Gone));
    // One shown and gone since is not waited for.
    state.social.messages.shown.set(Some(new.clone()));
    assert_eq!(state.awaited_conversation(), None, "shown, then gone");
    state.social.messages.shown.set(None);
    // Elsewhere, Messages says nothing.
    state.social.open.set(postrinch_commands::HOME.into());
    assert_eq!(state.awaited_conversation(), None);
}
