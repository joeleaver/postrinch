use super::*;

const NOW: i64 = 1_796_000_000_000;

fn listed(id: &str) -> GroupInvite {
    GroupInvite {
        id: id.into(),
        channel: None,
        role: None,
        uses: 0,
        max_uses: None,
        expires_at: None,
        created_by: "sam@forumall.example".into(),
        created_at: NOW,
    }
}

#[test]
fn a_form_left_as_it_is_makes_an_invite_without_limits() {
    assert_eq!(InviteForm::default().make(NOW), MakeInvite::default());
}

#[test]
fn the_form_says_what_the_invite_gives() {
    let form = InviteForm {
        channel: "https://forumall.example/api/groups/g/channels/c".into(),
        role: "admin".into(),
        uses: "10".into(),
        days: "7".into(),
    };
    assert_eq!(
        form.make(NOW),
        MakeInvite {
            channel: Some(form.channel.clone()),
            role: Some("admin".into()),
            max_uses: Some(10),
            expires_at: Some(NOW + 7 * DAY_MS),
        }
    );
}

#[test]
fn the_form_starts_on_choices_the_menus_have() {
    let form = InviteForm::default();
    assert!(USES.iter().any(|(value, _)| *value == form.uses));
    assert!(EXPIRES.iter().any(|(value, _)| *value == form.days));
}

#[test]
fn every_choice_offered_is_one_the_form_reads() {
    for (uses, _) in USES.iter().skip(1) {
        let form = InviteForm {
            uses: (*uses).into(),
            ..Default::default()
        };
        assert!(form.make(NOW).max_uses.is_some(), "{uses}");
    }
    for (days, _) in EXPIRES.iter().skip(1) {
        let form = InviteForm {
            days: (*days).into(),
            ..Default::default()
        };
        assert!(form.make(NOW).expires_at.is_some(), "{days}");
    }
}

#[test]
fn an_invite_just_made_is_listed_first_and_once() {
    let ids = |list: Vec<GroupInvite>| list.into_iter().map(|i| i.id).collect::<Vec<_>>();
    let made = vec![listed("new")];
    let read = vec![listed("new"), listed("old")];
    assert_eq!(ids(with_made(made, read)), ["new", "old"]);
    assert_eq!(
        ids(with_made(vec![listed("new")], vec![listed("old")])),
        ["new", "old"]
    );
}

#[test]
fn closing_the_panel_forgets_the_link() {
    let ui = InvitesUi::new();
    let at = GroupAt {
        account: "sam@forumall.example".into(),
        uri: "https://forumall.example/api/groups/g".into(),
    };
    ui.show(Some(at.clone()));
    ui.link.set(Some((
        "inv".into(),
        "https://forumall.example/invite/tok".into(),
    )));
    let turn = ui.turn.get();
    assert!(ui.is_of(&at));
    ui.close();
    assert!(!ui.is_of(&at));
    assert_eq!(ui.link.get(), None);
    assert_ne!(ui.turn.get(), turn);
}

fn panel() -> (State, GroupAt) {
    let state = State::with(crate::appearance::Settings::default());
    state.watch_gone();
    let at = GroupAt {
        account: "sam@forumall.example".into(),
        uri: "https://forumall.example/api/groups/g".into(),
    };
    state.social.join.invites.show(Some(at.clone()));
    (state, at)
}

/// Each of the panel's actions, as the notice board names it.
type Act = fn(State, &GroupAt, &str) -> Attempt;
const ACTS: [Act; 3] = [
    |s, at, id| s.answering(at, id),
    |s, at, _| s.making_invite(at, &InviteForm::default()),
    |s, at, id| s.revoking(at, id),
];

