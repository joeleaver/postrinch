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
