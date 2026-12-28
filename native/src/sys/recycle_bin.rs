//! Sends files and folders to the Recycle Bin, so a wrong click can be undone
//! from Explorer (Delete Take #644, the Demo Auditor's Duplicates #844). What
//! the bin wouldn't keep is left where it is (`recycle_bin_check`): Windows
//! would ask about each, and a Yes reads like a move to the bin.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::SystemTime;

use super::recycle_bin_check::BinCheck;
use crate::messages::recycle_bin as msg;

/// Paths handed to the shell in one call. One call per path costs a shell
/// operation each, which for a thousand duplicate demos adds up to minutes.
const BATCH: usize = 50;

/// `COPYENGINE_E_USER_CANCELLED`: Windows' answer when the user says No to its
/// question.
const USER_SAID_NO: i32 = 0x8027_0000_u32 as i32;

/// Where a path that left its folder ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Went {
    /// To the Recycle Bin, or it was already gone before the call.
    ToBin,
    /// Nowhere: Windows asked all the same and got a Yes.
    ForGood,
}

/// Why a path isn't in the Recycle Bin. It is still where it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRecycled {
    /// Its drive has no bin.
    NoBin,
    /// The bin on its drive can't hold it.
    BinTooSmall,
    /// Something in it has a path too long for the bin, or can't be read.
    PathTooLong,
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
            Self::PathTooLong => msg::PATH_TOO_LONG,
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
/// path: where it went, or why it didn't. One the bin wouldn't keep, with the
/// ones before it, is never handed to Windows. `on_progress` gets how many
/// paths have been handled so far after each batch, on the caller's thread.
///
/// The bin is listed once at the end: Windows says nothing of a question it
/// asked that got a Yes, so only that tells a delete for good from a move.
/// One that can't be told (the bin can't be listed, a folder can't be
/// resolved) counts as moved.
///
/// On a fresh thread: `trash` initialises COM apartment-threaded on whatever
/// thread calls it and panics if that thread already chose the other model,
/// which a reused worker thread may have. A panic aborts a release build.
pub fn recycle(
    paths: Vec<PathBuf>,
    mut on_progress: impl FnMut(usize),
) -> Vec<Result<Went, NotRecycled>> {
    let total = paths.len();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let started = SystemTime::now();
        let mut bins = BinCheck::default();
        let mut places = Vec::with_capacity(paths.len());
        let mut refusals = Vec::with_capacity(paths.len());
        for batch in paths.chunks(BATCH) {
            places.extend(batch.iter().map(|path| Place::of(path)));
            refusals.extend(recycle_batch(batch, &mut bins));
            let _ = tx.send(refusals.len());
        }
        let moved = places
            .iter()
            .zip(&refusals)
            .any(|(place, refusal)| place.is_some() && refusal.is_none());
        let items = if moved { bin_items(started) } else { None };
        refusals
            .into_iter()
            .zip(places)
            .map(|(refusal, place)| match refusal {
                Some(why) => Err(why),
                None => Ok(went(place.as_ref(), items.as_deref())),
            })
            .collect()
    });
    for done in rx {
        on_progress(done);
    }
    worker
        .join()
        .unwrap_or_else(|_| vec![Err(NotRecycled::Failed(msg::STOPPED.to_string())); total])
}

/// [`recycle`] for one batch, on the thread that calls Windows: why each path
/// is still there, `None` for one that isn't.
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

/// Where the Recycle Bin says an item came from: its real folder and its name,
/// in lower case.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    folder: String,
    name: String,
}

impl Place {
    /// `path`'s place before it goes: the bin names the folder a junction, a
    /// `subst` drive or a short 8.3 name leads to. `None` for one that isn't
    /// there or whose folder can't be resolved.
    fn of(path: &Path) -> Option<Self> {
        path.symlink_metadata().ok()?;
        let folder = std::fs::canonicalize(path.parent()?).ok()?;
        let name = path.file_name()?.to_string_lossy();
        Some(Self::new(&hl_demo_auditor::shown_path(&folder), &name))
    }

    fn new(folder: &str, name: &str) -> Self {
        Self {
            folder: folder.to_lowercase(),
            name: name.to_lowercase(),
        }
    }

    /// Whether `item` of the bin is this one. The bin leaves a file's
    /// extension off its name where Explorer hides it.
    fn is(&self, item: &Place) -> bool {
        let stem = Path::new(&self.name).file_stem();
        self.folder == item.folder
            && (self.name == item.name || stem.is_some_and(|stem| stem == item.name.as_str()))
    }
}

