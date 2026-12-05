//! The game folder a configured `hl.exe` path points at, shared by the map
//! managers (`map_builds_manager`, `map_wads_manager`).

use std::path::{Path, PathBuf};

/// The folder holding `hl.exe` for a configured game path. Fails, naming the
/// path, when the folder has no mod folder beside it.
pub(crate) fn game_root(game_path: &str) -> Result<PathBuf, String> {
    Path::new(game_path)
        .parent()
        .filter(|root| native::shared::paths::mod_dir(root).is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| crate::messages::no_game_folder_beside(game_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_path_with_no_game_folder_says_so() {
        let err = game_root("Z:/nowhere/hl.exe").unwrap_err();
        assert!(err.contains("Z:/nowhere/hl.exe"), "{err}");
    }
}
