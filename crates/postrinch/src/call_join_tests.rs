use std::cell::RefCell;

use rinch::prelude::*;
use rinch::testing::TestApp;
use tokio::sync::oneshot;

use super::detached;

thread_local! {
    static ANSWER: RefCell<Option<oneshot::Receiver<()>>> = const { RefCell::new(None) };
}

/// Joining replaces the view that asked: the answer must still be heard.
#[test]
fn work_begun_from_a_view_outlives_the_view() {
    let (tell, answer) = oneshot::channel();
    ANSWER.with(|a| *a.borrow_mut() = Some(answer));
    let shown = Signal::new(true);
    let heard = Signal::new(false);
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div {
                if shown.get() {
                    div { class: "asking", {asking(__scope, heard)} }
                }
            }
        }
    })
    .mount();
    app.settle();
    assert!(app.query(".asking").is_some());
    shown.set(false);
    app.settle();
    assert!(app.query(".asking").is_none(), "the view is gone");
    tell.send(()).unwrap();
    app.settle();
    assert!(heard.get(), "the answer was still heard");
}

fn asking(__scope: &mut RenderScope, heard: Signal<bool>) -> NodeHandle {
    let answer = ANSWER.with(|a| a.borrow_mut().take()).unwrap();
    detached(async move {
        if answer.await.is_ok() {
            heard.set(true);
        }
    });
    rsx! { span { "asking" } }
}

pub(super) mod joining {
    use std::cell::Cell;
    use std::rc::Rc;

    use postrinch_calls::DeviceChoice;
    use postrinch_ofscp::ofscp_core::ws::CallEndReason;
    use postrinch_social::CallEnd;
    use postrinch_store::PlaceRef;
    use rinch::prelude::*;
    use rinch::testing::TestApp;

    use crate::call_act::{Act, act};
    use crate::call_join::{SESSION, account_going, join, leave, leave_on_quit, session};
    use crate::call_join_fake::{DropFlag, Fake, asked, cameras, finish_camera, reach};
    use crate::call_line::Joined;
    use crate::call_ready::Joining;
    use crate::state::State;

    pub(crate) const ADA: &str = "ada@ofscp.example";

    pub(crate) fn standup() -> PlaceRef {
        PlaceRef {
            account: ADA.into(),
            id: "https://ofscp.example/api/groups/g/channels/standup".into(),
        }
    }

    /// A window with the fake host, and a runtime for what runs detached.
    pub(crate) fn window() -> (State, TestApp) {
        SESSION.with(|s| s.borrow_mut().take());
        let state = State::with(crate::appearance::Settings::default());
        state.social.call.reach.set(reach());
        let app = TestApp::builder(|__scope| rsx! { div {} }).mount();
        (state, app)
    }

    pub(crate) fn joining() -> Joining {
        Joining {
            microphone: None,
            camera: None,
            choice: DeviceChoice::default(),
        }
    }

    /// Join standup, and the answer the host is to give.
    pub(crate) fn join_standup(state: State) -> crate::call_line::Answer {
        join(state, standup(), false, joining());
        let mut asked = asked();
        assert_eq!(asked.len(), 1, "one join asked of the host");
        let asked = asked.remove(0);
        assert_eq!(asked.place, standup());
        assert_eq!(asked.options.muted, Some(true), "no microphone: muted");
        asked.answer
    }

    pub(crate) fn ended_in(state: State) -> Option<String> {
        state.social.call.ended_in(&standup())
    }

    /// In standup's call, on `fake`.
    pub(crate) fn in_call(state: State, fake: &Rc<Fake>) {
        let answer = join_standup(state);
        answer(Ok(fake.joined(Rc::default())));
        assert!(session().is_some(), "in the call");
    }

    #[test]
    fn moved_to_a_channel_not_known_yet_keeps_the_name_it_had() {
        let (state, _app) = window();
        let ui = state.social.call;
        let fake = Fake::new();
        in_call(state, &fake);
        assert_eq!(ui.live.get().unwrap().from.name, "standup");
        fake.move_to("lobby");
        let live = ui.live.get().unwrap();
        assert!(
            live.place.id.ends_with("/channels/lobby"),
            "{}",
            live.place.id
        );
        assert_eq!(live.from.name, "standup", "no channel id for a name");
    }

    #[test]
    fn the_hosts_yes_starts_the_call_and_its_end_lets_it_go() {
        let (state, mut app) = window();
        let ui = state.social.call;
        let fake = Fake::new();
        let answer = join_standup(state);
        assert!(ui.live.with(Option::is_some), "joining shows at once");
        let started = Rc::new(Cell::new(false));
        answer(Ok(fake.joined(started.clone())));
        assert!(started.get());
        let live = ui.live.get().unwrap();
        assert_eq!(
            live.since,
            Some(crate::call_line::InCall::started_at(&*fake))
        );
        assert!(ui.view.with(Option::is_some), "the call is on the stage");

        fake.end(CallEnd::Ended {
            reason: CallEndReason::Declined,
            by: None,
            duration: None,
        });
        app.settle();
        assert!(session().is_none() && ui.live.with(Option::is_none));
        assert_eq!(ended_in(state).as_deref(), Some("They declined the call."));
    }

