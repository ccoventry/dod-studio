// catch_up_drives.rs
// Which clips of a batch from before Studio closed can't be caught up on now,
// because a drive isn't there: unplugged, asleep, or not mounted yet just
// after Windows started. A clip on such a drive isn't a missing one, and with
// the project's file on one no clip can be marked. Those clips stay planned,
// and a later start looks at them (`batch_catch_up`), unless the user gives
// them up (`catch_up_forget`).
//
// A drive is told by its letter alone: another disk that took the letter
// counts as the drive.

use crate::capture_manager::VerifiedBlock;
use std::path::{Path, PathBuf};

/// The clips left for a later start, and the folders they wait for.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct OutOfReach {
    /// Whether each clip waits, in the order given.
    pub(crate) waits: Vec<bool>,
    pub(crate) folders: Vec<PathBuf>,
    /// Whether the project's own folder is one of them: no clip can be marked.
    pub(crate) project_away: bool,
}

/// The clips of `blocks` with no take, in a capture folder whose drive isn't
/// there: its free space can't be told, by which a batch's start leaves such
/// a folder out too (`capture_folders`). All of them when that is so of the
/// folder of `project_path`.
pub(crate) fn out_of_reach(blocks: &[VerifiedBlock], project_path: Option<&str>) -> OutOfReach {
    // A drive plugged in a moment ago must not read as missing.
    native::sys::disk::forget_free_space();
    let clips = blocks
        .iter()
        .map(|b| (b.captured, Path::new(&b.take_folder)));
    out_of_reach_of(clips, project_path.map(Path::new), |folder| {
        folder.is_dir() || native::sys::disk::get_available_bytes(folder).is_some()
    })
}

/// [`out_of_reach`] for `clips`, each with whether it is captured and its
/// take folder, `<capture folder>\<session>\<clip>`.
fn out_of_reach_of<'a>(
    clips: impl Iterator<Item = (bool, &'a Path)>,
    project: Option<&Path>,
    is_there: impl Fn(&Path) -> bool,
) -> OutOfReach {
    let project_away = project
        .and_then(Path::parent)
        .filter(|folder| folder.is_absolute() && !is_there(folder));
    let mut folders: Vec<PathBuf> = project_away.map(Path::to_path_buf).into_iter().collect();
    let waits = clips
        .map(|(captured, take)| {
            let away = !captured
                && take.ancestors().nth(2).is_some_and(|folder| {
                    let known = folders.iter().any(|f| f == folder);
                    if !known && !is_there(folder) {
                        folders.push(folder.to_path_buf());
                        return true;
                    }
                    known
                });
            away || project_away.is_some()
        })
        .collect();
    OutOfReach {
        project_away: project_away.is_some(),
        waits,
        folders,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIPS: [(bool, &str); 4] = [
        (false, "/e/caps/s/b0"),
        (false, "/d/caps/s/b1"),
        (false, "/e/caps/s/b2"),
        (true, "/d/caps/s/b3"),
    ];

    fn found(project: Option<&str>, away: &'static str) -> OutOfReach {
        out_of_reach_of(
            CLIPS
                .iter()
                .map(|(captured, take)| (*captured, Path::new(take))),
            project.map(Path::new),
            |folder| !folder.starts_with(away),
        )
    }

    #[test]
    fn only_clips_on_a_drive_that_is_not_there_wait() {
        let e_away = found(None, "/e");
        assert_eq!(e_away.waits, [true, false, true, false]);
        assert_eq!(e_away.folders, [PathBuf::from("/e/caps")]);
        let all_there = found(None, "/nowhere");
        assert_eq!(all_there.waits, [false; 4]);
        assert!(all_there.folders.is_empty());
    }

    /// Marks made now would have no file to go to.
    #[test]
    fn every_clip_waits_for_the_drive_the_project_is_on() {
        let projects = crate::test_support::Scratch::new("catch_up_drives_project");
        let folder_of_it = projects.path().to_path_buf();
        let project = folder_of_it.join("movie.dodstudio");
        let found = out_of_reach_of(
            CLIPS
                .iter()
                .map(|(captured, take)| (*captured, Path::new(take))),
            Some(&project),
            |folder| folder != folder_of_it,
        );
        assert_eq!(found.waits, [true; 4]);
        assert_eq!(found.folders, [folder_of_it]);
    }
}
