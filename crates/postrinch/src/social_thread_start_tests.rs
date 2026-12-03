use super::*;

const PAGE: Answer = Answer::Page {
    shown: 3,
    more: true,
};

#[test]
fn a_page_with_the_start_ends_the_look() {
    assert_eq!(step(PAGE, 0, true), Step::Found);
    let last = Answer::Page {
        shown: 0,
        more: false,
    };
    assert_eq!(
        step(last, 4, true),
        Step::Found,
        "even the history's last page"
    );
}

#[test]
fn pages_without_it_go_on_up_to_the_most_one_press_fetches() {
    assert_eq!(step(PAGE, 0, false), Step::Again);
    assert_eq!(step(PAGE, PAGES - 2, false), Step::Again);
    assert_eq!(step(PAGE, PAGES - 1, false), Step::Stop(Seeking::NotYet));
}

#[test]
fn the_beginning_reached_without_it_says_it_is_gone() {
    let last = Answer::Page {
        shown: 2,
        more: false,
    };
    assert_eq!(step(last, 0, false), Step::Stop(Seeking::Gone));
}

#[test]
fn a_failure_stops_saying_whether_to_try_again() {
    for retry in [true, false] {
        assert_eq!(
            step(Answer::Failed { retry }, 3, false),
            Step::Stop(Seeking::Failed { retry })
        );
    }
}
