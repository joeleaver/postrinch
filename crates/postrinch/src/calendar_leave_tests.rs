use postrinch_commands::Happening;
use postrinch_model::{
    CalendarEvent, CalendarInfo, EmailAddress, EventChange, EventDraft, EventProposal, EventWhen,
    Timestamp,
};

use super::Leave;
use crate::appearance::Settings;
use crate::calendar_edit::{Form, saved};
use crate::state::{State, View};

fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

fn h(id: &str) -> Happening {
    let at =
        |s: &str| Timestamp::from_millis(s.parse::<jiff::Timestamp>().unwrap().as_millisecond());
    Happening {
        account: me(),
        event: CalendarEvent {
            id: id.into(),
            calendar: "me@example.org".into(),
            summary: Some(id.into()),
            location: None,
            description: None,
            busy: true,
            when: EventWhen::Times {
                start: at("2026-11-24T09:00:00Z"),
                end: at("2026-11-24T10:00:00Z"),
            },
            organizer: None,
            attendees: Vec::new(),
            guest: false,
            answer: None,
            cancelled: false,
            repeating: false,
            link: None,
            reminders: None,
        },
    }
}

/// A state with "a" open and being changed: its name half retyped.
fn changing() -> State {
    let s = State::with(Settings::default());
    s.open_event(Some(h("a")));
    s.edit_event(&h("a"));
    s.edit_form(|f| f.summary = "a, moved".into());
    s
}

fn open_id(s: State) -> Option<String> {
    s.calendar
        .open
        .with(|o| o.as_ref().map(|h| h.event.id.clone()))
}

fn asked(s: State) -> bool {
    s.calendar.leaving.with(Option::is_some)
}

fn summary(s: State) -> Option<String> {
    s.calendar
        .editing
        .with(|e| e.as_ref().map(|f| f.summary.clone()))
}

#[test]
fn opening_another_event_keeps_the_change_and_asks() {
    let s = changing();
    s.open_event(Some(h("b")));
    assert_eq!(
        summary(s).as_deref(),
        Some("a, moved"),
        "the change is kept"
    );
    assert_eq!(open_id(s).as_deref(), Some("a"));
    assert!(asked(s), "and the person is asked");
}

#[test]
fn keep_editing_leaves_the_form_as_it_was() {
    let s = changing();
    s.open_event(Some(h("b")));
    s.keep_editing();
    assert!(!asked(s));
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
    assert_eq!(open_id(s).as_deref(), Some("a"));
}

#[test]
fn discarding_drops_the_change_and_does_what_was_asked() {
    let s = changing();
    s.open_event(Some(h("b")));
    s.drop_edit();
    assert!(!asked(s));
    assert_eq!(summary(s), None);
    assert_eq!(open_id(s).as_deref(), Some("b"));
}

/// The editor's Cancel asks too, and dropping the change shows the event
/// it was changing again.
#[test]
fn cancel_with_a_change_asks_first() {
    let s = changing();
    s.cancel_edit();
    assert!(asked(s), "Cancel would lose the change");
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
    s.drop_edit();
    assert!(!asked(s));
    assert_eq!(summary(s), None, "the form closed");
    assert_eq!(open_id(s).as_deref(), Some("a"), "the event shows again");
}

#[test]
fn cancel_with_nothing_changed_closes_at_once() {
    let s = State::with(Settings::default());
    s.open_event(Some(h("a")));
    s.edit_event(&h("a"));
    s.cancel_edit();
    assert!(!asked(s));
    assert_eq!(summary(s), None);
    assert_eq!(open_id(s).as_deref(), Some("a"));
}

#[test]
fn a_form_left_as_it_opened_goes_without_asking() {
    let s = State::with(Settings::default());
    s.edit_event(&h("a"));
    s.edit_form(|f| f.summary = "typed".into());
    s.edit_form(|f| f.summary = "a".into());
    s.open_event(Some(h("b")));
    assert!(!asked(s), "nothing would be lost");
    assert_eq!(summary(s), None);
    assert_eq!(open_id(s).as_deref(), Some("b"));
}

