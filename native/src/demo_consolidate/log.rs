//! Consolidate's Undo log (#872): one file per batch, so a batch that is cut
//! off (Studio closed, a crash, a power cut) keeps the Undo for every demo it
//! moved.
//!
//! The log is written before the first demo moves, marked `running`, and
//! each move is a line in its journal (`<log>.journal`) BEFORE its files
//! move. At the end the log is written whole and the journal goes. A log
//! still marked `running` was cut off: its moves are its journal's lines,
//! less the files that never left ([`still_out`]). An Undo marks the log
//! `undoing` first, and one cut off is read the same way, so the next Undo
//! carries on with the files not back yet.
//!
//! Nothing here guards against a second Studio: a run and an Undo hold the
//! protocol-47 record lock from start to end.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::MovedPair;
use super::moving::part_of;
use crate::messages::consolidate as msg;
use crate::sys::volume::serial_of;
use crate::sys::windows_drive::resolve_links;

/// A batch's log file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct ConsolidateLog {
    pub(super) created_unix_secs: u64,
    pub(super) destination: String,
    pub(super) moves: Vec<MovedPair>,
    #[serde(default)]
    pub(super) undone: bool,
    /// The batch has not ended: its moves are in the journal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) running: bool,
    /// The serial number of the volume the destination was on
    /// (`sys::volume`): the same letter can be another stick now. `None` when
    /// it couldn't be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) volume: Option<u32>,
    /// An Undo of it has not ended.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) undoing: bool,
}

/// Whether a batch's demos can be looked for where it put them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Destination {
    /// The folder is there.
    There,
    /// It was deleted: its drive is there without it.
    Deleted,
    /// Its drive is away, or another one has its letter. A missing demo says
    /// nothing now.
    Away,
}

/// The volume `destination` is on, links followed.
fn volume_of(destination: &str) -> Option<u32> {
    serial_of(&resolve_links(Path::new(destination)))
}

impl ConsolidateLog {
    pub(super) fn destination_now(&self) -> Destination {
        let same_volume = match (self.volume, volume_of(&self.destination)) {
            (Some(then), Some(now)) => Some(then == now),
            _ => None,
        };
        let is_dir = Path::new(&self.destination).is_dir();
        match (is_dir, same_volume) {
            (_, Some(false)) | (false, None) => Destination::Away,
            (true, _) => Destination::There,
            (false, Some(true)) => Destination::Deleted,
        }
    }
}

/// The batch the Undo button would put back.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UndoableBatch {
    pub log: String,
    pub count: usize,
    pub destination: String,
    pub created_unix_secs: u64,
}

pub(super) fn new_log_path(log_dir: &Path, created: u64) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(log_dir)?;
    // Seconds plus a counter, so two batches in one second keep both logs.
    (0..1000)
        .map(|n| log_dir.join(format!("consolidate_{created}_{n:03}.json")))
        .find(|p| !p.exists())
        .ok_or_else(|| std::io::ErrorKind::AlreadyExists.into())
}

/// Writes the log whole, through a temporary file beside it, so a cut never
/// leaves half of one.
pub(super) fn save(path: &Path, log: &ConsolidateLog) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(log).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    let mut out = std::fs::File::create(&tmp)?;
    out.write_all(&json)?;
    out.sync_all()?;
    drop(out);
    // Studio's own log: replacing the last version is the point.
    std::fs::rename(&tmp, path)
}

fn journal_of(log: &Path) -> PathBuf {
    log.with_extension("journal")
}

/// A running batch's log.
pub(super) struct BatchLog {
    path: PathBuf,
    log: ConsolidateLog,
}

impl BatchLog {
    /// # Errors
    /// The log can't be written; the batch must not start, since what it
    /// moved could not be put back.
    pub(super) fn start(
        log_dir: &Path,
        created_unix_secs: u64,
        destination: &str,
    ) -> std::io::Result<Self> {
        let path = new_log_path(log_dir, created_unix_secs)?;
        let log = ConsolidateLog {
            created_unix_secs,
            destination: destination.to_string(),
            volume: volume_of(destination),
            running: true,
            ..ConsolidateLog::default()
        };
        save(&path, &log)?;
        Ok(Self { path, log })
    }

    /// Notes a move about to be done. Each line starts with a newline, so
    /// one torn by a full disk never swallows the next.
    ///
    /// # Errors
    /// The line can't be written; the demo must not move.
    pub(super) fn about_to_move(&self, pair: &MovedPair) -> std::io::Result<()> {
        let mut line = vec![b'\n'];
        line.extend(serde_json::to_vec(pair)?);
        line.push(b'\n');
        let mut journal = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(journal_of(&self.path))?;
        journal.write_all(&line)?;
        journal.sync_all()
    }

    /// The batch ended having moved `moves`. Returns the log that undoes it,
    /// or `None` when nothing moved. When it can't be written whole the
    /// running log and its journal stay, which undo the batch as well.
    pub(super) fn finish(mut self, moves: &[MovedPair]) -> Option<PathBuf> {
        if moves.is_empty() {
            remove(&journal_of(&self.path));
            remove(&self.path);
            return None;
        }
        self.log.moves = moves.to_vec();
        self.log.running = false;
        match save(&self.path, &self.log) {
            Ok(()) => remove(&journal_of(&self.path)),
            Err(e) => crate::log_markdown(&msg::log_not_saved(self.path.display(), e)),
        }
        Some(self.path)
    }
}

