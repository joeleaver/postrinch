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
