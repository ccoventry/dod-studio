//! Sends files and folders to the Recycle Bin, so a wrong click can be undone
//! from Explorer (Delete Take #644, the Demo Auditor's Duplicates #844). What
//! the bin wouldn't keep is left where it is (`recycle_bin_check`): Windows
//! would ask about each, and a Yes reads like a move to the bin.

#[cfg(any(windows, test))]
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use super::recycle_bin_check::BinCheck;
use crate::messages::recycle_bin as msg;

/// Paths handed to the shell in one call. One call per path costs a shell
/// operation each, which for a thousand duplicate demos adds up to minutes.
const BATCH: usize = 50;

/// `COPYENGINE_E_USER_CANCELLED`: Windows' answer when the user says No to its
/// question.
const USER_SAID_NO: i32 = 0x8027_0000_u32 as i32;

/// Why a path isn't in the Recycle Bin. It is still where it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRecycled {
    /// Its drive has no bin.
    NoBin,
    /// The bin on its drive can't hold it.
    BinTooSmall,
    /// Windows asked whether to delete it for good, and the user said No.
    SaidNo,
    /// Windows refused it, with its own words.
    Failed(String),
}

impl NotRecycled {
    /// Whether another try may end differently: a file in use may be let go,
    /// and the rest would only be asked about again.
    pub fn worth_another_try(&self) -> bool {
        matches!(self, Self::Failed(_))
    }
}

impl fmt::Display for NotRecycled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoBin => msg::NO_BIN,
            Self::BinTooSmall => msg::BIN_TOO_SMALL,
            Self::SaidNo => msg::SAID_NO,
            Self::Failed(why) => why,
        })
    }
}

impl From<trash::Error> for NotRecycled {
    fn from(error: trash::Error) -> Self {
        match error {
            trash::Error::Os { code, .. } if code == USER_SAID_NO => Self::SaidNo,
            trash::Error::Os { description, .. } | trash::Error::Unknown { description } => {
                Self::Failed(description)
            }
            other => Self::Failed(other.to_string()),
        }
    }
}

/// Sends `paths` to the Recycle Bin, in batches, and returns one entry per
/// path: `None` when it went (or was already gone), else why it didn't. One
/// the bin wouldn't keep, with the ones before it, is never handed to Windows.
/// `on_progress` gets how many paths have been handled so far after each
/// batch, on the caller's thread.
///
/// On a fresh thread: `trash` initialises COM apartment-threaded on whatever
/// thread calls it and panics if that thread already chose the other model,
/// which a reused worker thread may have. A panic aborts a release build.
pub fn recycle(
    paths: Vec<PathBuf>,
    mut on_progress: impl FnMut(usize),
) -> Vec<Option<NotRecycled>> {
    let total = paths.len();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut bins = BinCheck::default();
        let mut outcome = Vec::with_capacity(paths.len());
        for batch in paths.chunks(BATCH) {
            outcome.extend(recycle_batch(batch, &mut bins));
            let _ = tx.send(outcome.len());
        }
        outcome
    });
    for done in rx {
        on_progress(done);
    }
    worker
        .join()
        .unwrap_or_else(|_| vec![Some(NotRecycled::Failed(msg::STOPPED.to_string())); total])
}

/// [`recycle`] for one batch, on the thread that calls Windows.
fn recycle_batch(batch: &[PathBuf], bins: &mut BinCheck) -> Vec<Option<NotRecycled>> {
    let mut outcome: Vec<Option<NotRecycled>> = batch
        .iter()
        .map(|path| {
            path.symlink_metadata().ok()?;
            bins.count_in(path, size_on_disk(path)).refusal()
        })
        .collect();
    let going: Vec<usize> = (0..batch.len()).filter(|&i| outcome[i].is_none()).collect();
    if going.is_empty() {
        return outcome;
    }
    let Err(error) = trash::delete_all(going.iter().map(|&i| &batch[i])) else {
        return outcome;
    };
    if let [only] = going[..]
        && batch[only].symlink_metadata().is_ok()
        && !NotRecycled::from(error).worth_another_try()
    {
        outcome[only] = Some(NotRecycled::SaidNo);
        return outcome;
    }
    // A failed batch may have moved some of its paths before it stopped: go
    // one by one, and count a path already gone as done.
    for i in going {
        if batch[i].symlink_metadata().is_ok()
            && let Err(e) = trash::delete(&batch[i])
        {
            outcome[i] = Some(e.into());
        }
    }
    outcome
}

