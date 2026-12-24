//! Putting right a convert or an Undo that was cut short (#1553): Studio
//! closed, crashed or lost the drive between two renames.
//!
//! Every step is on record before its first rename (`record`,
//! [`EntryState::Converting`] / [`EntryState::Undoing`], with the part file
//! or the moved-aside name it uses), so what each file now holds says how
//! far it got. Each file is told apart by its contents, never its name: the
//! converted demo by the size and hash Studio placed, the original by
//! converting it giving exactly those bytes.
//!
//! - Convert, the original kept and the converted demo in place: the record
//!   was not saved after the renames; it is now ("converted").
//! - Convert, the original kept and nothing under its name: the converted
//!   demo is moved in from its part file (or twin) when that still holds it,
//!   else the original goes back.
//! - Convert, the original still under its name: nothing moved; the part
//!   file is removed.
//! - Undo, cut short: the original goes home and the moved-aside converted
//!   demo is removed, or, when nothing moved yet, the demo is converted
//!   again as far as the record goes.
//! - Anything else (a file changed or gone) is left as it is, and the entry
//!   no longer offered. Files that are away (`record::is_away`: the folder
//!   or drive not there, another volume at its letter, none of the files
//!   there) or can't be read or moved now are left on record for next time,
//!   with the reason logged.
//!
//! Only each demo's newest live entry is acted on (`record::cut_short_entries`,
//! one per path and volume): an older batch's live entry for the same demo
//! says nothing about its files.
//! The caller takes the record lock (`lock`) first, so recovery never acts
//! on another Studio's step in the middle of its renames. It runs when
//! Studio starts, before each Find and before each Convert.
//!
//! [`sweep_part_files`] is a separate step the caller runs after a Find: it
//! removes part files Studio's conversions left behind that no record names
//! (Studio closed between writing one and recording it), and leaves the
//! ones a record names to recovery.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hl_demo_auditor::comparable_path;

use super::record::{self, BatchFile, ConvertEntry, EntryState};
use super::swap::{ASIDE_SUFFIX, check_not_in_use, is_original_of, is_placed};
use crate::messages::protocol47 as m;
use crate::sys::file_move::move_no_replace;

/// A step cut short that could not be finished now, and why in words, with
/// the record entry it is, for its Forget (#1561).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Waiting {
    pub path: PathBuf,
    pub why: String,
    pub record: PathBuf,
    pub index: usize,
}

/// What a recovery did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recovered {
    /// Demos whose convert was finished, or found finished.
    pub converted: Vec<PathBuf>,
    /// Demos whose cut-short convert was put back as it was, or whose
    /// cut-short Undo was finished: the original is under its name.
    pub put_back: Vec<PathBuf>,
    /// Demos whose files changed: left as they are, no longer offered.
    pub changed: Vec<PathBuf>,
    /// Steps whose files are away or can't be read or moved now: tried
    /// again next time.
    pub waiting: Vec<Waiting>,
    /// Studio's own part files it removed.
    pub removed: Vec<PathBuf>,
}

impl Recovered {
    /// Whether it found anything to do or to report.
    pub fn is_empty(&self) -> bool {
        self.converted.is_empty()
            && self.put_back.is_empty()
            && self.changed.is_empty()
            && self.waiting.is_empty()
            && self.removed.is_empty()
    }
}

