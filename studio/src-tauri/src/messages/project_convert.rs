//! Errors of switching a `.json` project to `.dodstudio` (`project_convert.rs`).

use std::fmt::Display;

/// The file is not a `.json` project, so nothing was renamed.
pub fn not_a_json_project(path: impl Display) -> String {
    format!("{path} is not a .json project, so it was not switched to .dodstudio")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_keeps_its_wording() {
        assert_eq!(
            not_a_json_project("a.txt"),
            "a.txt is not a .json project, so it was not switched to .dodstudio"
        );
    }
}
