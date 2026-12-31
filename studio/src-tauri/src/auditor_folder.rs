//! The folder a Demo Auditor search is pointed at, checked before the search
//! starts.

use std::path::{Path, PathBuf};

/// Why `folder` can't be searched, or nothing. A folder Windows won't list
/// (no permission, a share that went away) would read as one with no demo to
/// find, so its search would end on "nothing here".
pub fn check(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(crate::messages::not_a_folder(folder.display()));
    }
    std::fs::read_dir(folder)
        .map(|_| ())
        .map_err(|e| crate::messages::folder_not_listed(folder.display(), e))
}

/// The folder in the Target Folder box, `typed`, with one kind of slash: one
/// typed as `E:/demos` gave each demo in it a path like `E:/demos\a.dem`.
pub fn as_typed(typed: &str) -> PathBuf {
    let typed = if cfg!(windows) {
        typed.replace('/', "\\")
    } else {
        typed.to_string()
    };
    Path::new(&typed).components().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_folder_typed_with_forward_slashes_gets_windows_own() {
        let shown = |typed: &str| as_typed(typed).join("a.dem").display().to_string();
        assert_eq!(shown("E:/my/demos"), r"E:\my\demos\a.dem");
        assert_eq!(shown(r"E:\my\demos\"), r"E:\my\demos\a.dem");
        assert_eq!(shown("//nas/share/demos"), r"\\nas\share\demos\a.dem");
        assert_eq!(shown(r"\\?\E:\my\demos"), r"\\?\E:\my\demos\a.dem");
        assert_eq!(shown("E:/"), r"E:\a.dem");
        assert_eq!(shown(r"\\nas\share\demos"), r"\\nas\share\demos\a.dem");
    }

    #[test]
    fn a_folder_that_is_gone_or_a_file_is_refused() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(check(here), Ok(()));
        let gone = here.join("no such folder");
        assert_eq!(
            check(&gone),
            Err(crate::messages::not_a_folder(gone.display()))
        );
        assert!(check(&here.join("Cargo.toml")).is_err());
    }
}