/// Puts right every step the records in `record_dir` show cut short (see
/// the module doc), saving each record it changes. The caller holds the
/// record lock.
pub fn recover(record_dir: &Path) -> Recovered {
    let mut out = Recovered::default();
    let mut files: HashMap<PathBuf, BatchFile> = HashMap::new();
    for live in record::cut_short_entries(record_dir) {
        let entry = &live.entry;
        if let Some(away) = record::away(entry) {
            out.waiting.push(Waiting {
                path: entry.path.clone(),
                why: away.to_string(),
                record: live.record.clone(),
                index: live.index,
            });
            continue;
        }
        let decided = match entry.state {
            EntryState::Converting => finish_convert(entry, &mut out.removed),
            _ => finish_undo(entry, &mut out.removed),
        };
        let state = match decided {
            Ok(state) => state,
            Err(why) => {
                out.waiting.push(Waiting {
                    path: entry.path.clone(),
                    why,
                    record: live.record.clone(),
                    index: live.index,
                });
                continue;
            }
        };
        match state {
            EntryState::Converted => out.converted.push(entry.path.clone()),
            EntryState::ChangedSince => out.changed.push(entry.path.clone()),
            _ => out.put_back.push(entry.path.clone()),
        }
        let file = match files.entry(live.record.clone()) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => match record::read(&live.record) {
                Some(file) => v.insert(file),
                None => continue,
            },
        };
        if let Some(e) = file.batch.entries.get_mut(live.index)
            && e == entry
        {
            e.state = state;
            e.part = None;
            e.aside = None;
        }
    }
    for file in files.values() {
        if let Err(e) = record::save(file) {
            crate::log_markdown(&m::record_not_updated(file.path.display(), e));
        }
    }
    out
}

/// What a file at one of an entry's names holds now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    Missing,
    /// The converted demo Studio placed.
    Placed,
    /// The original of it.
    Original,
    Other,
}

/// What `path` holds for `entry`, or why it can't be read now (in use, a
/// read error): nothing is decided then.
fn holds(path: &Path, entry: &ConvertEntry) -> Result<Holds, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Holds::Missing),
        Err(e) => return Err(m::wait_unreadable(path.display(), e)),
    };
    Ok(if is_placed(&bytes, entry.size_bytes, &entry.hash) {
        Holds::Placed
    } else if is_original_of(&bytes, entry.size_bytes, &entry.hash) {
        Holds::Original
    } else {
        Holds::Other
    })
}

/// Moves `from` to `to` when neither is held open by another program, or
/// says why not.
fn move_free(from: &Path, to: &Path) -> Result<(), String> {
    let why = |e: &dyn std::fmt::Display| m::wait_not_moved(from.display(), to.display(), e);
    check_not_in_use(from).map_err(|e| why(&e))?;
    move_no_replace(from, to).map_err(|e| why(&e))
}

/// Removes Studio's own file at `path` (a part or moved-aside file the
/// record names) when it is there and can be read.
fn remove_ours(path: Option<&Path>, entry: &ConvertEntry, removed: &mut Vec<PathBuf>) {
    let Some(path) = path else { return };
    if holds(path, entry).is_ok_and(|h| h != Holds::Missing) && std::fs::remove_file(path).is_ok() {
        removed.push(path.to_path_buf());
    }
}

/// The state a cut-short convert of `entry` ends in, doing the move that
/// finishes or rolls it back; or why it waits.
fn finish_convert(entry: &ConvertEntry, removed: &mut Vec<PathBuf>) -> Result<EntryState, String> {
    let source = entry.part.as_deref().or(entry.twin.as_deref());
    match (holds(&entry.path, entry)?, holds(&entry.kept, entry)?) {
        // Both renames done; only the record was not saved.
        (Holds::Placed, Holds::Original) => Ok(EntryState::Converted),
        // The original kept, nothing under its name yet.
        (Holds::Missing, Holds::Original) => {
            if let Some(source) = source
                && holds(source, entry)? == Holds::Placed
            {
                move_free(source, &entry.path)?;
                return Ok(EntryState::Converted);
            }
            move_free(&entry.kept, &entry.path)?;
            remove_ours(entry.part.as_deref(), entry, removed);
            Ok(EntryState::RolledBack)
        }
        // Nothing moved: the original is still under its name.
        (Holds::Original, _) => {
            remove_ours(entry.part.as_deref(), entry, removed);
            Ok(EntryState::RolledBack)
        }
        _ => Ok(EntryState::ChangedSince),
    }
}

/// The state a cut-short Undo of `entry` ends in, doing the move that
/// finishes it; or why it waits.
fn finish_undo(entry: &ConvertEntry, removed: &mut Vec<PathBuf>) -> Result<EntryState, String> {
    match (holds(&entry.path, entry)?, holds(&entry.kept, entry)?) {
        // Nothing moved yet: it is still converted.
        (Holds::Placed, Holds::Original) => Ok(EntryState::Converted),
        // The converted demo moved aside; the original not home yet.
        (Holds::Missing, Holds::Original) => {
            move_free(&entry.kept, &entry.path)?;
            remove_ours(entry.aside.as_deref(), entry, removed);
            Ok(EntryState::Undone)
        }
        // The original is home; only the clean-up was cut short.
        (Holds::Original, Holds::Missing) => {
            remove_ours(entry.aside.as_deref(), entry, removed);
            Ok(EntryState::Undone)
        }
        _ => Ok(EntryState::ChangedSince),
    }
}

