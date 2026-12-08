use super::*;

fn person(name: Option<&str>, address: &str) -> PersonEntry {
    PersonEntry {
        address: address.into(),
        name: name.map(Into::into),
    }
}

#[test]
fn the_address_typed_is_after_the_last_separator() {
    assert_eq!(typing(""), "");
    assert_eq!(typing("ma"), "ma");
    assert_eq!(typing("Ana <ana@ruiz.example>, ma"), "ma");
    assert_eq!(typing("ana@ruiz.example;  Mary O"), "Mary O");
    // A comma inside quotes or brackets is part of the name.
    assert_eq!(typing("\"Ruiz, Ana\" <ana@ruiz.example>"), "");
    assert_eq!(typing("\"Ruiz, An"), "\"Ruiz, An");
    // Nothing after a separator, or an address written out in full.
    assert_eq!(typing("ana@ruiz.example, "), "");
    assert_eq!(typing("Ana <ana@r"), "");
}

#[test]
fn picking_writes_name_and_address_and_a_comma_for_the_next() {
    let mary = person(Some("Mary Okafor"), "mary@harbor.example");
    assert_eq!(pick("ma", &mary), "Mary Okafor <mary@harbor.example>, ");
    assert_eq!(
        pick("Ana <ana@ruiz.example>, ma", &mary),
        "Ana <ana@ruiz.example>, Mary Okafor <mary@harbor.example>, "
    );
    assert_eq!(
        pick("ana@ruiz.example;ma", &mary),
        "ana@ruiz.example, Mary Okafor <mary@harbor.example>, "
    );
    let bare = person(None, "mailroom@print.example");
    assert_eq!(pick("mail", &bare), "mailroom@print.example, ");
    // A name with a comma is quoted, so the line still reads.
    let quoted = person(Some("Ruiz, Ana"), "ana@ruiz.example");
    let line = pick("ru", &quoted);
    assert_eq!(
        parse_mailboxes(&line).unwrap()[0].name.as_deref(),
        Some("Ruiz, Ana")
    );
}

#[test]
fn the_addresses_on_a_line_leave_out_the_one_typed() {
    assert_eq!(
        on_line("Ana <Ana@Ruiz.example>, bob@b.example, ma"),
        ["ana@ruiz.example", "bob@b.example"]
    );
    assert_eq!(on_line("bob@b.example, "), ["bob@b.example"]);
    // What does not read is not on it.
    assert_eq!(
        on_line("not an address, bob@b.example, "),
        ["bob@b.example"]
    );
    // The last address is the one being typed until a separator follows;
    // on another line, it is on it.
    assert!(on_line("bob@b.example").is_empty());
    assert_eq!(
        all_on_line("ana@ruiz.example; bob@b.example"),
        ["ana@ruiz.example", "bob@b.example"]
    );
    assert!(on_line("").is_empty());
}

#[test]
fn a_paste_puts_in_more_than_one_character_at_once() {
    assert!(!pasted("ma", "mar"));
    assert!(!pasted("mar", "ma"));
    assert!(!pasted("", "a"));
    assert!(!pasted("abc", "abd"), "a letter replaced");
    assert!(pasted("", "ana@ruiz.example"));
    assert!(pasted("Ana, ", "Ana, bob@b.example"));
    assert!(pasted("one two", "one bob@b.example two"));
    assert!(pasted("selected", "xy"), "a selection replaced");
}

#[test]
fn a_pasted_list_is_tidied() {
    assert_eq!(
        tidy(
            "Ana Ruiz <ana@ruiz.example>; alex@harbor.example priya@north.example  amin@h.example"
        ),
        "Ana Ruiz <ana@ruiz.example>, alex@harbor.example, priya@north.example, amin@h.example"
    );
    assert_eq!(
        tidy("a@x.example,b@y.example;;"),
        "a@x.example, b@y.example"
    );
    assert_eq!(
        tidy("Ana <ana@ruiz.example> bob@b.example"),
        "Ana <ana@ruiz.example>, bob@b.example"
    );
    // Names keep their spaces, quoted or not.
    assert_eq!(
        tidy("Mary Okafor <m@h.example>"),
        "Mary Okafor <m@h.example>"
    );
    assert_eq!(
        tidy("\"Ruiz, Ana\" <ana@ruiz.example>, Mary"),
        "\"Ruiz, Ana\" <ana@ruiz.example>, Mary"
    );
    assert_eq!(tidy(""), "");
    assert_eq!(
        tidy("a@x.example b@y.example A@x.example"),
        "a@x.example, b@y.example",
        "each address once"
    );
    // What it writes reads.
    let tidied = tidy("a@x.example b@y.example\tc@z.example");
    assert_eq!(parse_mailboxes(&tidied).unwrap().len(), 3);
}
