//! Replaces a file whole (`native::utils::file_replace`), with the text to
//! show when that fails. Project files go through this (#1085): after the
//! first save in a new format, nothing else covers them.

use crate::messages;
pub use native::utils::file_replace::replace;
use std::path::Path;

/// [`replace`], with the error text to show.
pub fn replace_file(path: &Path, contents: &str) -> Result<(), String> {
    replace(path, contents)
        .map_err(|e| messages::failed_to_write_file(&path.display().to_string(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("ds_file_replace_{}_{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_new_file_is_created_with_no_temp_left() {
        let dir = Scratch::new("new");
        let path = dir.0.join("a.dodstudio");
        replace_file(&path, "text").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "text");
        assert_eq!(dir.names(), ["a.dodstudio"]);
    }

    #[test]
    fn an_existing_file_is_replaced_whole_even_by_shorter_text() {
        let dir = Scratch::new("replace");
        let path = dir.0.join("a.dodstudio");
        std::fs::write(&path, "a much longer old file").unwrap();
        replace_file(&path, "new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(dir.names(), ["a.dodstudio"]);
    }

    #[test]
    fn a_read_only_target_is_refused_and_keeps_its_text_and_attribute() {
        let dir = Scratch::new("read_only");
        let path = dir.0.join("a.dodstudio");
        std::fs::write(&path, "old").unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms.clone()).unwrap();

        let err = replace_file(&path, "new").unwrap_err();
        assert!(err.contains("a.dodstudio"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert!(std::fs::metadata(&path).unwrap().permissions().readonly());
        assert_eq!(dir.names(), ["a.dodstudio"]);

        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "writable again, so the test's folder can be removed"
        )]
        perms.set_readonly(false);
        std::fs::set_permissions(&path, perms).unwrap();
    }

    #[test]
    fn a_failed_rename_leaves_the_target_alone_and_cleans_up_the_temp() {
        // A folder at the target's name: the temp writes, the rename can't land.
        let dir = Scratch::new("rename_fails");
        let path = dir.0.join("a.dodstudio");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("inside.txt"), "kept").unwrap();

        assert!(replace_file(&path, "new").is_err());
        assert_eq!(
            std::fs::read_to_string(path.join("inside.txt")).unwrap(),
            "kept"
        );
        assert_eq!(dir.names(), ["a.dodstudio"]);
    }

    #[test]
    fn a_target_held_open_without_delete_sharing_keeps_its_text() {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let dir = Scratch::new("held_open");
            let path = dir.0.join("a.dodstudio");
            std::fs::write(&path, "old").unwrap();
            // What a sync client or a virus scanner does: read, sharing reads only.
            const FILE_SHARE_READ: u32 = 1;
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&path)
                .unwrap();

            assert!(replace_file(&path, "new").is_err());
            drop(held);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
            assert_eq!(dir.names(), ["a.dodstudio"]);
        }
    }

    #[test]
    fn a_missing_folder_is_an_error_naming_the_file() {
        let dir = Scratch::new("no_folder");
        let path = dir.0.join("gone").join("a.dodstudio");
        assert!(
            replace_file(&path, "new")
                .unwrap_err()
                .contains("a.dodstudio")
        );
    }
}