/// How old a part file no record names must be before it is removed: one
/// being written now (by this Studio's `viewdemo` copies, or by
/// `dod-studio-cli convert-47` beside its output) is seconds old.
pub const ORPHAN_PART_AGE: Duration = Duration::from_secs(10 * 60);

/// Whether `name` is a part file Studio's demo writes leave beside a demo:
/// `<name>.dem.<pid>-<n>.part` (`protocol47::new_part_file`) or
/// `<name>.dem.<pid>-<n>.undo.part` (Undo's moved-aside name), and the
/// process id in it.
fn part_file_pid(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let rest = lower
        .strip_suffix(ASIDE_SUFFIX)
        .or_else(|| lower.strip_suffix(".part"))?;
    let (demo, counter) = rest.rsplit_once('.')?;
    let (pid, n) = counter.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    (demo.ends_with(".dem") && demo.len() > 4 && digits(pid) && digits(n))
        .then(|| pid.parse().ok())
        .flatten()
}

/// How long ago the file `meta` describes was made or last written: the
/// newer of its created and modified times. A conversion's part file is
/// dated like the demo it converts (years back), so its modified time alone
/// says nothing about when it was written.
fn age(meta: &std::fs::Metadata, now: SystemTime) -> Option<Duration> {
    let newest = [meta.created().ok(), meta.modified().ok()]
        .into_iter()
        .flatten()
        .max()?;
    now.duration_since(newest).ok()
}

/// What [`sweep_part_files`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Swept {
    pub removed: Vec<PathBuf>,
    /// Part files a record names, left for recovery.
    pub left_for_recovery: Vec<PathBuf>,
}

/// Removes, in each of `folders`, the part files [`part_file_pid`] names
/// that no record names (`named`, from `record::named_part_files`: those are
/// recovery's), whose process is not running (so no Studio or
/// `dod-studio-cli` is between writing it and renaming it), made more than
/// [`ORPHAN_PART_AGE`] before `now`, and open in no program. Only the folder
/// itself, never its subfolders; nothing else is touched.
pub fn sweep_part_files<'a>(
    folders: impl IntoIterator<Item = &'a Path>,
    named: &HashSet<String>,
    now: SystemTime,
) -> Swept {
    sweep_part_files_named(folders, &|_| true, named, now)
}

/// [`sweep_part_files`], only for the part files whose name `wanted` picks.
pub(crate) fn sweep_part_files_named<'a>(
    folders: impl IntoIterator<Item = &'a Path>,
    wanted: &dyn Fn(&str) -> bool,
    named: &HashSet<String>,
    now: SystemTime,
) -> Swept {
    let mut running: Option<sysinfo::System> = None;
    let mut swept = Swept::default();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(pid) = part_file_pid(&name).filter(|_| wanted(&name)) else {
                continue;
            };
            if named.contains(&comparable_path(&path)) {
                swept.left_for_recovery.push(path);
                continue;
            }
            let old_enough = entry
                .metadata()
                .ok()
                .filter(std::fs::Metadata::is_file)
                .and_then(|m| age(&m, now))
                .is_some_and(|age| age >= ORPHAN_PART_AGE);
            if !old_enough {
                continue;
            }
            // Read once, and only when a part file is found.
            let sys = running.get_or_insert_with(crate::sys::process::snapshot);
            let alive =
                pid == std::process::id() || sys.process(sysinfo::Pid::from_u32(pid)).is_some();
            if !alive && check_not_in_use(&path).is_ok() && std::fs::remove_file(&path).is_ok() {
                swept.removed.push(path);
            }
        }
    }
    swept
}

#[cfg(test)]
#[path = "recover_tests.rs"]
mod tests;
