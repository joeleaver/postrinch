//! The stream across midnight, laid out in a window of its own: a day's
//! heading that says "Today" one night says "Yesterday" or its date the
//! next morning, and what comes after it must still come after it.

use jiff::Zoned;
use jiff::tz::{Offset, TimeZone};
use postrinch_commands::SocialItem;

use super::row_id;
use crate::dates::set_now;
use crate::social_stream_shown::{Row, Shown};
use crate::social_test_world::{ADA, GENERAL, message};
use crate::ui::social_test_window::Window;

const SETH: &str = "seth@far.example";

/// A moment of the person's day, eight hours behind UTC.
fn local(at: &str) -> Zoned {
    let tz = TimeZone::fixed(Offset::constant(-8));
    at.parse::<jiff::civil::DateTime>()
        .unwrap()
        .to_zoned(tz)
        .unwrap()
}

fn said(id: &str, author: &str, at: &str, posted: bool) -> Shown {
    Shown {
        item: SocialItem {
            message: message(GENERAL, id, author, local(at).timestamp().as_millisecond()),
            posted,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        },
        html: format!("<p>{id}</p>"),
        place: None,
        media: Vec::new(),
        answering: None,
    }
}

/// The test's clock, given back when the test ends, however it ends.
struct Clock;

impl Clock {
    fn at(at: &str) -> Self {
        set_now(Some(local(at)));
        Self
    }

    fn go_to(&self, at: &str) {
        set_now(Some(local(at)));
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        set_now(None);
    }
}

fn y(w: &Window, s: &Shown) -> f32 {
    let row = Row::Message {
        shown: Box::new(s.clone()),
        cont: false,
    };
    w.app.bounds(format!("#{}", row_id(&row)).as_str()).y
}

/// Joe's morning (v0.1.43): a message came on Friday night, shown under
/// "Today"; on Monday he wrote his first, which was shown above it, as
/// much while it was being sent as once its provider had it.
#[test]
fn what_is_written_the_morning_after_comes_after_what_came_overnight() {
    let clock = Clock::at("2026-12-05T21:30");
    let before = said("m1", SETH, "2026-12-03T21:14", true);
    let overnight = said("m2", SETH, "2026-12-05T21:24", true);
    let mut w = Window::open(vec![before.clone(), overnight.clone()]);
    clock.go_to("2026-12-07T07:08");
    let sending = said("c1", ADA, "2026-12-07T07:07", false);
    w.show(vec![before.clone(), overnight.clone(), sending.clone()]);
    assert!(
        y(&w, &overnight) < y(&w, &sending),
        "while it is sent: {} above {}",
        y(&w, &sending),
        y(&w, &overnight)
    );
    let posted = said("m3", ADA, "2026-12-07T07:07", true);
    w.show(vec![before, overnight.clone(), posted.clone()]);
    assert!(
        y(&w, &overnight) < y(&w, &posted),
        "once posted: {} above {}",
        y(&w, &posted),
        y(&w, &overnight)
    );
}
