use postrinch_commands::{HOME, MESSAGES, SocialAvatar};
use postrinch_store::social_account_key;

use super::*;
use crate::social_messages::tests::{ADA, BOB, messages};
use crate::social_new_message_offers::OFFERED;
use crate::social_people::People;
use crate::social_ui::place_ref;

const ZOE: &str = "zoe@far.example";

fn mate(user: &str, nickname: Option<&str>, group: &str) -> Groupmate {
    Groupmate {
        user: user.into(),
        nickname: nickname.map(str::to_owned),
        group: format!("https://groups.example/api/groups/{group}"),
        group_name: Some(group.into()),
    }
}

pub fn account(actor: &str, state: SocialAccountState) -> SocialAccountInfo {
    SocialAccountInfo {
        actor: actor.into(),
        state,
        display_name: None,
        bio: None,
        avatar: SocialAvatar::None,
        pending: None,
    }
}

/// Messages with the accounts `actors` signed in, showing Bob's.
fn with_accounts(actors: &[&str]) -> State {
    let state = messages();
    let active = |a: &&str| account(a, SocialAccountState::Active);
    let accounts = actors.iter().map(active).collect();
    state.social.messages.accounts.set(accounts);
    state.keep_conversation();
    state.watch_messages();
    state
}

fn shown(state: State) -> Option<String> {
    state.open_conversation().map(|p| p.name)
}

fn users(offers: &[Offer]) -> Vec<&str> {
    offers.iter().map(|o| o.user.as_str()).collect()
}

#[test]
fn it_offers_people_talked_with_and_then_those_of_groups_shared() {
    let state = messages();
    let list = state.social.conversations.get().unwrap();
    let people = People::new();
    let mates = [
        mate(ADA, None, "Rust Audio"),
        mate(BOB, None, "Rust Audio"),
        mate("mira@groups.example", Some("Mira V"), "Rust Audio"),
        mate("mira@groups.example", None, "Synths"),
    ];
    let all = |typed: &str| offers(typed, ADA, &list, &mates, &people, None);
    assert_eq!(users(&all("")), [BOB, ZOE, "mira@groups.example"]);
    assert_eq!(all("")[0].group, None);
    let mira = &all("ra v")[0];
    assert_eq!(mira.name, "Mira V");
    assert_eq!(mira.group.as_deref(), Some("Rust Audio"));
    assert_eq!(users(&all("@BO")), [BOB]);
    // Another account has its own people.
    let other = offers("", "ada@far.example", &list, &[], &people, None);
    assert!(other.is_empty());
}

#[test]
fn it_offers_a_few() {
    let mates: Vec<_> = (0..20)
        .map(|n| mate(&format!("p{n}@far.example"), None, "Big"))
        .collect();
    let people = People::new();
    let offered = |marked| offers("p", ADA, &[], &mates, &people, marked);
    assert_eq!(offered(None).len(), OFFERED);
    // The one marked stays offered, last, when more came before them.
    let late = offered(Some("p15@far.example"));
    assert_eq!(late.len(), OFFERED);
    assert_eq!(late[OFFERED - 1].user, "p15@far.example");
    assert_eq!(
        users(&late[..OFFERED - 1]),
        users(&offered(None)[..OFFERED - 1])
    );
    // One marked among the first is where they were.
    assert_eq!(offered(Some("p3@far.example")), offered(None));
    // One who no longer matches is not brought back, even where more
    // match than are offered: "p1" matches p1 and p10 to p19.
    let narrowed = offers("p1", ADA, &[], &mates, &people, Some("p5@far.example"));
    assert_eq!(narrowed.len(), OFFERED);
    assert!(narrowed.iter().all(|o| o.user != "p5@far.example"));
}

#[test]
fn an_address_typed_whole_is_who_it_goes_to() {
    let offer = |user: &str| Offer {
        user: user.into(),
        name: "Bob".into(),
        group: None,
    };
    let offered = [offer("bob@far.example.org"), offer("bobby@far.example")];
    assert_eq!(
        chosen("@bob@far.example", None, &offered).as_deref(),
        Some("bob@far.example")
    );
    assert_eq!(
        chosen("bob", None, &offered).as_deref(),
        Some("bob@far.example.org")
    );
    // The arrow keys say otherwise.
    assert_eq!(
        chosen("@bob@far.example", Some("bobby@far.example"), &offered).as_deref(),
        Some("bobby@far.example")
    );
    // One marked that is offered no more is not.
    assert_eq!(chosen("nobody", Some(BOB), &[]), None);
    assert_eq!(chosen("bob", Some(BOB), &offered), None);
    // Nothing typed: nobody.
    assert_eq!(chosen(" ", None, &offered), None);
}