/// Where a path no longer in its folder went, by its `place` before the call
/// and the bin's `items` after it.
fn went(place: Option<&Place>, items: Option<&[Place]>) -> Went {
    match (place, items) {
        (Some(place), Some(items)) if !items.iter().any(|item| place.is(item)) => Went::ForGood,
        _ => Went::ToBin,
    }
}

/// What went to the Recycle Bin since `started`, `None` when it can't be
/// listed, which the activity log says. On [`recycle`]'s own thread.
#[cfg(windows)]
fn bin_items(started: SystemTime) -> Option<Vec<Place>> {
    /// Between this clock and the one Windows stamps the bin's items with.
    const SLACK_SECS: i64 = 5;
    let since = started
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
        - SLACK_SECS;
    match trash::os_limited::list() {
        Ok(items) => Some(
            items
                .into_iter()
                .filter(|item| item.time_deleted >= since)
                .map(|item| {
                    Place::new(
                        &item.original_parent.to_string_lossy(),
                        &item.name.to_string_lossy(),
                    )
                })
                .collect(),
        ),
        Err(error) => {
            crate::log_markdown(&msg::bin_not_listed(NotRecycled::from(error)));
            None
        }
    }
}

/// Nothing on another system asks about a delete.
#[cfg(not(windows))]
fn bin_items(_: SystemTime) -> Option<Vec<Place>> {
    None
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

/// Empties out of the Recycle Bin what a test recycled from `folder`, and
/// fails when nothing of it is there.
#[cfg(all(windows, test))]
#[expect(
    clippy::unwrap_used,
    reason = "test code outside a #[cfg(test)] module, which clippy.toml's test exemption doesn't see"
)]
pub(crate) fn purge_recycled_from(folder: &Path) {
    let folder = std::fs::canonicalize(folder).unwrap();
    let folder = Place::new(&hl_demo_auditor::shown_path(&folder), "").folder;
    // On its own thread, as `recycle` does.
    std::thread::spawn(move || {
        let ours: Vec<_> = trash::os_limited::list()
            .unwrap()
            .into_iter()
            .filter(|item| item.original_parent.to_string_lossy().to_lowercase() == folder)
            .collect();
        assert!(!ours.is_empty(), "nothing in the bin from {folder}");
        trash::os_limited::purge_all(ours).unwrap();
    })
    .join()
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_already_gone_counts_as_done_and_progress_reaches_the_end() {
        let gone = std::env::temp_dir().join(format!("recycle_gone_{}.dem", std::process::id()));
        let mut seen = vec![];
        let outcome = recycle(vec![gone.clone(), gone], |done| seen.push(done));
        assert_eq!(outcome, [Ok(Went::ToBin), Ok(Went::ToBin)]);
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
    fn a_path_gone_but_not_in_the_bin_went_for_good() {
        let items = [
            Place::new(r"F:\caps\session_1", "clip_b0"),
            Place::new(r"D:\t\B1", "sound"),
        ];
        let at = |folder: &str, name: &str| went(Some(&Place::new(folder, name)), Some(&items));
        assert_eq!(at(r"f:\caps\Session_1", "Clip_b0"), Went::ToBin);
        assert_eq!(at(r"d:\t\b1", "sound.wav"), Went::ToBin, "no extension");
        assert_eq!(at(r"f:\caps\session_2", "clip_b0"), Went::ForGood);
        assert_eq!(at(r"g:\old\session_1", "clip_b0"), Went::ForGood);
        assert_eq!(at(r"f:\caps\session_1", "clip_b1"), Went::ForGood);
        // Already gone before the call, or a bin that can't be listed.
        assert_eq!(went(None, Some(&items)), Went::ToBin);
        assert_eq!(went(Some(&items[0]), None), Went::ToBin);
    }

    /// The bin is found to hold what was just sent there, and not to once it
    /// is emptied out again.
    #[cfg(windows)]
    #[test]
    fn a_file_sent_to_the_bin_is_found_there_until_it_is_purged() {
        let dir = crate::test_support::Scratch::new("recycle_found");
        let file = dir.path().join("a piece.dem");
        std::fs::write(&file, b"HLDEMO").unwrap();
        let started = SystemTime::now();
        let place = Place::of(&file).unwrap();
        let outcome = recycle(vec![file.clone()], |_| {});
        assert!(!file.exists());
        purge_recycled_from(dir.path());
        assert_eq!(outcome, [Ok(Went::ToBin)]);
        let after = std::thread::spawn(move || bin_items(started))
            .join()
            .unwrap();
        assert!(after.is_some());
        assert_eq!(went(Some(&place), after.as_deref()), Went::ForGood);
    }

    #[test]
    fn nothing_to_recycle_reports_nothing() {
        let mut seen = vec![];
        assert!(recycle(vec![], |done| seen.push(done)).is_empty());
        assert!(seen.is_empty());
    }
}
