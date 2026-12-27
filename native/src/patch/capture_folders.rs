//! Which of a batch's capture folders it can record to, settled once before
//! the batch is planned (#2446). The planner counts a folder whose free space
//! can't be read as having unlimited room, and the engine stops at the first
//! capture folder it can't make, so one unplugged drive in the list would
//! otherwise cost the whole batch.

use crate::messages::capture_folders as msg;
use crate::patch::PatcherConfig;
use crate::sys::disk::PathStatus;
use std::path::{Path, PathBuf};

/// Why a batch can't record to a capture folder.
#[derive(Debug)]
pub enum UnusableFolder {
    /// Its free space can't be told, which is what the Capture Output list
    /// calls unusable (`diagnose_capture_output_paths`): a bad path, a file,
    /// or a drive that isn't there.
    NoFreeSpace(PathStatus),
    /// Its drive is there, and the folder couldn't be made on it.
    NotMade(std::io::Error),
}

impl std::fmt::Display for UnusableFolder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoFreeSpace(PathStatus::NotAbsolute) => f.write_str(msg::NOT_A_FULL_PATH),
            Self::NoFreeSpace(PathStatus::Malformed) => f.write_str(msg::NOT_A_VALID_PATH),
            Self::NoFreeSpace(PathStatus::NotADirectory) => f.write_str(msg::A_FILE),
            Self::NoFreeSpace(PathStatus::Ok | PathStatus::NotFound) => {
                f.write_str(msg::DRIVE_NOT_FOUND)
            }
            Self::NotMade(e) => f.write_str(&msg::not_made(e)),
        }
    }
}

/// None of a batch's capture folders can be used: each one, and why.
#[derive(Debug)]
pub struct NoUsableFolder(pub Vec<(PathBuf, UnusableFolder)>);

impl std::fmt::Display for NoUsableFolder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let each: Vec<String> = self
            .0
            .iter()
            .map(|(dir, why)| msg::unusable(dir.display(), why))
            .collect();
        f.write_str(&msg::none_usable(&each))
    }
}

impl std::error::Error for NoUsableFolder {}

/// Takes the capture folders `config`'s batch can't record to out of its
/// list, with an activity-log line for each, and makes the first one left its
/// `primary_media_dir`, as Studio sets it from the whole list. A folder that
/// isn't there yet on a drive that is gets made, as the batch would make it.
///
/// Call it before the batch is planned, off the UI's thread: a drive that is
/// asleep or away can take seconds to answer. A drive that goes away later is
/// not this check's (#2014, #2029).
///
/// Errors when no folder is left, with `config` as it was. A `config` with no
/// capture folder at all is left alone.
pub fn leave_out_unusable_folders(config: &mut PatcherConfig) -> Result<(), NoUsableFolder> {
    // A drive plugged in a moment ago must not read as missing.
    crate::sys::disk::forget_free_space();
    leave_out_with(config, crate::sys::disk::get_available_bytes)
}

/// [`leave_out_unusable_folders`] with each folder's free bytes read from
/// `free_of`, so a test can say which drive is missing.
fn leave_out_with(
    config: &mut PatcherConfig,
    mut free_of: impl FnMut(&Path) -> Option<u64>,
) -> Result<(), NoUsableFolder> {
    let mut usable = Vec::new();
    let mut left_out = Vec::new();
    for dir in &config.capture_directories {
        match check_folder(dir, &mut free_of) {
            Ok(()) => usable.push(dir.clone()),
            Err(why) => left_out.push((dir.clone(), why)),
        }
    }
    if left_out.is_empty() {
        return Ok(());
    }
    if usable.is_empty() {
        return Err(NoUsableFolder(left_out));
    }
    for (dir, why) in &left_out {
        crate::log_markdown(&msg::left_out(dir.display(), why));
    }
    config.primary_media_dir = usable.first().cloned();
    config.capture_directories = usable;
    Ok(())
}