#[test]
fn why_it_could_not_be_started_names_the_address() {
    let with = "mirra@forumall.example";
    assert_eq!(
        trouble(&SocialError::NoSuchPerson(with.into()), with),
        "forumall.example knows nobody called @mirra. Check the address."
    );
    let out = SocialError::Unusable {
        actor: ADA.into(),
        state: SocialAccountState::NeedsSignIn,
    };
    assert!(trouble(&out, with).starts_with("@ada@groups.example is signed out."));
}

#[test]
fn the_pen_takes_the_conversations_place_and_cancel_gives_it_back() {
    let state = with_accounts(&["first@far.example", ADA]);
    assert_eq!(shown(state).as_deref(), Some(BOB));
    state.start_message();
    let ui = state.social.messages;
    assert!(ui.picking.get());
    // It is from who the conversation shown is had as.
    assert_eq!(ui.from.get(), ADA);
    // Nothing is shown behind it, so nothing is marked read.
    assert_eq!(shown(state), None);
    state.cancel_message();
    assert_eq!(shown(state).as_deref(), Some(BOB));
    assert!(!ui.picking.get());
}

#[test]
fn choosing_a_conversation_or_another_view_closes_it() {
    let state = with_accounts(&[ADA]);
    let ui = state.social.messages;
    let zoe = place_ref(&state.social.conversations.get().unwrap()[1].place);
    state.start_message();
    state.choose_social_tab(Some(zoe));
    assert!(!ui.picking.get());
    assert_eq!(shown(state).as_deref(), Some(ZOE));
    state.start_message();
    state.type_message_to("bob".into());
    state.open_social_view(HOME);
    assert!(!ui.picking.get());
    assert_eq!(ui.to.get(), "");
}

#[test]
fn without_an_account_there_is_nothing_to_start() {
    let state = messages();
    state.start_message();
    assert!(!state.social.messages.picking.get());
}

#[test]
fn the_arrow_keys_go_through_those_offered() {
    let state = with_accounts(&[ADA]);
    state.start_message();
    assert_eq!(state.message_to(), None);
    state.mark_message_to(1);
    assert_eq!(state.message_to().as_deref(), Some(BOB));
    state.mark_message_to(1);
    state.mark_message_to(1);
    assert_eq!(state.message_to().as_deref(), Some(ZOE));
    state.mark_message_to(-1);
    assert_eq!(state.message_to().as_deref(), Some(BOB));
    state.type_message_to("zo".into());
    assert_eq!(state.message_to().as_deref(), Some(ZOE));
}

#[test]
fn whom_start_writes_to_stays_when_others_come_to_be_offered() {
    let state = with_accounts(&[ADA]);
    let list = state.social.conversations;
    state.start_message();
    state.type_message_to("example".into());
    assert_eq!(state.message_to().as_deref(), Some(BOB));
    // Zoe writes, and is offered first.
    list.update(|list| list.as_mut().unwrap().reverse());
    assert_eq!(users(&state.message_offers()), [ZOE, BOB]);
    assert_eq!(state.message_to().as_deref(), Some(BOB));
    // Bob is offered no more: nobody is written to in his place.
    list.update(|list| list.as_mut().unwrap().truncate(1));
    assert_eq!(state.message_to(), None);
    // Other words choose again, as does another account.
    state.type_message_to("exampl".into());
    assert_eq!(state.message_to().as_deref(), Some(ZOE));
    state.message_from("ada@far.example".into());
    assert_eq!(state.message_to(), None);
    // An address typed whole is nobody else's.
    state.message_from(ADA.into());
    state.type_message_to("@zo@far.example".into());
    assert_eq!(state.message_to().as_deref(), Some("zo@far.example"));
}

