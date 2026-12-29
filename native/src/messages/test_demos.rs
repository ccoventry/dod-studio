//! What the activity log says about the demos DoD Studio's own tests made
//! (#2135, `test_demos.rs`).

use crate::utils::plural::counted;
use std::fmt::Display;

/// How to list them after all.
const HOW_TO_SHOW: &str =
    "named dstest_ or in a dstest folder; Configuration > Pipeline > Show Test Demos lists them";

/// A scan of `place` (a folder, or words for several) left `count` out.
pub fn left_out(count: usize, place: impl Display) -> String {
    format!(
        "[test demos] left {} out of {place} ({HOW_TO_SHOW})",
        counted(count, "test demo", "test demos")
    )
}

/// The "Show Test Demos" setting changed.
pub fn shown_turned(shown: bool) -> &'static str {
    if shown {
        "[settings] Show Test Demos on: folder scans list the demos DoD Studio's own tests made"
    } else {
        "[settings] Show Test Demos off: folder scans leave out the demos DoD Studio's own tests made"
    }
}

#[cfg(test)]
mod tests {
    use super::left_out;

    #[test]
    fn the_line_counts_them_and_says_how_to_list_them() {
        let line = left_out(1, "D:/demos");
        assert!(line.starts_with("[test demos] left 1 test demo out of D:/demos ("));
        assert!(line.contains("Show Test Demos"));
        assert!(left_out(3, "2 folders").contains("left 3 test demos out of 2 folders"));
    }
}
