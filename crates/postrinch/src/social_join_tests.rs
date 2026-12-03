use postrinch_commands::{SocialDirectoryGroup, SocialGroupStanding};
use postrinch_store::GroupFound;

use super::*;
use crate::social_test_world::{ADA, world};

#[test]
fn a_refused_invite_says_what_to_do() {
    assert_eq!(
        trouble(&SocialError::InviteUsedUp),
        "This invite has been used up. Ask whoever sent it for a new one."
    );
    assert!(trouble(&SocialError::InviteNotValid).contains("expired or was revoked"));
}

#[test]
fn a_refused_join_does_not_show_the_groups_uri() {
    let group = "https://far.example/api/groups/g1".to_owned();
    let refused = SocialError::JoinRefused {
        group: group.clone(),
        detail: Some("banned".into()),
    };
    assert_eq!(
        trouble(&refused),
        "This group does not let you join: “banned”."
    );
    assert!(!trouble(&SocialError::InviteOnly { group }).contains("https"));
}

#[test]
fn closing_the_dialog_forgets_the_link() {
    let link = JoinUi::new().link;
    link.open.set(true);
    link.typed("https://sonic.example/invite/tok".into());
    assert_eq!(link.invite().unwrap().provider(), "sonic.example");
    let turn = link.turn.get();
    link.close();
    assert!(!link.open.get());
    assert_eq!(link.text.get(), "");
    assert_ne!(
        link.turn.get(),
        turn,
        "an answer on its way is not this dialog's"
    );
}

const TAPE: &str = "https://far.example/api/groups/tape";

fn at(uri: &str) -> GroupAt {
    GroupAt {
        account: ADA.into(),
        uri: uri.into(),
    }
}

fn joined(uri: &str) -> Joined {
    Joined {
        account: ADA.into(),
        group: uri.into(),
        channel: None,
        role: "member".into(),
    }
}

/// The window's state, and its own watchers.
fn state() -> State {
    let state = State::with(crate::appearance::Settings::default());
    state.watch_gone();
    state
}

fn told(state: State) -> Option<String> {
    state.error.shown().map(|notice| notice.text)
}

#[test]
fn a_groups_error_goes_once_it_is_joined() {
    let state = state();
    let fail = |uri: &str, why: &str| {
        state.join_answered(&at(uri), state.joining(&at(uri)), Err(why.into()));
    };
    fail(TAPE, "no");
    fail("other", "not either");
    let join =
        |uri: &str, answer| state.join_answered(&at(uri), state.joining(&at(uri)), Ok(answer));
    join("other", JoinAnswer::Joined(joined("other")));
    assert_eq!(told(state).as_deref(), Some("no"), "another was joined");
    fail("other", "not either");
    let asked = JoinAnswer::Asked {
        account: ADA.into(),
        group: TAPE.into(),
    };
    join(TAPE, asked);
    assert_eq!(told(state).as_deref(), Some("not either"));
    let late = state.joining(&at("other"));
    join("other", JoinAnswer::Joined(joined("other")));
    late.failed("late");
    assert_eq!(told(state), None);
}

#[test]
fn joining_while_sync_is_off_says_so_and_can_be_tried_again() {
    let state = state();
    state.join_social_group(&at(TAPE), None);
    assert_eq!(told(state).as_deref(), Some(OFF));
    assert!(state.social.join.busy.with(HashSet::is_empty));
}

/// Joined by link, or let in: whatever put the account in the group.
#[test]
fn a_groups_error_goes_however_it_was_joined() {
    let w = world();
    let state = state();
    let found = |found| {
        let groups = w.store.social_groups(ADA).unwrap();
        let mut group = groups.into_iter().next().unwrap();
        group.found = found;
        w.store.put_social_group(&group).unwrap();
        let ask = crate::social_load::Ask {
            open: ALL_CHANNELS.into(),
            panel: false,
            writer: false,
        };
        crate::social_load::answer(&w.commands, state, ask);
        at(&group.uri)
    };
    for settled in [GroupFound::Member, GroupFound::Asked] {
        let group = found(GroupFound::Directory);
        state.joining(&group).failed("no");
        found(GroupFound::Followed);
        assert!(told(state).is_some(), "it can still be joined");
        found(settled);
        assert_eq!(told(state), None);
    }
}

#[test]
fn a_refusal_the_note_says_is_not_the_windows_too() {
    let state = state();
    state.view.set(View::Social);
    state.social.open.set(ALL_CHANNELS.into());
    state
        .social
        .join
        .groups
        .set(Some(vec![SocialDirectoryGroup {
            account: ADA.into(),
            uri: TAPE.into(),
            name: "Tape Loops".into(),
            standing: SocialGroupStanding::Outside {
                policy: Some("request".into()),
            },
            group: None,
            channels: Vec::new(),
        }]));
    let tape = at(TAPE);
    let refuse = || state.join_answered(&tape, state.joining(&tape), Err("no".into()));
    state.open_ask(&tape);
    refuse();
    assert_eq!(told(state), None, "the note says it");
    state.view.set(View::Mail);
    refuse();
    assert_eq!(told(state).as_deref(), Some("no"), "out of sight");
}

