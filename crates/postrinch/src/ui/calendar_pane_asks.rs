//! What the calendar pane asks before it stops sharing a calendar with
//! someone (a row's ×) or takes a calendar shared with the account off its
//! calendars (Remove from my calendars): neither is taken back by a click.

use std::rc::Rc;

use postrinch_model::{CalendarShare, ShareWho};
use rinch::prelude::*;

use crate::calendar_panel::PanelAsk;
use crate::state::State;
use crate::ui::ask::{Ask, ask};

/// Who a share is with, inside a sentence.
fn with_whom(share: &CalendarShare) -> String {
    match &share.who {
        ShareWho::Person(a) | ShareWho::Group(a) => a.clone(),
        ShareWho::Domain(d) => format!("everyone at {d}"),
        ShareWho::Anyone => "anyone (it is public)".to_owned(),
    }
}

/// The question's title, hint and red button, for `ask` over the calendar
/// named `calendar`.
pub(crate) fn says(ask: &PanelAsk, calendar: &str) -> (String, String, &'static str) {
    let name = format!("\u{201c}{calendar}\u{201d}");
    match ask {
        PanelAsk::Stop(share) => (
            format!("Stop sharing {name} with {}?", with_whom(share)),
            match &share.who {
                ShareWho::Person(_) | ShareWho::Group(_) => {
                    "They no longer see it. Sharing it again later emails them again."
                }
                ShareWho::Domain(_) => "It is no longer shared with everyone there.",
                ShareWho::Anyone => "It is no longer public.",
            }
            .to_owned(),
            "Stop sharing",
        ),
        PanelAsk::Remove => (
            format!("Remove {name} from your calendars?"),
            "Its events no longer show here. The calendar stays with its owner.".to_owned(),
            "Remove",
        ),
    }
}

/// The name of the calendar open in the pane.
fn open_name(state: State) -> String {
    let Some((account, id)) = state.panel.open.get() else {
        return String::new();
    };
    state.calendar.calendars.with(|all| {
        all.iter()
            .find(|(a, c)| *a == account && c.id == id)
            .map(|(_, c)| c.name.clone())
            .unwrap_or(id)
    })
}

