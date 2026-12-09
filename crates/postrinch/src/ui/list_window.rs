//! Which rows of the thread list are built: those in view and a few either
//! side, so a list of thousands costs what a screenful does. Every row is
//! [`ROW_HEIGHT`] tall (style.rs fixes it), so the rows not built are
//! stood in for by space of their height above and below the ones that
//! are, and the list scrolls as if all of them were there.

use std::ops::Range;

/// A row's height, in pixels, border included: `.row` in style.rs.
pub(crate) const ROW_HEIGHT: f64 = 95.0;

/// Rows built past each edge of the view, so a short scroll shows rows
/// already there.
const OVERSCAN: usize = 6;

/// The view's height taken before the list has been laid out: taller than
/// any screen, so the first frame is never short of rows.
const UNMEASURED: f64 = 2_400.0;

/// The rows to build, of `len`, for a list scrolled to `scroll` showing
/// `view` pixels (0 before it is laid out).
pub(crate) fn span(len: usize, scroll: f64, view: f64) -> Range<usize> {
    let view = if view > 0.0 { view } else { UNMEASURED };
    let scroll = scroll.max(0.0);
    let first = (scroll / ROW_HEIGHT).floor() as usize;
    let last = ((scroll + view) / ROW_HEIGHT).ceil() as usize;
    let end = last.saturating_add(OVERSCAN).min(len);
    // Against `end` too: a list scrolled far down and then replaced by a
    // short one is still scrolled there until layout clamps it.
    let start = first.saturating_sub(OVERSCAN).min(end);
    start..end
}

/// Where to scroll a list scrolled to `scroll`, showing `view` pixels, so
/// row `place` is wholly in view, moving as little as it can; `None` when
/// it already is.
pub(crate) fn reveal(place: usize, scroll: f64, view: f64) -> Option<f64> {
    let top = place as f64 * ROW_HEIGHT;
    let bottom = top + ROW_HEIGHT;
    if top < scroll {
        Some(top)
    } else if bottom > scroll + view {
        // A view shorter than a row shows the row's top.
        Some((bottom - view).min(top))
    } else {
        None
    }
}

/// A height in pixels, as a style.
pub(crate) fn height(rows: usize) -> String {
    format!("height: {}px", rows as f64 * ROW_HEIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_builds_a_screenful_and_a_few_either_side() {
        let view = 10.0 * ROW_HEIGHT;
        assert_eq!(span(2_000, 0.0, view), 0..10 + OVERSCAN);
        let at = 500.0 * ROW_HEIGHT + 3.0;
        assert_eq!(
            span(2_000, at, view),
            500 - OVERSCAN..511 + OVERSCAN,
            "the row cut by the top and the one cut by the bottom are both built"
        );
        assert_eq!(
            span(2_000, 1_995.0 * ROW_HEIGHT, view),
            1_995 - OVERSCAN..2_000
        );
    }

    #[test]
    fn a_list_not_laid_out_yet_builds_more_than_a_screen_holds() {
        let built = span(2_000, 0.0, 0.0);
        assert!(built.len() as f64 * ROW_HEIGHT >= UNMEASURED);
        assert!(built.len() < 60, "but not the whole list: {built:?}");
        assert_eq!(span(3, 0.0, 0.0), 0..3);
    }

    #[test]
    fn a_list_scrolled_past_its_end_builds_nothing_and_does_not_panic() {
        assert_eq!(span(5, 10_000.0 * ROW_HEIGHT, 700.0), 5..5);
        assert_eq!(span(0, 0.0, 700.0), 0..0);
    }

    #[test]
    fn revealing_a_row_scrolls_as_little_as_it_can() {
        let view = 10.0 * ROW_HEIGHT;
        let scroll = 20.0 * ROW_HEIGHT;
        assert_eq!(reveal(25, scroll, view), None, "already in view");
        assert_eq!(
            reveal(19, scroll, view),
            Some(19.0 * ROW_HEIGHT),
            "to the top"
        );
        assert_eq!(
            reveal(30, scroll, view),
            Some(21.0 * ROW_HEIGHT),
            "to the bottom"
        );
        assert_eq!(reveal(0, 0.0, 0.5 * ROW_HEIGHT), Some(0.0));
    }
}
