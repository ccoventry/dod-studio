//! Errors of the movie copy dialog (`movie_copy_manager.rs`).

/// The game path is not a path to `hl.exe`.
pub fn not_a_path_to_hl_exe(game_path: &str) -> String {
    format!("{game_path} is not a path to hl.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_keeps_its_wording() {
        assert_eq!(not_a_path_to_hl_exe("x"), "x is not a path to hl.exe");
    }
}