/// Whether a batch can record to `dir`, which is made if its drive is there
/// and it isn't.
fn check_folder(
    dir: &Path,
    free_of: &mut impl FnMut(&Path) -> Option<u64>,
) -> Result<(), UnusableFolder> {
    if free_of(dir).is_none() {
        return Err(UnusableFolder::NoFreeSpace(
            crate::sys::disk::diagnose_path(dir),
        ));
    }
    std::fs::create_dir_all(dir).map_err(UnusableFolder::NotMade)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn config(folders: &[&Path]) -> PatcherConfig {
        let folders: Vec<PathBuf> = folders.iter().map(|f| f.to_path_buf()).collect();
        PatcherConfig {
            primary_media_dir: folders.first().cloned(),
            capture_directories: folders,
            ..Default::default()
        }
    }

    /// Every drive has room but the one `missing` is on.
    fn all_but(missing: &Path) -> impl FnMut(&Path) -> Option<u64> {
        move |dir| (!dir.starts_with(missing)).then_some(1 << 40)
    }

    #[test]
    fn a_folder_on_a_missing_drive_is_left_out_and_the_others_keep_their_order() {
        let root = Scratch::new("capture_folders_missing");
        let gone = root.join("gone");
        let (a, b) = (root.join("a"), root.join("b"));
        let mut config = config(&[&a, &gone.join("caps"), &b]);
        leave_out_with(&mut config, all_but(&gone)).unwrap();
        assert_eq!(config.capture_directories, [a.clone(), b]);
        assert_eq!(config.primary_media_dir, Some(a));
        assert!(!gone.exists(), "nothing is made for a missing drive");
    }

    /// The first folder is also where the batch's session folder goes, so
    /// leaving it out moves that to the next one.
    #[test]
    fn the_next_folder_takes_over_when_the_first_is_missing() {
        let root = Scratch::new("capture_folders_first");
        let gone = root.join("gone");
        let b = root.join("b");
        let mut config = config(&[&gone, &b]);
        leave_out_with(&mut config, all_but(&gone)).unwrap();
        assert_eq!(config.capture_directories, std::slice::from_ref(&b));
        assert_eq!(config.primary_media_dir, Some(b));
    }

    #[test]
    fn a_folder_that_cant_be_made_is_left_out() {
        let root = Scratch::new("capture_folders_not_made");
        let file = root.join("a_file");
        std::fs::write(&file, b"x").unwrap();
        let a = root.join("a");
        let mut config = config(&[&file.join("caps"), &a]);
        leave_out_with(&mut config, |_| Some(1 << 40)).unwrap();
        assert_eq!(config.capture_directories, [a]);
    }

    #[test]
    fn a_folder_not_there_yet_is_made_and_kept() {
        let root = Scratch::new("capture_folders_new");
        let new = root.join("not").join("made yet");
        let mut config = config(&[&new]);
        leave_out_with(&mut config, |_| Some(1 << 40)).unwrap();
        assert!(new.is_dir());
        assert_eq!(config.capture_directories, [new]);
    }

    /// Through the real free-space read: a real folder stays, and a path that
    /// can never be recorded to goes.
    #[test]
    fn a_path_that_isnt_a_full_one_is_left_out_of_a_real_check() {
        let root = Scratch::new("capture_folders_real");
        let a = root.join("a");
        let mut config = config(&[Path::new("captures/relative"), &a]);
        leave_out_unusable_folders(&mut config).unwrap();
        assert_eq!(config.capture_directories, [a]);
    }

    #[test]
    fn with_none_usable_the_error_names_each_folder_and_why() {
        let root = Scratch::new("capture_folders_none");
        let gone = root.join("gone");
        let file = root.join("a_file");
        std::fs::write(&file, b"x").unwrap();
        let mut config = config(&[&gone, &file, Path::new("relative")]);
        let before = config.capture_directories.clone();
        let error = leave_out_with(&mut config, |_| None).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "None of the Capture Output folders can be used. {}: its drive isn't connected, or is a network drive; {}: it is a file, not a folder; relative: it is not a full path. Connect the drive or change the list in Configuration → Destinations.",
                gone.display(),
                file.display()
            )
        );
        assert_eq!(config.capture_directories, before);
    }

    #[test]
    fn a_batch_with_no_capture_folder_is_left_alone() {
        let mut config = config(&[]);
        leave_out_with(&mut config, |_| None).unwrap();
        assert!(config.capture_directories.is_empty());
        assert_eq!(config.primary_media_dir, None);
    }
}