#[test]
fn panel_changes_of_view_close_it() {
    let w = crate::social_test_world::world();
    let state = with_accounts(&[ADA]);
    let ui = state.social.messages;
    state.social.views.set(w.commands.social_views().unwrap());
    state.start_message();
    state.toggle_social_edit(HOME);
    assert!(state.social.edit.with(Option::is_some));
    assert!(!ui.picking.get());
}

#[test]
fn a_conversation_started_is_shown_once_it_is_listed() {
    let state = with_accounts(&[ADA]);
    let ui = state.social.messages;
    let mut places = state.social.open_places();
    let zoe = places.remove(0);
    state.social.places.set((MESSAGES.into(), places.clone()));
    state.start_message();
    ui.busy.set(true);
    let turn = ui.turn.get();
    state.message_began(turn, ADA.into(), Ok(zoe.place.id.clone()));
    assert!(ui.picking.get(), "until it is listed");
    places.push(zoe);
    state.social.places.set((MESSAGES.into(), places));
    assert_eq!(shown(state).as_deref(), Some(ZOE));
    assert!(!ui.picking.get());
    assert!(!ui.busy.get());
}

#[test]
fn one_cancelled_meanwhile_opens_nothing() {
    let state = with_accounts(&[ADA]);
    let ui = state.social.messages;
    state.start_message();
    let turn = ui.turn.get();
    state.cancel_message();
    state.message_began(turn, ADA.into(), Ok("dm_zoe".into()));
    assert_eq!(shown(state).as_deref(), Some(BOB));
    // Typing while one is looked up is choosing another.
    state.start_message();
    let turn = ui.turn.get();
    ui.busy.set(true);
    state.type_message_to("zo".into());
    assert!(!ui.busy.get());
    state.message_began(turn, ADA.into(), Ok("dm_zoe".into()));
    assert!(ui.picking.get());
    state.cancel_message();
    // Nor does its failing say anything in the next.
    state.start_message();
    state.message_began(turn, ADA.into(), Err("no".into()));
    assert_eq!(ui.trouble.get(), None);
}

#[test]
fn what_was_typed_stays_where_it_could_not_be_started() {
    let state = with_accounts(&[ADA]);
    let ui = state.social.messages;
    state.start_message();
    state.type_message_to("@mirra@far.example".into());
    ui.busy.set(true);
    state.message_began(ui.turn.get(), ADA.into(), Err("no".into()));
    assert_eq!(ui.trouble.get().as_deref(), Some("no"));
    assert_eq!(ui.to.get(), "@mirra@far.example");
    assert!(ui.picking.get() && !ui.busy.get());
    // Without an engine, Start says so.
    state.begin_message();
    assert_eq!(ui.trouble.get().as_deref(), Some(OFF));
}

#[test]
fn an_account_signed_out_writes_nothing_in_messages() {
    let state = with_accounts(&[ADA]);
    assert_eq!(state.message_off(ADA), None);
    let out = account(ADA, SocialAccountState::NeedsSignIn);
    state.social.messages.accounts.set(vec![out]);
    let off = Some(SocialAccountState::NeedsSignIn);
    assert_eq!(state.message_off("Ada@Groups.example"), off);
    state.social.open.set(HOME.into());
    assert_eq!(state.message_off(ADA), None);
}

#[test]
fn a_narrow_window_shows_the_list_until_one_is_chosen() {
    let state = with_accounts(&[ADA]);
    state.social.messages.narrow.set(true);
    assert_eq!(shown(state).as_deref(), Some(BOB), "what is shown stays");
    state.choose_social_tab(None);
    assert_eq!(shown(state), None);
    state.social.messages.narrow.set(false);
    assert_eq!(shown(state).as_deref(), Some(BOB));
}

#[test]
fn the_groups_shared_with_someone_are_named() {
    let state = messages();
    let mates = vec![mate(BOB, None, "Synths"), mate(ZOE, None, "Rust Audio")];
    let by_account = HashMap::from([(social_account_key(ADA), mates)]);
    state.social.messages.mates.set(by_account);
    assert_eq!(state.groups_shared(ADA, BOB), ["Synths"]);
    assert!(state.groups_shared("ada@far.example", BOB).is_empty());
}

#[test]
fn the_pen_closes_the_panel_a_started_message_is_behind() {
    let state = with_accounts(&[ADA]);
    state.start_message();
    state.new_social_view();
    state.start_message();
    assert!(!state.social_panel_open());
    assert!(state.social.messages.picking.get());
}
