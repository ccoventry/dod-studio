//! Errors of commands that need the game set up first (`menu_scale_manager.rs`,
//! `players_tab.rs`).

/// The Half-Life executable setting is empty.
pub fn set_the_executable_first() -> String {
    "set the Half-Life executable first".to_string()
}

/// The Half-Life executable or game folder setting is empty.
pub fn set_the_executable_and_folder_first() -> String {
    "set the Half-Life executable and game folder first".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_keeps_its_wording() {
        assert_eq!(
            set_the_executable_first(),
            "set the Half-Life executable first"
        );
        assert_eq!(
            set_the_executable_and_folder_first(),
            "set the Half-Life executable and game folder first"
        );
    }
}
