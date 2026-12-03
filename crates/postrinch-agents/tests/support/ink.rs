//! Fonts for the agents' server in tests.

use std::ops::Range;
use std::sync::Arc;

use postrinch_rules::visible::Ink;

/// Faces that draw every character but spaces with ink.
pub struct Inked;

impl Ink for Inked {
    fn inkless(&self, text: &str) -> Vec<Range<usize>> {
        text.char_indices()
            .filter(|(_, c)| c.is_whitespace())
            .map(|(at, c)| at..at + c.len_utf8())
            .collect()
    }
}

/// The server's ink: [`Inked`].
pub fn inked() -> Arc<dyn Ink> {
    Arc::new(Inked)
}