#[component]
pub fn calendar_pane_asks(state: State) -> NodeHandle {
    let asking = state.panel.asking;
    let read = move |which: fn((String, String, &'static str)) -> String| {
        asking
            .get()
            .map(|a| which(says(&a, &open_name(state))))
            .unwrap_or_default()
    };
    ask(
        __scope,
        "calendar-pane-question",
        Ask {
            asking: Rc::new(move || asking.with(Option::is_some)),
            title: Rc::new(move || read(|s| s.0)),
            hint: Rc::new(move || read(|s| s.1)),
            keep: "Cancel",
            act: Rc::new(move || read(|s| s.2.to_owned())),
            cancel: Rc::new(move || asking.set(None)),
            confirm: Rc::new(move || state.confirm_panel_ask()),
        },
    )
}

#[cfg(test)]
mod tests {
    use postrinch_model::{CalendarInfo, CalendarRole, EmailAddress};
    use rinch::testing::TestApp;

    use super::*;
    use crate::appearance::Settings;
    use crate::calendar_panel::Sharing;

    fn me() -> EmailAddress {
        EmailAddress::parse("me@example.org").unwrap()
    }

    fn calendar(id: &str, name: &str) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            name: name.into(),
            color: None,
            primary: false,
            writable: true,
            role: CalendarRole::Owner,
            shown: true,
            time_zone: None,
            reminders: Vec::new(),
        }
    }

    /// The pane over "Work", shared with ada, and its questions.
    fn window() -> (State, TestApp) {
        let state = State::with(Settings::default());
        let mut app = TestApp::builder(move |__scope| {
            state.watch_calendar_panel();
            rsx! {
                div {
                    style { {crate::ui::style::CSS} }
                    {crate::ui::calendar_pane::calendar_pane(__scope, state)}
                    {calendar_pane_asks(__scope, state)}
                }
            }
        })
        .theme(rinch::ThemeProviderProps::default())
        .size(1000, 700)
        .mount();
        state.calendar.calendars.set(vec![
            (me(), calendar("work", "Work")),
            (me(), calendar("home", "Home")),
        ]);
        state.panel.open.set(Some((me(), "work".into())));
        app.settle();
        state
            .panel
            .sharing
            .set(Sharing::Shares(vec![share(ShareWho::Person(
                "ada@example.org".into(),
            ))]));
        app.settle();
        (state, app)
    }

    #[test]
    fn stopping_a_share_asks_and_cancel_keeps_it() {
        let (state, mut app) = window();
        assert!(app.query(".calendar-pane-question .dialog").is_none());
        app.click_on(".cal-share-stop");
        app.settle();
        assert_eq!(
            app.text(".calendar-pane-question .dialog-title"),
            "Stop sharing \u{201c}Work\u{201d} with ada@example.org?"
        );
        let buttons = app.query_all(".calendar-pane-question .dialog-actions button");
        assert_eq!(buttons.len(), 2);
        assert!(
            app.bounds(&buttons[1]).x > app.bounds(&buttons[0]).x,
            "Stop sharing is rightmost"
        );
        assert!(!state.panel.busy.get(), "nothing asked of Google yet");
        app.click_on(&buttons[0]);
        app.settle();
        assert!(app.query(".calendar-pane-question .dialog").is_none());
        assert!(state.panel.asking.with(Option::is_none));
        assert!(state.panel.error.with(Option::is_none), "nothing was tried");
    }

    /// Stop sharing in the question asks Google (here, with no sync, it
    /// fails and says so); Remove does the same for a calendar shared with
    /// the account.
    #[test]
    fn confirming_does_what_was_asked() {
        let (state, mut app) = window();
        app.click_on(".cal-share-stop");
        app.settle();
        let buttons = app.query_all(".calendar-pane-question .dialog-actions button");
        app.click_on(&buttons[1]);
        app.settle();
        assert!(app.query(".calendar-pane-question .dialog").is_none());
        assert!(
            state.panel.error.with(Option::is_some),
            "the stop was tried"
        );

        state.panel.error.set(None);
        state.ask_panel(PanelAsk::Remove);
        app.settle();
        assert_eq!(
            app.text(".calendar-pane-question .dialog-title"),
            "Remove \u{201c}Work\u{201d} from your calendars?"
        );
        let buttons = app.query_all(".calendar-pane-question .dialog-actions button");
        app.click_on(&buttons[1]);
        app.settle();
        assert!(state.panel.asking.with(Option::is_none));
        assert!(
            state.panel.error.with(Option::is_some),
            "the removal was tried"
        );
    }

    /// A question about one calendar goes when another opens.
    #[test]
    fn another_calendar_opening_drops_the_question() {
        let (state, mut app) = window();
        app.click_on(".cal-share-stop");
        app.settle();
        assert!(state.panel.asking.with(Option::is_some));
        state.panel.open.set(Some((me(), "home".into())));
        app.settle();
        assert!(state.panel.asking.with(Option::is_none));
        assert!(app.query(".calendar-pane-question .dialog").is_none());
    }

    fn share(who: ShareWho) -> CalendarShare {
        CalendarShare {
            rule: "user:ada@example.org".into(),
            who,
            role: CalendarRole::Reader,
        }
    }

    #[test]
    fn the_questions_name_the_calendar_and_whom() {
        let stop = PanelAsk::Stop(share(ShareWho::Person("ada@example.org".into())));
        let (title, _, act) = says(&stop, "Work");
        assert_eq!(
            title,
            "Stop sharing \u{201c}Work\u{201d} with ada@example.org?"
        );
        assert_eq!(act, "Stop sharing");
        let public = PanelAsk::Stop(share(ShareWho::Anyone));
        assert!(says(&public, "Work").0.contains("anyone (it is public)"));
        let (title, _, act) = says(&PanelAsk::Remove, "Ada's");
        assert_eq!(title, "Remove \u{201c}Ada's\u{201d} from your calendars?");
        assert_eq!(act, "Remove");
    }
}