const LINK_A: &str = "https://far.example/invite/aaa";
const LINK_B: &str = "https://far.example/invite/bbb";

fn invite(text: &str) -> InviteLink {
    InviteLink::parse(text).unwrap()
}

#[test]
fn a_link_refused_once_its_dialog_is_closed_is_told_until_it_joins() {
    let state = state();
    let link = state.social.join.link;
    let attempt = || {
        let attempt = state.joining_by_link(ADA, &invite(LINK_A));
        (link.turn.get(), attempt)
    };
    let (turn, shown) = attempt();
    state.redeemed(turn, shown, Err("used up".into()));
    assert_eq!(link.trouble.get().as_deref(), Some("used up"));
    assert_eq!(told(state), None, "the dialog says it");

    let (turn, late) = attempt();
    link.close();
    state.redeemed(turn, late, Err("used up".into()));
    assert_eq!(link.trouble.get(), None, "another dialog's");
    assert_eq!(told(state).as_deref(), Some("used up"));

    let (turn, again) = attempt();
    state.redeemed(turn, again, Ok(joined(TAPE)));
    assert_eq!(told(state), None);
}

/// Neither its words nor what they are about, even where the provider's
/// words quote it.
#[test]
fn a_links_notice_does_not_keep_the_link() {
    let state = state();
    let link = InviteLink::parse("https://far.example/invite/s3cret").unwrap();
    let attempt = state.joining_by_link(ADA, &link);
    assert!(!format!("{attempt:?}").contains("s3cret"));
    let words = SocialError::JoinRefused {
        group: TAPE.into(),
        detail: Some(format!("no {}", link.url())),
    };
    let answer = redeem_answer(Ok(Err(words)), &link);
    state.redeemed(u64::MAX, attempt, answer);
    assert!(!told(state).expect("it is told").contains("s3cret"));
}

/// A group's name offered for a new view is the person's from then on: it
/// keeps none of the provider's control or bidi characters.
#[test]
fn a_new_view_named_after_a_group_is_named_plainly() {
    let state = state();
    state
        .social
        .join
        .groups
        .set(Some(vec![SocialDirectoryGroup {
            account: ADA.into(),
            uri: TAPE.into(),
            name: "\u{202e}Tape\nLoops\u{2069}".into(),
            standing: SocialGroupStanding::Member {
                role: "member".into(),
                manage: false,
                moderate: false,
            },
            group: None,
            channels: Vec::new(),
        }]));
    state.social.join.landed.set(Some(Landed {
        group: at(TAPE),
        channel: None,
    }));
    state.add_landed_to_view(None);
    let edit = state.social.edit.get().expect("the view panel opens");
    assert_eq!(edit.draft.name, "Tape\u{FFFD}Loops");
}

/// Each link's attempt is its own: with A under way and its dialog closed,
/// B joining neither settles A's error nor hides A's later failure.
#[test]
fn one_links_answer_says_nothing_of_anothers() {
    let (a, b) = (invite(LINK_A), invite(LINK_B));
    let settled = state();
    let failed_a = settled.joining_by_link(ADA, &a);
    settled.redeemed(u64::MAX, failed_a, Err("used up".into()));
    let joined_b = settled.joining_by_link(ADA, &b);
    settled.redeemed(u64::MAX, joined_b, Ok(joined(TAPE)));
    assert_eq!(told(settled).as_deref(), Some("used up"), "A's still");

    let hidden = state();
    let late_a = hidden.joining_by_link(ADA, &a);
    let joined_b = hidden.joining_by_link(ADA, &b);
    hidden.redeemed(u64::MAX, joined_b, Ok(joined(TAPE)));
    hidden.redeemed(u64::MAX, late_a, Err("expired".into()));
    assert_eq!(told(hidden).as_deref(), Some("expired"), "A's told");
}

/// "A new view" from the banner opens the view panel in place of the
/// group panel, as a new view does.
#[test]
fn a_new_view_from_the_banner_closes_the_group_panel() {
    let state = state();
    state
        .social
        .join
        .groups
        .set(Some(vec![SocialDirectoryGroup {
            account: ADA.into(),
            uri: TAPE.into(),
            name: "Tape Loops".into(),
            standing: SocialGroupStanding::Member {
                role: "owner".into(),
                manage: true,
                moderate: true,
            },
            group: None,
            channels: Vec::new(),
        }]));
    state.toggle_group_panel(&at(TAPE));
    assert!(state.group_panel_open());
    state.social.join.landed.set(Some(Landed {
        group: at(TAPE),
        channel: None,
    }));
    state.add_landed_to_view(None);
    assert!(state.social.edit.with(Option::is_some), "the view panel");
    assert!(!state.group_panel_open());
}