#[test]
fn a_reminder_s_event_asks_once_loaded() {
    let s = changing();
    s.load_calendar(|_| {});
    s.calendar.pending.set(Some((me(), "b".into())));
    s.calendar.happenings.set(vec![h("a"), h("b")]);
    assert_eq!(s.calendar.pending.get(), None, "found");
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
    assert!(asked(s));
    s.drop_edit();
    assert_eq!(open_id(s).as_deref(), Some("b"));
}

#[test]
fn a_calendar_s_sharing_asks_first() {
    let s = changing();
    s.open_calendar_panel(&me(), "me@example.org");
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
    assert_eq!(s.panel.open.get(), None);
    assert_eq!(
        s.calendar.leaving.get(),
        Some(Leave::Panel(me(), "me@example.org".into()))
    );
}

#[test]
fn a_new_event_asks_first() {
    let s = changing();
    s.calendar.calendars.set(vec![(
        me(),
        CalendarInfo {
            id: "me@example.org".into(),
            name: "Me".into(),
            color: None,
            primary: true,
            writable: true,
            role: Default::default(),
            shown: true,
            reminders: Default::default(),
            time_zone: Default::default(),
        },
    )]);
    s.new_event();
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
    s.drop_edit();
    assert_eq!(summary(s).as_deref(), Some(""), "the new event's form");
    assert_eq!(open_id(s), None);
}

#[test]
fn an_agent_s_changes_ask_first() {
    let s = changing();
    let draft = EventDraft::of(&h("c").event, &me());
    let made = Timestamp::from_millis(0);
    let p = |id, change| EventProposal {
        id,
        change,
        agent: "Helper".into(),
        reason: None,
        made,
    };
    s.open_event_proposal(&me(), &p(1, EventChange::Save { event: None, draft }));
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
    assert!(matches!(s.calendar.leaving.get(), Some(Leave::Edit { .. })));
    s.keep_editing();
    let delete = EventChange::Delete {
        calendar: "me@example.org".into(),
        event: "b".into(),
        summary: None,
        when: h("b").event.when,
    };
    s.open_event_proposal(&me(), &p(2, delete));
    assert_eq!(
        summary(s).as_deref(),
        Some("a, moved"),
        "kept till it loads"
    );
}

#[test]
fn changing_mode_day_or_stretch_keeps_the_form() {
    let s = changing();
    s.view.set(View::Mail);
    s.view.set(View::Calendar);
    s.calendar_go("2027-01-04".parse().unwrap(), None);
    s.calendar_step(true);
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
    assert!(!asked(s));
}

#[test]
fn a_save_that_ends_once_its_form_is_left_leaves_the_next_be() {
    let s = changing();
    let left = s.calendar.editing.get().unwrap().opening;
    s.open_event(Some(h("b")));
    s.drop_edit();
    s.edit_event(&h("b"));
    let mut editing = s.calendar.editing.get();
    saved(&mut editing, left, Ok(()));
    saved(&mut editing, left, Err("refused".into()));
    assert_eq!(
        editing,
        s.calendar.editing.get(),
        "the form for b is untouched"
    );
    let now = editing.as_ref().unwrap().opening;
    saved(&mut editing, now, Err("refused".into()));
    assert_eq!(editing.as_ref().unwrap().error.as_deref(), Some("refused"));
    saved(&mut editing, now, Ok(()));
    assert_eq!(editing, None);
}

#[test]
fn saving_while_asked_does_what_was_asked() {
    let s = changing();
    s.watch_leaving();
    s.open_event(Some(h("b")));
    assert!(asked(s));
    s.calendar.editing.set(None);
    assert!(!asked(s));
    assert_eq!(open_id(s).as_deref(), Some("b"));
}

#[test]
fn only_what_the_person_did_counts_as_a_change() {
    let mut f = Form::of(&h("a"), &jiff::tz::TimeZone::UTC);
    assert!(!f.unsaved());
    f.error = Some("Give it a name.".into());
    f.proposal = Some(EventProposal {
        id: 1,
        change: EventChange::Delete {
            calendar: "me@example.org".into(),
            event: "a".into(),
            summary: None,
            when: h("a").event.when,
        },
        agent: "Helper".into(),
        reason: None,
        made: Timestamp::from_millis(0),
    });
    assert!(!f.unsaved(), "an error or a proposal is not the person's");
    f.busy = true;
    assert!(f.unsaved(), "a save on its way");
    f.busy = false;
    f.all_day = true;
    assert!(f.unsaved());
}

