use postrinch_agents::Reach;
use postrinch_model::{
    Account, Mailbox, Message, MessageHeaders, Provider, ProviderMessageId, ProviderThreadId,
    Timestamp,
};

use super::*;

const GONE: &str = "gone@example.org";
const HERE: &str = "here@example.org";

fn address(s: &str) -> EmailAddress {
    EmailAddress::parse(s).unwrap()
}

fn add(store: &Store, account: &str) {
    let account = Account::new(address(account), Provider::Google);
    store.put_account(&account).unwrap();
}

/// A message in `account` from `from`.
fn receive(store: &Store, account: &str, from: &str) {
    let message = Message {
        account: address(account),
        id: ProviderMessageId(from.into()),
        thread: ProviderThreadId(from.into()),
        headers: MessageHeaders {
            from: vec![Mailbox::new(None, address(from))],
            ..Default::default()
        },
        received: Timestamp::from_millis(1),
        labels: Vec::new(),
        flags: Default::default(),
        snippet: String::new(),
        body_text: String::new(),
        downloaded: true,
        attachments: Vec::new(),
        size: 1,
    };
    store.put_message(&message, None).unwrap();
}

/// [`GONE`] is removed, whose mail was from `only@` and `shared@`, and
/// [`HERE`] stays, whose is from `shared@`.
fn world() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    for account in [GONE, HERE] {
        add(&store, account);
        receive(&store, account, "shared@example.net");
    }
    receive(&store, GONE, "only@example.net");
    store.remove_account(&address(GONE)).unwrap();
    (dir, store)
}

fn gone(store: &Store) -> Gone {
    Gone::of(store, store.removed_accounts().unwrap(), false).unwrap()
}

fn settings() -> Settings {
    let calendar = |account: &str| format!("{account}\u{1f}holidays");
    let mut s = Settings {
        pictures_from: vec![
            "only@example.net".into(),
            "shared@example.net".into(),
            // Of `HERE`, whose mail from them is not here just now.
            "unread@example.net".into(),
        ],
        hidden_calendars: vec![calendar(GONE), calendar(HERE)],
        ..Settings::default()
    };
    for account in [GONE, HERE] {
        s.view_tree.insert(format!("inbox:{account}"), true);
        s.notices.views.insert(format!("updates:{account}"), true);
        s.notices.calendars.insert(calendar(account), false);
    }
    s.view_tree.insert("inbox".into(), false);
    s.notices.views.insert("v1700000000000".into(), true);
    s
}

fn cleared(gone: &Gone) -> Settings {
    let mut s = settings();
    gone.clear(&mut s);
    s
}

/// [`settings`] without what names [`GONE`].
fn expected() -> Settings {
    let mut s = settings();
    s.hidden_calendars.remove(0);
    s.view_tree.remove(&format!("inbox:{GONE}"));
    s.notices.views.remove(&format!("updates:{GONE}"));
    s.notices.calendars.remove(&format!("{GONE}\u{1f}holidays"));
    s
}

#[test]
fn a_removed_account_goes_from_the_settings_and_others_stay() {
    let (_dir, store) = world();
    let mut expected = expected();
    expected.pictures_from.remove(0);
    assert_eq!(cleared(&gone(&store)), expected);
}

#[test]
fn a_sender_stays_once_mail_from_them_is_here_again() {
    let (_dir, store) = world();
    receive(&store, HERE, "only@example.net");
    assert_eq!(cleared(&gone(&store)), expected());
}

#[test]
fn what_unrecorded_removals_left_in_the_settings_goes() {
    let (_dir, store) = world();
    let gone = Gone::of(&store, Vec::new(), true).unwrap();
    // Not the senders: whose mail they wrote to is not known.
    assert_eq!(cleared(&gone), expected());
}

#[test]
fn no_sender_stays_when_no_account_does() {
    let (_dir, store) = world();
    store.remove_account(&address(HERE)).unwrap();
    assert!(cleared(&gone(&store)).pictures_from.is_empty());
}

#[test]
fn a_removed_account_goes_though_one_was_added_again() {
    let (_dir, store) = world();
    add(&store, GONE);
    let gone = gone(&store);
    assert!(gone.in_settings(GONE) && gone.for_agents(GONE));
    assert!(!gone.in_settings(HERE) && !gone.for_agents(HERE));
}

/// While the agents file cannot be read, the settings are cleared once:
/// what they say from then on is the account's that was added again.
#[test]
fn an_agents_file_that_cannot_be_read_clears_no_settings_twice() {
    let (dir, store) = world();
    let path = dir.path().join("agents.json");
    std::fs::write(&path, "not agents").unwrap();
    add(&store, GONE);

    let forgot = Forgot {
        settings: Ok(()),
        agents: forget_in_agents(&path, &gone(&store)).map(drop),
    };
    assert!(forgot.agents.is_err());
    settle(&store, &store.removed_accounts().unwrap(), &forgot).unwrap();
    assert_eq!(cleared(&gone(&store)), settings(), "its own now");

    // Agents are still looked at, until they are.
    std::fs::remove_file(&path).unwrap();
    let mut agents = Agents::load(&path).unwrap();
    let reach = Reach::mail(vec![address(GONE), address(HERE)]);
    agents.create("A", reach).unwrap();
    assert!(forget_in_agents(&path, &gone(&store)).unwrap());
    let reach = Agents::load(&path).unwrap().list()[0].reach.clone();
    assert_eq!(reach, Reach::mail(vec![address(HERE)]));
    let forgot = Forgot {
        settings: Ok(()),
        agents: Ok(()),
    };
    settle(&store, &store.removed_accounts().unwrap(), &forgot).unwrap();
    assert!(store.removed_accounts().unwrap().is_empty());
}

#[test]
fn settings_that_were_not_saved_are_cleared_the_next_time() {
    let (_dir, store) = world();
    let removed = store.removed_accounts().unwrap();
    let forgot = Forgot {
        settings: Err("disk full".into()),
        agents: Ok(()),
    };
    settle(&store, &removed, &forgot).unwrap();
    assert_eq!(store.removed_accounts().unwrap(), removed);
}
