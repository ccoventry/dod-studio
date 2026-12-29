//! "Open Folder" and "Show in folder" all over Studio: the system's file
//! manager, with the file or folder picked.

use std::path::{Path, PathBuf};

/// Shows a file or folder in the system's file manager, picked. `path` may be
/// as the user typed it.
///
/// Through the shell's own call, never `explorer /select,<path>`: Explorer
/// reads that line its own way, and what it can't find it answers with the
/// Documents folder and no error. A path that the shell can't read is an error
/// here; a window that then fails to open mostly is not (the plugin drops it).
pub fn reveal(path: &str) -> Result<(), String> {
    if !Path::new(path).exists() {
        return Err(crate::messages::path_no_longer_exists(path));
    }
    tauri_plugin_opener::reveal_item_in_dir(as_shell_reads_it(path))
        .map_err(|err| crate::messages::explorer_cannot_show(path, err))
}

/// `path` with the system's own separators, and none after the last name.
fn as_shell_reads_it(path: &str) -> PathBuf {
    Path::new(path).components().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compared as text: two paths that differ in a last separator are equal.
    fn read(path: &str) -> String {
        as_shell_reads_it(path).display().to_string()
    }

    /// As typed into a capture folder's box. Given to `explorer /select,` as
    /// they are, `X:\my caps\` and `X:/caps` opened Documents.
    #[cfg(windows)]
    #[test]
    fn a_folder_as_typed_is_put_as_the_shell_reads_it() {
        for typed in [r"X:\my caps\", "X:/my caps", "X:/my caps/", r"X:\my caps"] {
            assert_eq!(read(typed), r"X:\my caps", "{typed}");
        }
        assert_eq!(read("X:/"), r"X:\");
        assert_eq!(read(r"\\nas\d\my caps\"), r"\\nas\d\my caps");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_folder_loses_its_last_separator() {
        assert_eq!(read("/x/my caps/"), "/x/my caps");
        assert_eq!(read("/"), "/");
    }

    #[test]
    fn what_is_gone_is_said_and_nothing_opens() {
        let scratch = crate::test_support::Scratch::new("reveal");
        let path = scratch.path().join("gone").display().to_string();
        assert_eq!(
            reveal(&path),
            Err(crate::messages::path_no_longer_exists(&path))
        );
    }
}
