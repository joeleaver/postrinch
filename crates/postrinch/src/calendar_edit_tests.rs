use super::*;

fn form() -> Form {
    let mut f = Form::new(
        EmailAddress::parse("me@example.org").unwrap(),
        "me@example.org".into(),
        "2026-11-25".parse().unwrap(),
    );
    f.summary = "Walkthrough".into();
    f
}

#[test]
fn google_s_html_notes_are_edited_as_text_and_kept_when_untouched() {
    let html = "<p><b>Agenda</b></p><p><a href=\"https://meet.example/x\">Join</a></p>";
    let mut d = form().draft(&TimeZone::UTC).unwrap();
    d.description = html.into();
    let account = EmailAddress::parse("me@example.org").unwrap();
    let mut f = Form::of_draft(account, Some("e1".into()), d, &TimeZone::UTC);
    assert!(!f.notes.contains('<'), "{}", f.notes);
    assert!(f.notes.contains("Agenda"));
    // Untouched, Google gets its HTML back; changed, the new text.
    assert_eq!(f.draft(&TimeZone::UTC).unwrap().description, html);
    f.notes.push_str("\nBring the slides");
    let changed = f.draft(&TimeZone::UTC).unwrap().description;
    assert!(changed.ends_with("Bring the slides") && !changed.contains('<'));
}

#[test]
fn reads_times_days_and_guests() {
    let mut f = form();
    f.from = "14:00".into();
    f.to = "15:30".into();
    f.guests = "Ada <ada@example.org>, bob@example.org".into();
    let d = f.draft(&TimeZone::UTC).unwrap();
    let EventWhen::Times { start, end } = d.when else {
        panic!()
    };
    assert_eq!(end.as_millis() - start.as_millis(), 90 * 60_000);
    assert_eq!(d.guests.len(), 2);
    assert!(f.tells());

    // Past midnight.
    f.from = "23:00".into();
    f.to = "01:00".into();
    let EventWhen::Times { start, end } = f.draft(&TimeZone::UTC).unwrap().when else {
        panic!()
    };
    assert_eq!(end.as_millis() - start.as_millis(), 2 * 3_600_000);

    f.all_day = true;
    f.last_day = "2026-11-27".into();
    let EventWhen::Days { first, last } = f.draft(&TimeZone::UTC).unwrap().when else {
        panic!()
    };
    assert_eq!((first.day, last.day), (25, 27));
}

#[test]
fn says_what_is_wrong() {
    let mut f = form();
    f.summary = " ".into();
    assert!(f.draft(&TimeZone::UTC).unwrap_err().contains("name"));
    f.summary = "x".into();
    f.day = "tomorrow".into();
    assert!(f.draft(&TimeZone::UTC).unwrap_err().contains("2026-11-25"));
    f.day = "2026-11-25".into();
    f.from = "2pm".into();
    assert!(f.draft(&TimeZone::UTC).unwrap_err().contains("14:00"));
    f.from = "14:00".into();
    f.all_day = true;
    f.last_day = "2026-11-20".into();
    assert!(f.draft(&TimeZone::UTC).unwrap_err().contains("before"));
}