#[test]
fn what_fails_once_the_panel_is_gone_is_told_until_it_works() {
    for act in ACTS {
        let (state, at) = panel();
        let ui = state.social.join.invites;
        let told = || state.error.shown().is_some();
        let end = |answer| ui.acted(ui.turn.get(), act(state, &at, "a"), answer);
        assert_eq!(end(Err("no".into())), None);
        assert_eq!(ui.trouble.get().as_deref(), Some("no"));
        assert!(!told(), "the panel says it");

        let (turn, late) = (ui.turn.get(), act(state, &at, "a"));
        ui.close();
        assert_eq!(ui.acted::<()>(turn, late, Err("late".into())), None);
        assert_eq!(ui.trouble.get(), None);
        assert!(told());
        let other = GroupAt {
            uri: "https://forumall.example/api/groups/other".into(),
            ..at.clone()
        };
        act(state, &other, "a").done();
        assert!(told(), "it worked in another group");
        assert_eq!(end(Ok(())), Some(((), true)));
        assert!(!told());
    }
}

#[test]
fn the_panels_errors_go_once_the_account_leaves_the_group() {
    for act in ACTS {
        let (state, at) = panel();
        let here = [Thing::group(&at.account, &at.uri)];
        state.social.groups_here.set(here.into());
        act(state, &at, "a").failed("no");
        state.social.groups_here.set(HashSet::new());
        assert_eq!(state.error.shown(), None);
    }
}

#[test]
fn an_error_goes_once_its_request_or_invite_is_no_longer_listed() {
    let (state, at) = panel();
    let ui = state.social.join.invites;
    let other = GroupAt {
        uri: "https://forumall.example/api/groups/other".into(),
        ..at.clone()
    };
    let told = || state.error.shown().is_some();
    let request = |id: &str| PendingRequest {
        id: id.into(),
        user: "lin@far.example".into(),
        message: None,
        requested_at: NOW,
    };
    state.asking_is(&at, &[request("a"), request("b")]);
    state.answering(&at, "a").failed("no");
    ui.close();
    state.asking_is(&other, &[]);
    assert!(told(), "the panel closed, and another group's were read");
    state.asking_is(&at, &[request("a")]);
    assert!(told());
    state.asking_is(&at, &[request("b")]);
    assert!(!told(), "another manager answered it");

    let list = |group: &GroupAt, ids: &[&str]| {
        let invites = ids.iter().map(|id| listed(id)).collect();
        ui.invites.set(Some(invites));
        ui.invites_are_here(group);
    };
    list(&at, &["a", "b"]);
    state.revoking(&at, "a").failed("no");
    list(&other, &[]);
    assert!(told());
    list(&at, &["b"]);
    assert!(!told(), "it was revoked elsewhere");
}

/// Each invite made is its own attempt: another invite's answer neither
/// settles nor hides what making this one came to; making it again does.
#[test]
fn making_one_invite_says_nothing_of_making_another() {
    let (state, at) = panel();
    let told = || state.error.shown().is_some();
    let weekly = InviteForm {
        days: "7".into(),
        ..Default::default()
    };
    state
        .making_invite(&at, &InviteForm::default())
        .failed("no");
    state.making_invite(&at, &weekly).done();
    assert!(told(), "another invite was made");
    state.making_invite(&at, &InviteForm::default()).done();
    assert!(!told(), "this one was made after all");

    let late = state.making_invite(&at, &InviteForm::default());
    state.making_invite(&at, &weekly).done();
    late.failed("late");
    assert!(told(), "its failure is told");
}

/// An invite made before the list was read: the list is that invite
/// alone for now, which says nothing of the others, so what failed on
/// them is still told.
#[test]
fn an_invite_made_before_the_list_is_read_settles_no_others() {
    let (state, at) = panel();
    let ui = state.social.join.invites;
    let told = || state.error.shown().is_some();
    ui.invites.set(Some(vec![listed("a"), listed("b")]));
    ui.invites_are_here(&at);
    state.revoking(&at, "a").failed("no");
    ui.show(Some(at.clone()));
    assert_eq!(ui.invites.get(), None, "not read yet");
    let made = MadeInvite {
        invite: listed("new"),
        link: postrinch_social::InviteLink::parse("https://forumall.example/invite/t").unwrap(),
    };
    ui.made(&at, made);
    assert!(told(), "the list is not read yet");
    ui.invites.set(Some(vec![listed("new"), listed("b")]));
    ui.invites_are_here(&at);
    assert!(!told(), "read, and it is gone");
}
