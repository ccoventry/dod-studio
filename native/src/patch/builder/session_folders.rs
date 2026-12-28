//! The batch's session folders, made as it is built: a build that is refused
//! (no drive has the room, a link can't be made) takes the ones it made away
//! again, so no empty folder is left where the takes would have gone.

use std::path::{Path, PathBuf};

use super::route_links::session_dir;
use crate::hlcr::take_delete::remove_emptied_folder;
use crate::messages::batch_links::refused_session_folders;
use crate::patch::PatcherConfig;

/// The session folders that weren't there before the build. Dropped before
/// [`NewSessionFolders::keep`], as every early return does, it removes those
/// that are there now and empty; a folder with anything in it stays. The
/// activity log gets one line when there were any.
pub(super) struct NewSessionFolders(Vec<PathBuf>);

impl NewSessionFolders {
    /// The folders `config`'s batch may make, in the media folder and in each
    /// capture folder. None without a session id, when takes go straight into
    /// folders the user chose.
    pub(super) fn before_the_build(config: &PatcherConfig) -> Self {
        if config.session_id.is_empty() {
            return Self(Vec::new());
        }
        let parents = config
            .primary_media_dir
            .iter()
            .chain(&config.capture_directories);
        Self(
            parents
                .filter_map(|parent| session_dir(config, parent).ok())
                // One that can't be looked at may be there: not ours to remove.
                .filter(|folder| folder.try_exists().is_ok_and(|there| !there))
                .collect(),
        )
    }

    /// The batch is planned: its folders stay.
    pub(super) fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for NewSessionFolders {
    fn drop(&mut self) {
        let (mut gone, mut left) = (0, 0);
        for folder in self.0.iter().filter(|folder| is_empty(folder)) {
            if remove_emptied_folder(folder, |_| false) {
                gone += 1;
            } else {
                left += 1;
            }
        }
        if gone + left > 0 {
            crate::log_markdown(&refused_session_folders(gone, left));
        }
    }
}

/// Whether `folder` is there and holds nothing.
fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn config(root: &Scratch, session_id: &str) -> PatcherConfig {
        PatcherConfig {
            primary_media_dir: Some(root.join("media")),
            capture_directories: vec![root.join("takes"), root.join("takes_2")],
            session_id: session_id.into(),
            ..PatcherConfig::default()
        }
    }

    #[test]
    fn a_refused_build_takes_away_only_the_empty_session_folders_it_made() {
        let root = Scratch::new("new_session_folders");
        let config = config(&root, "session_1");
        let session = |parent: &str| root.join(parent).join("session_1");
        std::fs::create_dir_all(session("takes")).unwrap();

        let refused = NewSessionFolders::before_the_build(&config);
        std::fs::create_dir_all(session("media")).unwrap();
        std::fs::create_dir_all(session("takes_2").join("a_take")).unwrap();
        drop(refused);

        assert!(!session("media").exists());
        assert!(root.join("media").exists());
        assert!(session("takes").exists(), "there before the build");
        assert!(session("takes_2").exists(), "holds something");
    }

    #[test]
    fn a_planned_batch_keeps_its_session_folders() {
        let root = Scratch::new("new_session_folders_kept");
        let config = config(&root, "session_1");
        let planned = NewSessionFolders::before_the_build(&config);
        let session = root.join("media").join("session_1");
        std::fs::create_dir_all(&session).unwrap();
        planned.keep();
        assert!(session.exists());
    }

    /// Without a session id the takes go into the user's folders themselves.
    #[test]
    fn a_users_own_folder_is_never_taken_away() {
        let root = Scratch::new("new_session_folders_none");
        let refused = NewSessionFolders::before_the_build(&config(&root, ""));
        std::fs::create_dir_all(root.join("media")).unwrap();
        drop(refused);
        assert!(root.join("media").exists());
    }
}
