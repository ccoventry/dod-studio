// catch_up_drives.rs
// Which clips of a batch from before Studio closed can't be looked for now,
// because their capture drive isn't there: unplugged, asleep, or not mounted
// yet just after Windows started. Such a clip isn't a missing one, so the
// batch stays planned and the next start looks again (`batch_catch_up`).

use crate::capture_manager::VerifiedBlock;
use std::path::{Path, PathBuf};

/// Clips that couldn't be looked for, and the capture folders they are in.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct OutOfReach {
    pub(crate) clips: usize,
    pub(crate) folders: Vec<PathBuf>,
}

/// The clips of `blocks` with no take, in a capture folder whose drive isn't
/// there: its free space can't be told, by which a batch's start leaves such
/// a folder out too (`capture_folders`).
pub(crate) fn out_of_reach(blocks: &[VerifiedBlock]) -> OutOfReach {
    // A drive plugged in a moment ago must not read as missing.
    native::sys::disk::forget_free_space();
    let missing = blocks.iter().filter(|b| !b.captured);
    out_of_reach_of(missing.map(|b| Path::new(&b.take_folder)), |folder| {
        folder.is_dir() || native::sys::disk::get_available_bytes(folder).is_some()
    })
}

/// [`out_of_reach`] for the clips whose take folders are `missing`, each
/// `<capture folder>\<session>\<clip>`.
fn out_of_reach_of<'a>(
    missing: impl Iterator<Item = &'a Path>,
    is_there: impl Fn(&Path) -> bool,
) -> OutOfReach {
    let mut found = OutOfReach::default();
    for folder in missing.filter_map(|take| take.ancestors().nth(2)) {
        if found.folders.iter().any(|f| f == folder) {
            found.clips += 1;
        } else if !is_there(folder) {
            found.clips += 1;
            found.folders.push(folder.to_path_buf());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_clips_on_a_drive_that_is_not_there_are_out_of_reach() {
        let missing = ["E:/caps/s/b0", "D:/caps/s/b1", "E:/caps/s/b2"].map(Path::new);
        let found = out_of_reach_of(missing.into_iter(), |folder| !folder.starts_with("E:/"));
        assert_eq!(
            found,
            OutOfReach {
                clips: 2,
                folders: vec![PathBuf::from("E:/caps")],
            }
        );
        let all_there = out_of_reach_of(missing.into_iter(), |_| true);
        assert_eq!(all_there, OutOfReach::default());
    }
}