/// Removes one of this module's own files; a failure costs nothing (a
/// finished log never reads its journal) and is only logged.
fn remove(file: &Path) {
    if let Err(e) = std::fs::remove_file(file)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        crate::log_markdown(&msg::log_not_saved(file.display(), e));
    }
}

/// What of the move `pair` is left to undo: nothing when it never happened or
/// was put back whole. Told file by file, since a cut can fall between a demo
/// and its kept original: one of them back leaves the other. A file at its
/// old place and not at the new one is back; one at neither (a drive
/// unplugged) says nothing, so it is still out.
pub(super) fn still_out(pair: &MovedPair) -> Vec<MovedPair> {
    let is_back = |at: &str| {
        pair.files().any(|(from, to)| {
            to == at && Path::new(from).is_file() && Path::new(to).symlink_metadata().is_err()
        })
    };
    pair.part(|at| !is_back(at))
}

/// The log at `path`, a running one with its journal's moves. `None` for a
/// file that holds no log.
///
/// # Errors
/// The log or its journal is there and can't be read now (a virus scan has
/// it open): what the batch moved isn't known, so nothing may be decided from
/// it. Only a journal that isn't there is an empty one.
fn read_all(path: &Path) -> std::io::Result<Option<ConsolidateLog>> {
    let Ok(mut log) = serde_json::from_slice::<ConsolidateLog>(&std::fs::read(path)?) else {
        return Ok(None);
    };
    if log.running {
        let journal = match std::fs::read(journal_of(path)) {
            Ok(journal) => journal,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        log.moves = journal
            .split(|b| *b == b'\n')
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect();
    }
    Ok(Some(log))
}

/// The log at `path`, a cut-off one with only the moves left to undo, or
/// with all of them while its drive is away.
///
/// # Errors
/// As [`read_all`].
fn read(path: &Path) -> std::io::Result<Option<ConsolidateLog>> {
    let mut log = read_all(path)?;
    // With its drive away, another file at a demo's old place would read as
    // the demo back home, and an older batch be undone in this one's place.
    if let Some(log) = log
        .as_mut()
        .filter(|l| (l.running || l.undoing) && l.destination_now() != Destination::Away)
    {
        log.moves = log.moves.iter().flat_map(still_out).collect();
    }
    Ok(log)
}

/// The logs in `log_dir`, newest first (their names sort by time).
fn logs(log_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("consolidate_"))
                && p.extension().is_some_and(|e| e == "json")
        })
        .collect();
    paths.sort();
    paths.reverse();
    paths
}

/// The newest batch not undone yet, with the moves left to undo.
///
/// # Errors
/// A log newer than any that can be undone can't be read now: an older batch
/// must not be undone in its place.
pub(super) fn newest(log_dir: &Path) -> std::io::Result<Option<(PathBuf, ConsolidateLog)>> {
    for path in logs(log_dir) {
        match read(&path)? {
            Some(log) if !log.undone && !log.moves.is_empty() => return Ok(Some((path, log))),
            _ => {}
        }
    }
    Ok(None)
}

/// The newest batch not undone yet. `None` too while its log can't be read.
pub fn undoable(log_dir: &Path) -> Option<UndoableBatch> {
    newest(log_dir).ok()?.map(|(path, log)| UndoableBatch {
        log: path.to_string_lossy().into_owned(),
        count: log.moves.len(),
        destination: log.destination,
        created_unix_secs: log.created_unix_secs,
    })
}

/// Marks the log at `path` as being undone, its moves written whole and its
/// journal gone.
///
/// # Errors
/// The log can't be written; nothing must be put back, or the next Undo
/// could not tell what is left.
pub(super) fn start_undo(path: &Path, log: &mut ConsolidateLog) -> std::io::Result<()> {
    log.running = false;
    log.undoing = true;
    save(path, log)?;
    remove(&journal_of(path));
    Ok(())
}

/// Clears up after batches and Undos that were cut off: removes the
/// half-written copies ([`part_of`]) they left, and a log with no move left
/// to undo, unless its drive is away: a demo not seen there says nothing. The
/// caller holds the record lock, so none of them still runs.
pub(super) fn clear_cut_off(log_dir: &Path) {
    for path in logs(log_dir) {
        // A log that can't be read now is left for the next run.
        let Ok(Some(log)) = read_all(&path) else {
            continue;
        };
        if !log.running && !log.undoing {
            continue;
        }
        for (from, to) in log.moves.iter().flat_map(MovedPair::files) {
            for file in [from, to] {
                // Studio's own half-written copy, never a demo; one that
                // can't go is written over by the next copy to that name.
                let _ = std::fs::remove_file(part_of(Path::new(file)));
            }
        }
        if log.destination_now() != Destination::Away
            && log.moves.iter().all(|pair| still_out(pair).is_empty())
        {
            remove(&journal_of(&path));
            remove(&path);
        }
    }
}
