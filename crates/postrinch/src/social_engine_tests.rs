use std::sync::{Arc, Mutex};

use postrinch_social::MessageChange;
use postrinch_store::SocialAccountState;

use super::*;

const SOCIAL: Told = Told {
    social: true,
    accounts: false,
};
const BOTH: Told = Told {
    social: true,
    accounts: true,
};

fn message(id: &str) -> LiveEvent {
    LiveEvent::Message {
        account: "ada@groups.example".into(),
        place: "p".into(),
        id: id.into(),
        change: MessageChange::New,
        unread: true,
        mentions_me: false,
    }
}

fn connected() -> LiveEvent {
    LiveEvent::Connected {
        account: "ada@groups.example".into(),
        provider: "groups.example".into(),
    }
}

#[test]
fn what_each_event_changes() {
    assert_eq!(told_by(&message("m1")), SOCIAL);
    assert_eq!(told_by(&connected()), Told::default());
    let state = LiveEvent::AccountState {
        account: "ada@groups.example".into(),
        state: SocialAccountState::NeedsSignIn,
    };
    assert_eq!(told_by(&state), BOTH);
    // The profile is a change of no place: Settings shows it.
    let profile = LiveEvent::Sent {
        account: "ada@groups.example".into(),
        client_id: "c1".into(),
        place: None,
    };
    assert_eq!(told_by(&profile), BOTH);
}

/// Runs `listen` over what `send` sends, with time paused, and gives what
/// it told and saw.
fn heard(send: impl FnOnce(broadcast::Sender<LiveEvent>) + Send + 'static) -> (Vec<Told>, usize) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    let told = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::new(Mutex::new(0));
    let (tx, rx) = broadcast::channel(64);
    let (t, s) = (told.clone(), seen.clone());
    runtime.block_on(async move {
        let listening = tokio::spawn(listen(
            rx,
            move |_| *s.lock().unwrap() += 1,
            move |told| t.lock().unwrap().push(told),
        ));
        send(tx);
        listening.await.unwrap();
    });
    let told = told.lock().unwrap().clone();
    let seen = *seen.lock().unwrap();
    (told, seen)
}

#[test]
fn a_burst_is_told_at_once_and_again_when_it_settles() {
    let (told, seen) = heard(|tx| {
        for i in 0..50 {
            tx.send(message(&format!("m{i}"))).unwrap();
        }
    });
    assert_eq!(told, vec![SOCIAL, SOCIAL]);
    assert_eq!(seen, 50);
}

#[test]
fn a_lone_event_is_told_once() {
    let (told, _) = heard(|tx| {
        tx.send(message("m1")).unwrap();
    });
    assert_eq!(told, vec![SOCIAL]);
}

#[test]
fn sessions_alone_reload_nothing_but_are_seen() {
    let (told, seen) = heard(|tx| {
        tx.send(connected()).unwrap();
        tx.send(connected()).unwrap();
    });
    assert!(told.is_empty());
    assert_eq!(seen, 2);
}

#[test]
fn events_after_a_quiet_spell_are_told_afresh() {
    let (told, _) = heard(|tx| {
        tokio::spawn(async move {
            tx.send(message("m1")).unwrap();
            tokio::time::sleep(SETTLE * 3).await;
            tx.send(message("m2")).unwrap();
        });
    });
    assert_eq!(told, vec![SOCIAL, SOCIAL]);
}