#[test]
fn a_dragged_event_s_new_time_is_a_change() {
    let tz = jiff::tz::TimeZone::UTC;
    let at =
        |s: &str| Timestamp::from_millis(s.parse::<jiff::Timestamp>().unwrap().as_millisecond());
    let later = EventWhen::Times {
        start: at("2026-11-24T15:00:00Z"),
        end: at("2026-11-24T16:00:00Z"),
    };
    let form = Form::moved(&h("a"), later, &tz);
    assert_eq!(form.from, "15:00");
    assert!(form.unsaved(), "leaving would lose the move");
    assert!(!Form::moved(&h("a"), h("a").event.when, &tz).unsaved());
}

#[test]
fn a_save_that_fails_while_asked_keeps_the_form() {
    // Untouched but saving: only the save on its way makes it unsaved.
    let s = State::with(Settings::default());
    s.watch_leaving();
    s.open_event(Some(h("a")));
    s.edit_event(&h("a"));
    s.edit_form(|f| f.busy = true);
    s.open_event(Some(h("b")));
    assert!(asked(s));
    s.calendar.editing.update(|e| {
        let f = e.as_mut().unwrap();
        f.busy = false;
        f.error = Some("refused".into());
    });
    assert!(asked(s), "still asking");
    let error = s
        .calendar
        .editing
        .with(|e| e.as_ref().and_then(|f| f.error.clone()));
    assert_eq!(
        error.as_deref(),
        Some("refused"),
        "the form stays, saying why"
    );
}

/// "a" dragged an hour later.
fn an_hour_later() -> crate::calendar_drag::Moving {
    crate::calendar_drag::Moving {
        minutes: 60,
        days: 0,
        stretch: false,
        across: 0.0,
    }
}

/// Where the form would save "a", read as the drag reads it.
fn form_when(s: State) -> EventWhen {
    let tz = jiff::tz::TimeZone::system();
    s.calendar
        .editing
        .with(|e| e.as_ref().unwrap().draft(&tz).unwrap().when)
}

#[test]
fn dragging_the_event_being_changed_moves_the_form_too() {
    let s = changing();
    s.drop_event(h("a"), an_hour_later());
    let tz = jiff::tz::TimeZone::system();
    let later = crate::calendar_drag::moved(h("a").event.when, an_hour_later(), &tz);
    assert_eq!(form_when(s), later, "Save writes the new time");
    assert_eq!(summary(s).as_deref(), Some("a, moved"), "and the change");
    assert!(!asked(s));
    assert!(
        s.error.shown().is_none(),
        "no save of its own to race the form's"
    );
}

#[test]
fn dragging_it_with_guests_keeps_the_form_s_changes() {
    let s = State::with(Settings::default());
    let mut a = h("a");
    a.event.attendees.push(postrinch_model::Attendee {
        mailbox: postrinch_model::Mailbox {
            name: None,
            address: EmailAddress::parse("ada@example.org").unwrap(),
        },
        answer: None,
    });
    s.open_event(Some(a.clone()));
    s.edit_event(&a);
    s.edit_form(|f| f.notes = "Bring the slides".into());
    s.drop_event(a.clone(), an_hour_later());
    let tz = jiff::tz::TimeZone::system();
    assert_eq!(
        form_when(s),
        crate::calendar_drag::moved(a.event.when, an_hour_later(), &tz)
    );
    let notes = s
        .calendar
        .editing
        .with(|e| e.as_ref().unwrap().notes.clone());
    assert_eq!(notes, "Bring the slides");
    assert!(!asked(s), "nothing to choose between");
}

#[test]
fn dragging_it_while_its_save_is_on_its_way_leaves_it() {
    let s = changing();
    s.edit_form(|f| f.busy = true);
    s.drop_event(h("a"), an_hour_later());
    assert_eq!(form_when(s), h("a").event.when, "the save goes as asked");
    assert!(s.error.shown().is_none(), "and no move of its own races it");
}

#[test]
fn dragging_another_event_leaves_the_form_be() {
    let s = changing();
    s.drop_event(h("b"), an_hour_later());
    assert_eq!(form_when(s), h("a").event.when);
    assert_eq!(summary(s).as_deref(), Some("a, moved"));
}
