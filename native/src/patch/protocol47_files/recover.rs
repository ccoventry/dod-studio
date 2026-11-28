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
//!   no longer offered. A folder that is not there (a drive away) is left on
//!   record for next time.
//!
//! It runs when Studio starts, before each Find and before each Convert.
//! It also sweeps part files Studio's conversions left behind that no
//! record names (Studio closed between writing one and recording it).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::record::{self, ConvertEntry, EntryState, folder_present};
use super::swap::{ASIDE_SUFFIX, check_not_in_use, is_original_of, is_placed};
use crate::sys::file_move::move_no_replace;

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
    /// Demos in a folder that is not there now, or with a file another
    /// program holds: tried again next time.
    pub waiting: Vec<PathBuf>,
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
/// the module doc), saving each record it changes.
pub fn recover(record_dir: &Path) -> Recovered {
    let mut out = Recovered::default();
    for mut file in record::batches(record_dir) {
        let mut changed = false;
        for entry in &mut file.batch.entries {
            if !matches!(entry.state, EntryState::Converting | EntryState::Undoing) {
                continue;
            }
            if !folder_present(&entry.path) {
                out.waiting.push(entry.path.clone());
                continue;
            }
            let decided = match entry.state {
                EntryState::Converting => finish_convert(entry, &mut out.removed),
                _ => finish_undo(entry, &mut out.removed),
            };
            let Some(state) = decided else {
                out.waiting.push(entry.path.clone());
                continue;
            };
            match state {
                EntryState::Converted => out.converted.push(entry.path.clone()),
                EntryState::ChangedSince => out.changed.push(entry.path.clone()),
                _ => out.put_back.push(entry.path.clone()),
            }
            entry.state = state;
            entry.part = None;
            entry.aside = None;
            changed = true;
        }
        if changed && let Err(e) = record::save(&file) {
            crate::log_markdown(&crate::messages::protocol47::record_not_updated(
                file.path.display(),
                e,
            ));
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

/// What `path` holds for `entry`, or `None` when it can't be read now (in
/// use, a read error): nothing is decided then.
fn holds(path: &Path, entry: &ConvertEntry) -> Option<Holds> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Holds::Missing),
        Err(_) => return None,
    };
    Some(if is_placed(&bytes, entry.size_bytes, &entry.hash) {
        Holds::Placed
    } else if is_original_of(&bytes, entry.size_bytes, &entry.hash) {
        Holds::Original
    } else {
        Holds::Other
    })
}

/// Moves `from` to `to` when neither is held open by another program.
fn move_free(from: &Path, to: &Path) -> Option<()> {
    check_not_in_use(from).ok()?;
    move_no_replace(from, to).ok()
}

/// Removes Studio's own file at `path` (a part or moved-aside file the
/// record names) when it is there and can be read.
fn remove_ours(path: Option<&Path>, entry: &ConvertEntry, removed: &mut Vec<PathBuf>) {
    let Some(path) = path else { return };
    if holds(path, entry).is_some_and(|h| h != Holds::Missing) && std::fs::remove_file(path).is_ok()
    {
        removed.push(path.to_path_buf());
    }
}

/// The state a cut-short convert of `entry` ends in, doing the move that
/// finishes or rolls it back; `None` to wait.
fn finish_convert(entry: &ConvertEntry, removed: &mut Vec<PathBuf>) -> Option<EntryState> {
    let source = entry.part.as_deref().or(entry.twin.as_deref());
    match (holds(&entry.path, entry)?, holds(&entry.kept, entry)?) {
        // Both renames done; only the record was not saved.
        (Holds::Placed, Holds::Original) => Some(EntryState::Converted),
        // The original kept, nothing under its name yet.
        (Holds::Missing, Holds::Original) => {
            if let Some(source) = source
                && holds(source, entry)? == Holds::Placed
            {
                move_free(source, &entry.path)?;
                return Some(EntryState::Converted);
            }
            move_free(&entry.kept, &entry.path)?;
            remove_ours(entry.part.as_deref(), entry, removed);
            Some(EntryState::RolledBack)
        }
        // Nothing moved: the original is still under its name.
        (Holds::Original, _) => {
            remove_ours(entry.part.as_deref(), entry, removed);
            Some(EntryState::RolledBack)
        }
        _ => Some(EntryState::ChangedSince),
    }
}

/// The state a cut-short Undo of `entry` ends in, doing the move that
/// finishes it; `None` to wait.
fn finish_undo(entry: &ConvertEntry, removed: &mut Vec<PathBuf>) -> Option<EntryState> {
    match (holds(&entry.path, entry)?, holds(&entry.kept, entry)?) {
        // Nothing moved yet: it is still converted.
        (Holds::Placed, Holds::Original) => Some(EntryState::Converted),
        // The converted demo moved aside; the original not home yet.
        (Holds::Missing, Holds::Original) => {
            move_free(&entry.kept, &entry.path)?;
            remove_ours(entry.aside.as_deref(), entry, removed);
            Some(EntryState::Undone)
        }
        // The original is home; only the clean-up was cut short.
        (Holds::Original, Holds::Missing) => {
            remove_ours(entry.aside.as_deref(), entry, removed);
            Some(EntryState::Undone)
        }
        _ => Some(EntryState::ChangedSince),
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

/// Removes, in each of `folders`, the part files [`part_file_pid`] names
/// whose process is not running (so no Studio or `dod-studio-cli` is between
/// writing it and renaming it), made more than [`ORPHAN_PART_AGE`] before
/// `now`, and open in no program. Only the folder itself, never its
/// subfolders; nothing else is touched.
pub fn sweep_part_files<'a>(
    folders: impl IntoIterator<Item = &'a Path>,
    now: SystemTime,
) -> Vec<PathBuf> {
    let mut running: Option<sysinfo::System> = None;
    let mut removed = Vec::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(pid) = part_file_pid(&entry.file_name().to_string_lossy()) else {
                continue;
            };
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
                removed.push(path);
            }
        }
    }
    removed
}

#[cfg(test)]
#[path = "recover_tests.rs"]
mod tests;