/// Whether everything of `paths`, just recycled, is in the Recycle Bin: a Yes
/// to a question Windows asked all the same deletes for good and is told apart
/// from a move nowhere else. `None` when the bin can't be listed. On a fresh
/// thread, as [`recycle`] is.
pub fn is_in_bin(paths: &[PathBuf]) -> Option<bool> {
    #[cfg(windows)]
    {
        let items = std::thread::spawn(trash::os_limited::list)
            .join()
            .ok()?
            .ok()?;
        let items: Vec<(PathBuf, PathBuf)> = items
            .into_iter()
            .map(|item| (item.original_parent, PathBuf::from(item.name)))
            .collect();
        Some(all_listed(paths, &items))
    }
    #[cfg(not(windows))]
    {
        let _ = paths;
        None
    }
}

/// Whether each of `paths` is among `items`, the bin's (original folder, name)
/// pairs. By its own name and its folder's: the bin names the folder a
/// junction or a `subst` drive leads to, and leaves a file's extension off
/// where Explorer hides it.
#[cfg(any(windows, test))]
fn all_listed(paths: &[PathBuf], items: &[(PathBuf, PathBuf)]) -> bool {
    let same = |a: Option<&OsStr>, b: Option<&OsStr>| match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (a, b) => a.is_none() && b.is_none(),
    };
    let folder_name = |folder: Option<&Path>| folder.and_then(Path::file_name).map(OsStr::to_owned);
    paths.iter().all(|path| {
        let folder = folder_name(path.parent());
        items.iter().any(|(parent, name)| {
            let named = same(path.file_name(), Some(name.as_os_str()))
                || same(path.file_stem(), Some(name.as_os_str()));
            named && same(folder.as_deref(), folder_name(Some(parent)).as_deref())
        })
    })
}

/// The total size of the files at or under `path`. Links are not followed,
/// matching what the Recycle Bin moves.
pub fn size_on_disk(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_already_gone_counts_as_done_and_progress_reaches_the_end() {
        let gone = std::env::temp_dir().join(format!("recycle_gone_{}.dem", std::process::id()));
        let mut seen = vec![];
        let outcome = recycle(vec![gone.clone(), gone], |done| seen.push(done));
        assert_eq!(outcome, [None, None]);
        assert_eq!(seen, [2]);
    }

    /// What a PC answered when its question got a No (#2273).
    #[test]
    fn a_no_to_windows_question_is_told_from_a_file_in_use() {
        let no = NotRecycled::from(trash::Error::Os {
            code: -2144927744,
            description: "windows error: 0x80270000".into(),
        });
        assert_eq!(no, NotRecycled::SaidNo);
        assert!(!no.worth_another_try());
        let in_use = NotRecycled::from(trash::Error::Os {
            code: -2147024864,
            description: "windows error: in use".into(),
        });
        assert!(in_use.worth_another_try());
        assert_eq!(in_use.to_string(), "windows error: in use");
    }

    #[test]
    fn a_path_gone_but_not_in_the_bin_is_told_from_one_that_is() {
        let item = |parent: &str, name: &str| (PathBuf::from(parent), PathBuf::from(name));
        let items = [
            item("f:/caps/session_1", "clip_b0"),
            item("d:/t/B1", "sound"),
        ];
        let listed = |path: &str| all_listed(&[path.into()], &items);
        assert!(listed("g:/link/session_1/Clip_b0"));
        assert!(listed("d:/t/b1/sound.wav"));
        assert!(!listed("f:/caps/session_2/clip_b0"));
        assert!(!listed("f:/caps/session_1/clip_b1"));
        assert!(!all_listed(
            &["f:/caps/session_1/clip_b0".into(), "d:/t/b1/all".into()],
            &items
        ));
    }

    #[test]
    fn nothing_to_recycle_reports_nothing() {
        let mut seen = vec![];
        assert!(recycle(vec![], |done| seen.push(done)).is_empty());
        assert!(seen.is_empty());
    }
}
