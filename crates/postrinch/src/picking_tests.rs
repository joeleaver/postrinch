use postrinch_model::{EmailAddress, ProviderThreadId};

use super::*;

/// Rows named by their thread ids, in one account.
fn rows(ids: &[&str]) -> Vec<RowId> {
    let me = EmailAddress::parse("me@example.org").unwrap();
    ids.iter()
        .map(|id| (me.clone(), ProviderThreadId((*id).into()), None))
        .collect()
}

fn row(id: &str) -> RowId {
    rows(&[id]).remove(0)
}

fn many(ids: &[&str]) -> Settled {
    Settled::Many(rows(ids))
}

const LIST: &[&str] = &["a", "b", "c", "d", "e", "f"];

#[test]
fn the_first_ctrl_click_picks_the_open_row_too() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.toggle(&list, Some(&row("b")), row("d"));
    assert_eq!(s.settled(&list), many(&["b", "d"]));
    s.toggle(&list, None, row("a"));
    assert_eq!(
        s.settled(&list),
        many(&["a", "b", "d"]),
        "in the list's order"
    );
}

#[test]
fn ctrl_click_takes_one_out_down_to_one_then_none() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.toggle(&list, Some(&row("b")), row("d"));
    s.toggle(&list, None, row("b"));
    assert_eq!(
        s.settled(&list),
        Settled::One(row("d")),
        "one left is the open row"
    );
    s.toggle(&list, None, row("d"));
    assert_eq!(s.settled(&list), Settled::Nothing);
}

#[test]
fn ctrl_click_with_nothing_open_picks_one() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.toggle(&list, None, row("c"));
    assert_eq!(s.settled(&list), Settled::One(row("c")));
}

#[test]
fn shift_click_takes_the_range_from_the_open_row_either_way() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.range(&list, Some(&row("e")), row("b"), false);
    assert_eq!(s.settled(&list), many(&["b", "c", "d", "e"]));
    assert_eq!(s.anchor_in(&list), Some(row("e")));
    // Another Shift-click moves the far end, from the same anchor.
    s.range(&list, None, row("f"), false);
    assert_eq!(s.settled(&list), many(&["e", "f"]));
}

#[test]
fn shift_click_extends_from_the_last_ctrl_click() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.toggle(&list, Some(&row("a")), row("c"));
    s.range(&list, None, row("e"), false);
    assert_eq!(s.settled(&list), many(&["c", "d", "e"]), "a range alone");
}

#[test]
fn ctrl_shift_click_adds_the_range() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.toggle(&list, Some(&row("a")), row("b"));
    s.toggle(&list, None, row("d"));
    s.range(&list, None, row("f"), true);
    assert_eq!(s.settled(&list), many(&["a", "b", "d", "e", "f"]));
}

#[test]
fn shift_arrows_grow_and_shrink_the_range_from_the_open_row() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.extend(&list, Some(&row("c")), 1);
    assert_eq!(s.settled(&list), many(&["c", "d"]));
    s.extend(&list, None, 1);
    assert_eq!(s.settled(&list), many(&["c", "d", "e"]));
    s.extend(&list, None, -1);
    s.extend(&list, None, -1);
    assert_eq!(
        s.settled(&list),
        Settled::One(row("c")),
        "back to the open row"
    );
    s.extend(&list, Some(&row("c")), -1);
    assert_eq!(s.settled(&list), many(&["b", "c"]), "and up past it");
}

#[test]
fn shift_arrows_stop_at_the_ends() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.extend(&list, Some(&row("e")), 1);
    s.extend(&list, None, 1);
    s.extend(&list, None, 1);
    assert_eq!(s.settled(&list), many(&["e", "f"]));
}

#[test]
fn shift_arrows_with_nothing_open_do_nothing() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.extend(&list, None, 1);
    assert_eq!(s, Selection::default());
}

#[test]
fn new_mail_moving_a_row_keeps_it_picked() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.range(&list, Some(&row("b")), row("d"), false);
    // New mail: "d" moves to the top and "z" arrives.
    let after = rows(&["z", "d", "a", "b", "c", "e", "f"]);
    assert_eq!(s.settled(&after), many(&["d", "b", "c"]));
}

#[test]
fn a_row_that_leaves_the_list_leaves_the_selection() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.range(&list, Some(&row("b")), row("d"), false);
    let after = rows(&["a", "b", "d", "e", "f"]);
    assert_eq!(s.settled(&after), many(&["b", "d"]));
    let after = rows(&["a", "d", "e", "f"]);
    assert_eq!(s.settled(&after), Settled::One(row("d")));
}

#[test]
fn the_anchor_moves_to_the_nearest_picked_row_when_it_goes() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.toggle(&list, Some(&row("a")), row("c"));
    s.toggle(&list, None, row("e"));
    s.toggle(&list, None, row("c"));
    s.toggle(&list, None, row("c"));
    // Picked a, c, e; the anchor is c, the last clicked.
    assert_eq!(s.anchor_in(&list), Some(row("c")));
    let after = rows(&["a", "b", "d", "e", "f"]);
    assert_eq!(
        s.anchor_in(&after),
        Some(row("e")),
        "the next picked after it"
    );
    let after = rows(&["a", "b", "d", "f"]);
    assert_eq!(s.anchor_in(&after), Some(row("a")), "else the one before");
}

#[test]
fn clearing_lets_go_of_everything() {
    let list = rows(LIST);
    let mut s = Selection::default();
    s.range(&list, Some(&row("a")), row("c"), false);
    assert!(s.is_batch());
    s.clear();
    assert!(!s.is_batch());
    assert_eq!(s.settled(&list), Settled::Nothing);
}
