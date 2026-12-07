//! Errors of the demo split command (`demo_split_manager.rs`).

use std::fmt::Display;

/// The folder to split demos from is not a folder.
pub fn not_a_folder(folder: impl Display) -> String {
    format!("{folder} is not a folder")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_text_keeps_its_wording() {
        assert_eq!(not_a_folder("C:/x"), "C:/x is not a folder");
    }
}