    #[test]
    fn leaving_while_joining_lets_the_participation_go() {
        let (state, _app) = window();
        let ui = state.social.call;
        let answer = join_standup(state);
        leave(state);
        assert!(ui.live.with(Option::is_none));
        let (started, dropped) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let start = Fake::new().joined(started.clone());
        let flag = DropFlag(dropped.clone());
        let held: Joined = Box::new(move |microphone| {
            let _held = &flag;
            start(microphone)
        });
        answer(Ok(held));
        assert!(!started.get(), "no media started");
        assert!(dropped.get(), "the participation let go");
        assert!(session().is_none() && ui.live.with(Option::is_none));
    }

    #[test]
    fn a_refusal_clears_the_call_and_says_why() {
        let (state, _app) = window();
        let answer = join_standup(state);
        answer(Err("the call is full.".into()));
        assert!(state.social.call.live.with(Option::is_none));
        assert_eq!(
            ended_in(state).as_deref(),
            Some("The call wasn't joined: the call is full.")
        );
    }

    #[test]
    fn a_refusal_after_leaving_is_not_heard() {
        let (state, _app) = window();
        let answer = join_standup(state);
        leave(state);
        answer(Err("the call is full.".into()));
        assert_eq!(ended_in(state), None);
    }

    #[test]
    fn an_answer_to_a_join_left_since_is_not_taken_for_the_next() {
        let (state, _app) = window();
        let ui = state.social.call;
        let first = join_standup(state);
        leave(state);
        let second = join_standup(state);

        // The first join's refusal clears nothing of the second.
        first(Err("the call is full.".into()));
        assert!(ui.live.with(Option::is_some), "still joining the second");
        assert_eq!(ended_in(state), None);

        let fake = Fake::new();
        second(Ok(fake.joined(Rc::default())));
        assert!(session().is_some());
    }

    #[test]
    fn a_yes_to_a_join_left_since_starts_nothing() {
        let (state, _app) = window();
        join(state, standup(), false, joining());
        leave(state);
        join(state, standup(), false, joining());
        let mut answers = asked().into_iter().map(|a| a.answer);
        let (first, second) = (answers.next().unwrap(), answers.next().unwrap());
        let (theirs, stale) = (Fake::new(), Rc::new(Cell::new(false)));
        second(Ok(theirs.joined(Rc::default())));
        first(Ok(Fake::new().joined(stale.clone())));
        assert!(!stale.get(), "the stale yes started nothing");
        let held = session().unwrap();
        assert_eq!(
            Some(held.join),
            state.social.call.live.get().map(|l| l.join)
        );
        assert!(!theirs.left.get());
    }

    #[test]
    fn removing_the_account_leaves_its_call() {
        let (state, _app) = window();
        let fake = Fake::new();
        in_call(state, &fake);
        account_going(state, "someone@else.example", || {});
        assert!(session().is_some(), "another account's going leaves it be");
        state
            .social
            .accounts
            .remove(state, "Ada@ofscp.example".into());
        assert!(fake.left.get(), "the host was told");
        assert!(session().is_none() && state.social.call.live.with(Option::is_none));

        state.social.call.get_ready(standup());
        account_going(state, ADA, || {});
        assert!(
            state.social.call.ready.with(Option::is_none),
            "getting ready stops"
        );
    }

    #[test]
    fn quitting_leaves_the_call_at_the_host() {
        let (state, _app) = window();
        let fake = Fake::new();
        in_call(state, &fake);
        leave_on_quit();
        assert!(fake.left_quitting.get());
    }

    #[test]
    fn a_moderators_action_with_no_engine_says_so() {
        let (state, _app) = window();
        in_call(state, &Fake::new());
        act(state, Act::EndForEveryone);
        assert_eq!(
            state.social.call.refused.get().as_deref(),
            Some(crate::social_said::STOPPED)
        );
    }

    #[test]
    fn a_camera_opened_is_turned_on_in_the_call() {
        let (state, mut app) = window();
        let fake = Fake::new();
        in_call(state, &fake);
        act(state, Act::Camera(true));
        assert_eq!(cameras(), [None]);
        finish_camera();
        app.settle();
        assert!(fake.camera_on.get(), "sent once open");
    }

    #[test]
    fn a_camera_turned_off_while_it_opens_stays_off() {
        let (state, mut app) = window();
        let fake = Fake::new();
        in_call(state, &fake);
        act(state, Act::Camera(true));
        act(state, Act::Camera(false));
        finish_camera();
        app.settle();
        assert!(!fake.camera_on.get(), "off was the last asked");
    }

    #[test]
    fn a_camera_opening_after_its_call_is_not_sent_in_the_next() {
        let (state, mut app) = window();
        let first = Fake::new();
        in_call(state, &first);
        act(state, Act::Camera(true));
        drop(leave(state));
        app.settle();
        let next = Fake::new();
        in_call(state, &next);
        finish_camera();
        app.settle();
        assert!(!next.camera_on.get(), "asked in the call before");
        assert!(!first.camera_on.get());
    }

    #[test]
    fn no_camera_opens_with_no_call() {
        let (state, _app) = window();
        act(state, Act::Camera(true));
        assert!(cameras().is_empty());
    }
}
