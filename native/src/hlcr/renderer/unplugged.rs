//! Export folders on a drive that isn't connected.

use std::path::{Path, PathBuf};

use super::RenderJob;
use super::ffmpeg_run::{GivenUp, cancelled};
use crate::sys::file_presence::{FilePresence, FolderLook};

/// The ones of `dirs` a render can go to now: without those whose drive, or
/// the drive a link leads to, isn't connected. All of them when none is, so
/// the render says which folder can't be made. Asks each folder's drive, and a
/// share that went away answers late: run it off the async worker.
pub fn connected_export_folders(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut drives = FilePresence::new();
    connected_of(dirs, |dir| {
        drives.look_at_folder(dir) != FolderLook::OutOfReach
    })
}

fn connected_of(dirs: &[PathBuf], mut connected: impl FnMut(&Path) -> bool) -> Vec<PathBuf> {
    let there: Vec<PathBuf> = dirs.iter().filter(|dir| connected(dir)).cloned().collect();
    if there.is_empty() {
        return dirs.to_vec();
    }
    there
}

/// What `look` ([`connected_export_folders`]) gives of `job`'s, with a log line
/// for each one passed over. Cancel doesn't wait for a share that doesn't
/// answer.
pub(super) async fn folders_for(
    job: &RenderJob,
    look: fn(&[PathBuf]) -> Vec<PathBuf>,
) -> Result<Vec<PathBuf>, GivenUp> {
    let all = job.config.export_directories.clone();
    let connected = tokio::select! {
        connected = tokio::task::spawn_blocking(move || look(&all)) => connected,
        () = cancelled(&job.cancel) => return Err(GivenUp),
    }
    .unwrap_or_else(|_| job.config.export_directories.clone());
    for dir in &job.config.export_directories {
        if !connected.contains(dir) {
            crate::log_markdown(&crate::messages::render::export_folder_not_connected(
                &job.job_id,
                dir.display(),
            ));
        }
    }
    Ok(connected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    #[test]
    fn a_folder_on_an_unplugged_drive_is_passed_over_for_one_that_is_there() {
        let dirs = |names: &[&str]| -> Vec<PathBuf> { names.iter().map(PathBuf::from).collect() };
        let of = |names: &[&str]| connected_of(&dirs(names), |dir| !dir.starts_with("unplugged"));
        assert_eq!(of(&["unplugged", "here"]), dirs(&["here"]));
        assert_eq!(
            of(&["here", "unplugged", "share"]),
            dirs(&["here", "share"])
        );
        // With nothing else to go to, the render fails on it by name.
        assert_eq!(of(&["unplugged"]), dirs(&["unplugged"]));
    }

    /// `D:\Exports` can be a link to a drive that is unplugged while D: is there.
    #[test]
    fn a_link_to_a_drive_that_went_is_passed_over() {
        let root = Scratch::new("export_folder_link");
        let (drive, link) = (root.join("drive"), root.join("exports"));
        std::fs::create_dir(&drive).unwrap();
        #[cfg(windows)]
        crate::sys::junction::create(&link, &drive).unwrap();
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(&drive, &link).unwrap();
        let dirs = [link, root.to_path_buf()];
        assert_eq!(connected_export_folders(&dirs), dirs);
        std::fs::rename(&drive, root.join("unplugged")).unwrap();
        assert_eq!(connected_export_folders(&dirs), dirs[1..]);
    }

    /// An export folder Studio has yet to make is no unplugged one.
    #[test]
    fn a_folder_not_made_yet_keeps_its_place() {
        let here = Scratch::new("export_folder_not_made");
        let dirs = [here.join("new").join("exports"), here.to_path_buf()];
        assert_eq!(connected_export_folders(&dirs), dirs);
    }
}
