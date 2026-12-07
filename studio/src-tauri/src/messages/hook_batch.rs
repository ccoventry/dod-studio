//! Errors of the hook batch helpers (`hook_batch.rs`).

/// The configured game path has no folder around it.
pub fn game_path_has_no_folder(game_path: &str) -> String {
    format!("{game_path} has no folder")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_keeps_its_wording() {
        assert_eq!(game_path_has_no_folder("x"), "x has no folder");
    }
}
