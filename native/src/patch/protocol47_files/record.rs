//! The record of in-place conversions that Undo reads (#1553): one JSON file
//! per batch in Studio's app data folder (`protocol47_converts\`), the way
//! Rename Demos keeps its undo logs (`demo_rename`), so an Undo still works
//! after Studio restarts.
//!
//! A batch's file is created when the batch starts. Each demo is written to
//! it twice: as [`EntryState::Converting`] (or [`EntryState::Undoing`])
//! before its first rename, naming every file the step will touch, and with
//! its result after the last one. So a step cut short (Studio closed, a
//! crash, the drive pulled) is always on record, and `recover` can finish
//! it or put it back. Each rewrite goes through a temporary file, flushed to
//! disk, and a rename, so a crash mid-write leaves the last whole record.

use hl_demo_auditor::comparable_path;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The record's folder inside Studio's app data folder.
pub const RECORD_FOLDER: &str = "protocol47_converts";

/// What became of one converted demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    /// About to be converted: the renames may be half done (`recover`).
    Converting,
    /// Converted, and not undone yet.
    Converted,
    /// About to be put back: the renames may be half done (`recover`).
    Undoing,
    /// Undo put the original back.
    Undone,
    /// A convert cut short before it finished was put back as it was
    /// (`recover`): the demo is the original again, under its name.
    RolledBack,
    /// The files changed after Studio placed them (the converted demo was
    /// edited, or the kept original is gone or replaced), so Undo refused and
    /// the record no longer applies. Nothing was moved.
    ChangedSince,
    /// The user asked Studio to stop offering its Undo; the files stay.
    Forgotten,
}

/// One demo a batch converted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvertEntry {
    /// The demo's name, which the converted demo now has.
    pub path: PathBuf,
    /// Where the original was kept: `<stem>_p47.dem` beside it.
    pub kept: PathBuf,
    /// The converted demo's size and FNV-1a hash (16 hex digits) as Studio
    /// placed it: Undo removes it only while it still is that, and keeps a
    /// file at `kept` as the original only when converting it gives this.
    pub size_bytes: u64,
    pub hash: String,
    /// The `_p48` copy that was adopted as the converted demo, when one was:
    /// Undo moves it back to this name instead of removing it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twin: Option<PathBuf>,
    /// While [`EntryState::Converting`]: the part file the converted demo
    /// was written to (none when a twin is adopted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<PathBuf>,
    /// While [`EntryState::Undoing`]: where the converted demo is moved
    /// aside before the original comes back (none when it goes back to its
    /// twin name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aside: Option<PathBuf>,
    /// The serial number of the volume the demo's folder was on
    /// (`sys::volume`): another stick at the same drive letter is another
    /// volume, and its files say nothing about these. `None` in records made
    /// before it was kept, or when it couldn't be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    pub state: EntryState,
}

impl ConvertEntry {
    /// Every file this entry names: the demo, its kept original, and the
    /// twin, part or moved-aside name when it has one.
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        [
            Some(&self.path),
            Some(&self.kept),
            self.twin.as_ref(),
            self.part.as_ref(),
            self.aside.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(PathBuf::as_path)
    }
}

/// One batch's record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvertBatch {
    pub created_unix_secs: u64,
    pub entries: Vec<ConvertEntry>,
}

/// A batch and the file it is kept in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchFile {
    pub path: PathBuf,
    pub batch: ConvertBatch,
}

/// How many names [`start_batch`] tries for one second.
const NAME_TRIES: u32 = 1000;

/// Creates a new, empty batch file in `dir`:
/// `convert_<secs>_<nnn>.json`, never one that exists already.
///
/// # Errors
/// The folder or the file can't be created.
pub fn start_batch(dir: &Path, created_unix_secs: u64) -> std::io::Result<BatchFile> {
    std::fs::create_dir_all(dir)?;
    let batch = ConvertBatch {
        created_unix_secs,
        entries: Vec::new(),
    };
    for n in 0..NAME_TRIES {
        let path = dir.join(format!("convert_{created_unix_secs}_{n:03}.json"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => {
                let file = BatchFile { path, batch };
                save(&file)?;
                return Ok(file);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// The temporary file [`save`] writes beside `record`: named for this
/// process, so two Studios never write one temporary file.
pub fn tmp_path(record: &Path) -> PathBuf {
    record.with_extension(format!("json.{}.tmp", std::process::id()))
}

/// Writes `file`'s batch to its file, through a temporary file beside it
/// that is flushed to disk first: a power cut after the rename must not
/// leave an empty record where the last whole one was.
///
/// # Errors
/// The record can't be written; the last whole one stays.
pub fn save(file: &BatchFile) -> std::io::Result<()> {
    use std::io::Write;
    let json = serde_json::to_vec_pretty(&file.batch).map_err(std::io::Error::other)?;
    let tmp = tmp_path(&file.path);
    let mut out = std::fs::File::create(&tmp)?;
    out.write_all(&json)?;
    out.sync_all()?;
    drop(out);
    // Our own record file: replacing the last version is the point.
    std::fs::rename(&tmp, &file.path)
}

/// The batch at `path`, read fresh.
pub fn read(path: &Path) -> Option<BatchFile> {
    let batch = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(BatchFile {
        path: path.to_path_buf(),
        batch,
    })
}

/// Every batch in `dir`, newest first. Unreadable files are skipped.
pub fn batches(dir: &Path) -> Vec<BatchFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("convert_"))
                && p.extension().is_some_and(|e| e == "json")
        })
        .collect();
    paths.sort_by_key(|p| std::cmp::Reverse(batch_order(p)));
    paths.into_iter().filter_map(|path| read(&path)).collect()
}

/// A batch file's place in time, from its name: seconds, then the counter.
fn batch_order(path: &Path) -> (u64, u32) {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut parts = stem.trim_start_matches("convert_").split('_');
    let secs = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let n = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (secs, n)
}

/// Two spellings of one path compare equal (Windows paths ignore case, take
/// either slash and may carry `\\?\`).
pub fn same_path(a: &Path, b: &Path) -> bool {
    comparable_path(a) == comparable_path(b)
}

/// One entry of one batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Live {
    /// The record it is in.
    pub record: PathBuf,
    pub index: usize,
    pub entry: ConvertEntry,
}

impl EntryState {
    /// Whether an entry in this state still speaks for its files: converted
    /// (Undo can put it back) or a step cut short (recovery finishes it).
    /// The rest are history.
    pub fn is_live(self) -> bool {
        matches!(self, Self::Converted | Self::Converting | Self::Undoing)
    }
}

/// Whether two recorded volumes can be the same one: equal, or either not
/// known (a record from before volumes were kept).
fn same_volume(a: Option<u32>, b: Option<u32>) -> bool {
    a.is_none() || b.is_none() || a == b
}

/// Whether an entry recorded on `entry` is on another volume than the one
/// the files are on now (`now`, None when its serial can't be read): an
/// entry with a volume recorded is another's when the serial can't say
/// otherwise, so only its own files (holds_its_files) make it this one
/// (#1561). An entry with none recorded may be any.
fn other_volume(entry: Option<u32>, now: Option<u32>) -> bool {
    match (entry, now) {
        (Some(recorded), Some(now)) => recorded != now,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

/// Whether retiring a demo on `volume` retires an entry recorded on
/// `entry`: the same volume, or an entry whose volume is not known (it may
/// be this one). A demo whose volume is not known (its serial unreadable)
/// can't speak for a known one, so it retires only entries with none:
/// another stick's entry for the path stays (#1561).
fn retires(volume: Option<u32>, entry: Option<u32>) -> bool {
    entry.is_none() || volume == entry
}

/// The entry a demo is named by (#1561). Two sticks used at one drive
/// letter can hold entries for the same path, so a row of the page says
/// which: its path and the record and index it was listed from. The page
/// sends all three, and a row missing one is refused when it is read, never
/// matched by its path instead.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EntryRef {
    pub path: PathBuf,
    pub record: PathBuf,
    pub index: usize,
}

/// The entry of `entries` that `row` names: only the entry it was listed
/// from, while it still names the row's path (a list made before a change
/// says nothing about another entry).
pub fn find_entry<'a>(entries: &'a [Live], row: &EntryRef) -> Option<&'a Live> {
    entries.iter().find(|l| {
        l.index == row.index
            && same_path(&l.entry.path, &row.path)
            && same_path(&l.record, &row.record)
    })
}

/// Every entry that still speaks for its demo (converted, or a step cut
/// short), newest batch first: one per demo path and volume. An older
/// batch's live entry for the demo a newer live entry also names says
/// nothing any more, so it is left out and never offered. History (undone,
/// rolled back, changed since, forgotten) never hides a live entry: Rename
/// Demos can move a converted pair onto a name an older, undone demo had,
/// and that pair must stay offered. The same path on another volume
/// (another stick at the letter) is another demo. A newer entry hides
/// exactly the older ones it would retire ([`retires`]): a newer entry with
/// no volume hides only older ones with none, so retiring it (Forget, Undo,
/// a new convert) never brings back an older one it was hiding.
pub fn live_entries(dir: &Path) -> Vec<Live> {
    let mut seen: Vec<(String, Option<u32>)> = Vec::new();
    let mut out = Vec::new();
    for b in batches(dir) {
        // Newest entry first within a batch too: a demo picked twice.
        for (index, entry) in b.batch.entries.into_iter().enumerate().rev() {
            if !entry.state.is_live() {
                continue;
            }
            let key = comparable_path(&entry.path);
            if seen
                .iter()
                .any(|(p, v)| *p == key && retires(*v, entry.volume))
            {
                continue;
            }
            seen.push((key, entry.volume));
            out.push(Live {
                record: b.path.clone(),
                index,
                entry,
            });
        }
    }
    out
}

/// After a new convert of `entry`'s demo (`record`'s entry `index`), every
/// older live entry for that demo on its volume says nothing any more: its
/// converted demo was replaced by the original outside Studio, or the new
/// one could not have been converted. Each is marked
/// [`EntryState::ChangedSince`], so it is never offered again once the new
/// one is undone or forgotten. Returns how many.
///
/// # Errors
/// A record could not be saved.
pub fn supersede_older(dir: &Path, record: &Path, index: usize) -> std::io::Result<usize> {
    let Some(newer) = read(record).and_then(|b| b.batch.entries.get(index).cloned()) else {
        return Ok(0);
    };
    retire(
        dir,
        &newer.path,
        newer.volume,
        Some((record, index)),
        EntryState::ChangedSince,
    )
}

/// Puts every live entry for `demo` on `volume` (but `except`, a record
/// and an index) in `state`, in every record: the one offered and the older
/// ones it hides, so none comes back after ([`retires`] says which volumes
/// count). Returns how many.
///
/// # Errors
/// A record could not be saved.
pub fn retire(
    dir: &Path,
    demo: &Path,
    volume: Option<u32>,
    except: Option<(&Path, usize)>,
    state: EntryState,
) -> std::io::Result<usize> {
    let mut count = 0;
    for mut file in batches(dir) {
        let mut touched = false;
        for (i, e) in file.batch.entries.iter_mut().enumerate() {
            let spared = except.is_some_and(|(r, n)| r == file.path && n == i);
            if !spared && e.state.is_live() && same_path(&e.path, demo) && retires(volume, e.volume)
            {
                e.state = state;
                touched = true;
                count += 1;
            }
        }
        if touched {
            save(&file)?;
        }
    }
    Ok(count)
}

/// Why an entry's files are away: nothing can be told about them now, so
/// nothing is decided and it is tried again later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Away {
    /// The demo's folder is not there (a drive unplugged, a share away).
    FolderMissing,
    /// The folder is on another volume than the one recorded, and the
    /// files there are not the ones Studio placed (another stick at the
    /// same letter).
    OtherVolume,
    /// Not one of the files the entry names is there (another stick from
    /// before volumes were recorded; demos at a drive root, whose "folder"
    /// is always there; or the files deleted, which Forget is for).
    NoFiles,
}

impl std::fmt::Display for Away {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::messages::protocol47 as m;
        f.write_str(match self {
            Self::FolderMissing => m::AWAY_FOLDER_MISSING,
            Self::OtherVolume => m::AWAY_OTHER_VOLUME,
            Self::NoFiles => m::AWAY_NO_FILES,
        })
    }
}

/// Whether `entry`'s files are away, and why ([`Away`]).
pub fn away(entry: &ConvertEntry) -> Option<Away> {
    away_by(entry, &crate::sys::volume::serial_of)
}

/// Whether `entry`'s files are away ([`away`]).
pub fn is_away(entry: &ConvertEntry) -> bool {
    away(entry).is_some()
}

/// [`away`], reading the volume's serial with `serial_of`. Another serial
/// alone is not away: a library copied to a new drive at the same letter,
/// or a drive formatted and restored, has a new serial and the same files.
/// Those are told by their contents, as Undo and recovery tell them anyway.
fn away_by(entry: &ConvertEntry, serial_of: &dyn Fn(&Path) -> Option<u32>) -> Option<Away> {
    let Some(folder) = entry.path.parent().filter(|f| f.is_dir()) else {
        return Some(Away::FolderMissing);
    };
    if let (Some(recorded), Some(now)) = (entry.volume, serial_of(folder))
        && recorded != now
        && !holds_its_files(entry)
    {
        return Some(Away::OtherVolume);
    }
    (!entry.files().any(Path::exists)).then_some(Away::NoFiles)
}

/// Whether one of the files `entry` names still holds what Studio placed:
/// the converted demo (at its name, the twin's, a part or moved-aside
/// file) or its original at the kept name. Each is checked by size before
/// it is read.
fn holds_its_files(entry: &ConvertEntry) -> bool {
    use super::swap::{is_original_of, is_placed};
    let sized = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.len() == entry.size_bytes);
    let read = |p: &Path| sized(p).then(|| std::fs::read(p).ok()).flatten();
    let placed = [
        Some(&entry.path),
        entry.twin.as_ref(),
        entry.part.as_ref(),
        entry.aside.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|p| read(p).is_some_and(|b| is_placed(&b, entry.size_bytes, &entry.hash)));
    placed || read(&entry.kept).is_some_and(|b| is_original_of(&b, entry.size_bytes, &entry.hash))
}

/// Every live entry recorded on another volume than its folder is on now
/// whose files are still the ones Studio placed (a library copied to a new
/// drive, a drive restored) takes the volume it is on now, so the next look
/// need not read its files again. The caller holds the record lock.
/// Returns how many.
///
/// # Errors
/// A record could not be saved.
pub fn adopt_volumes(dir: &Path) -> std::io::Result<usize> {
    adopt_volumes_by(dir, &crate::sys::volume::serial_of)
}

/// [`adopt_volumes`], reading the volume's serial with `serial_of`.
fn adopt_volumes_by(
    dir: &Path,
    serial_of: &dyn Fn(&Path) -> Option<u32>,
) -> std::io::Result<usize> {
    let mut count = 0;
    for mut file in batches(dir) {
        let mut touched = false;
        for e in file.batch.entries.iter_mut().filter(|e| e.state.is_live()) {
            let now = e.path.parent().filter(|f| f.is_dir()).and_then(serial_of);
            if let (Some(recorded), Some(now)) = (e.volume, now)
                && recorded != now
                && holds_its_files(e)
            {
                e.volume = Some(now);
                touched = true;
                count += 1;
            }
        }
        if touched {
            save(&file)?;
        }
    }
    Ok(count)
}

/// The live entries Undo can work on: converted, and not away.
pub fn undoable_entries(dir: &Path) -> Vec<Live> {
    live_entries(dir)
        .into_iter()
        .filter(|l| l.entry.state == EntryState::Converted && !is_away(&l.entry))
        .collect()
}

/// The live entries of a step cut short (converting or undoing) that
/// recovery could not finish yet: their files are away or in use. Forget
/// stops one waiting for good.
pub fn cut_short_entries(dir: &Path) -> Vec<Live> {
    live_entries(dir)
        .into_iter()
        .filter(|l| matches!(l.entry.state, EntryState::Converting | EntryState::Undoing))
        .collect()
}

/// Every part or moved-aside file a live entry names: Studio's own files
/// that recovery may still need, so the part-file sweep leaves them to it.
/// One a forgotten or older entry names is nobody's, and the sweep's own
/// rules (age, process, open) decide it.
pub fn named_part_files(dir: &Path) -> HashSet<String> {
    live_entries(dir)
        .iter()
        .flat_map(|l| l.entry.part.iter().chain(l.entry.aside.iter()))
        .map(|p| comparable_path(p))
        .collect()
}

/// Whether any record names `demo`, as a demo or a kept original, in any
/// state: Rename Demos then rewrites the record, and takes the lock first.
pub fn names(dir: &Path, demo: &Path) -> bool {
    batches(dir).iter().any(|b| {
        b.batch
            .entries
            .iter()
            .any(|e| same_path(&e.path, demo) || same_path(&e.kept, demo))
    })
}

/// Why the record could not follow a rename.
#[derive(Debug)]
pub enum FollowError {
    /// A live entry not being moved already names this path: two live
    /// entries for one file would hide one of them.
    Taken(PathBuf),
    /// A record could not be written; none was changed.
    Io(std::io::Error),
}

impl std::fmt::Display for FollowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::messages::protocol47 as m;
        match self {
            Self::Taken(path) => f.write_str(&m::follow_taken(path.display())),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

/// After Rename Demos renamed files (`moves`: each `(from, to)`, the demo
/// and its kept originals) in a folder on `volume`, every entry naming a
/// `from` as its demo or its kept original follows it, so Undo finds the
/// files under their new names; but not an entry recorded on another
/// volume, unless the renamed files are its own: that is another stick
/// used at the same letter (#1561). All records change or none do: each
/// new record is written to a temporary file first, and only once all are
/// written are they renamed in. Refused when a live entry not being moved
/// already names a `to` on the same volume. Returns how many entries
/// changed. The caller holds the lock.
///
/// # Errors
/// [`FollowError`]; no record was changed.
pub fn follow_rename(
    dir: &Path,
    moves: &[(PathBuf, PathBuf)],
    volume: Option<u32>,
) -> Result<usize, FollowError> {
    let is_from = |p: &Path| moves.iter().any(|(from, _)| same_path(p, from));
    let mut changed = 0;
    let mut moved_volumes = Vec::new();
    let mut touched: Vec<BatchFile> = Vec::new();
    for mut file in batches(dir) {
        let mut this_file = false;
        for e in &mut file.batch.entries {
            let mut renamed = e.clone();
            let mut this = false;
            for (from, to) in moves {
                if same_path(&renamed.path, from) {
                    renamed.path = to.clone();
                    this = true;
                }
                if same_path(&renamed.kept, from) {
                    renamed.kept = to.clone();
                    this = true;
                }
            }
            let another_sticks =
                this && other_volume(e.volume, volume) && !holds_its_files(&renamed);
            if !this || another_sticks {
                continue;
            }
            *e = renamed;
            if e.state.is_live() {
                moved_volumes.push(e.volume);
            }
            changed += usize::from(this);
            this_file |= this;
        }
        if this_file {
            touched.push(file);
        }
    }
    if touched.is_empty() {
        return Ok(0);
    }
    for l in live_entries(dir) {
        if is_from(&l.entry.path) || is_from(&l.entry.kept) {
            continue;
        }
        for (_, to) in moves {
            if (same_path(&l.entry.path, to) || same_path(&l.entry.kept, to))
                && moved_volumes
                    .iter()
                    .any(|v| same_volume(*v, l.entry.volume))
            {
                return Err(FollowError::Taken(to.clone()));
            }
        }
    }
    save_all(&touched).map_err(FollowError::Io)?;
    Ok(changed)
}

/// The temporary file [`save_all`] writes beside `record`, apart from
/// [`tmp_path`] so a [`save`] of the same record never meets it.
fn follow_tmp_path(record: &Path) -> PathBuf {
    record.with_extension(format!("json.{}.follow.tmp", std::process::id()))
}

/// Writes every batch in `files` or none: all to temporary files first
/// (flushed), then each renamed in. A rename that fails puts back the
/// records already renamed in, from what they were.
fn save_all(files: &[BatchFile]) -> std::io::Result<()> {
    use std::io::Write;
    let remove_tmps = || {
        for f in files {
            let _ = std::fs::remove_file(follow_tmp_path(&f.path));
        }
    };
    for f in files {
        let written = serde_json::to_vec_pretty(&f.batch)
            .map_err(std::io::Error::other)
            .and_then(|json| {
                let mut out = std::fs::File::create(follow_tmp_path(&f.path))?;
                out.write_all(&json)?;
                out.sync_all()
            });
        if let Err(e) = written {
            remove_tmps();
            return Err(e);
        }
    }
    let before: Vec<Option<BatchFile>> = files.iter().map(|f| read(&f.path)).collect();
    for (i, f) in files.iter().enumerate() {
        // Our own record files: replacing them is the point.
        if let Err(e) = std::fs::rename(follow_tmp_path(&f.path), &f.path) {
            for old in before[..i].iter().flatten() {
                if let Err(back) = save(old) {
                    crate::log_markdown(&crate::messages::protocol47::record_not_updated(
                        old.path.display(),
                        back,
                    ));
                }
            }
            remove_tmps();
            return Err(e);
        }
    }
    Ok(())
}

/// Finishes the Rename Demos a Studio that is no longer running was in the
/// middle of ([`save_all`]'s temporary files, written after the files moved
/// and before the records were renamed in): a temporary file whose record
/// differs from it only in the paths of entries whose files are now at the
/// new names, and still the ones Studio placed, replaces that record, so
/// Undo finds the demos under their new names. Any other temporary file is
/// left for [`remove_stale_tmps`]. Returns the records finished. The caller
/// holds the record lock.
pub fn complete_follow_tmps(dir: &Path, alive: &dyn Fn(u32) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut completed = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        let Some(pid) = tmp_pid(&lower).filter(|_| lower.ends_with(".follow.tmp")) else {
            continue;
        };
        let Some(end) = lower.find(".json.").map(|at| at + ".json".len()) else {
            continue;
        };
        let record = dir.join(&name[..end]);
        if pid != std::process::id()
            && !alive(pid)
            && follow_was_finished(&record, &entry.path())
            // Our own record file: replacing it is the point.
            && std::fs::rename(entry.path(), &record).is_ok()
        {
            completed.push(record);
        }
    }
    completed
}

/// Whether `tmp` is `record` with the renames that moved the files written
/// in, and the files are where it says ([`complete_follow_tmps`]).
fn follow_was_finished(record: &Path, tmp: &Path) -> bool {
    let (Some(now), Some(then)) = (read(record), read(tmp)) else {
        return false;
    };
    if now.batch.created_unix_secs != then.batch.created_unix_secs
        || now.batch.entries.len() != then.batch.entries.len()
    {
        return false;
    }
    let mut moved = false;
    for (old, new) in now.batch.entries.iter().zip(&then.batch.entries) {
        if old == new {
            continue;
        }
        let mut same_but_paths = old.clone();
        same_but_paths.path.clone_from(&new.path);
        same_but_paths.kept.clone_from(&new.kept);
        let went = |from: &Path, to: &Path| same_path(from, to) || (to.exists() && !from.exists());
        if same_but_paths != *new
            || !went(&old.path, &new.path)
            || !went(&old.kept, &new.kept)
            || !holds_its_files(new)
        {
            return false;
        }
        moved = true;
    }
    moved
}

/// Removes the temporary record files ([`tmp_path`], and [`save_all`]'s)
/// in `dir` left by a Studio that is no longer running (`alive` says which
/// process ids run): a crash between writing one and renaming it in.
/// Returns the ones removed. The caller holds the record lock.
pub fn remove_stale_tmps(dir: &Path, alive: &dyn Fn(u32) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let Some(pid) = tmp_pid(&name) else { continue };
        let path = entry.path();
        if pid != std::process::id() && !alive(pid) && std::fs::remove_file(&path).is_ok() {
            removed.push(path);
        }
    }
    removed
}

/// The process id in a temporary record file's name:
/// `convert_<...>.json.<pid>.tmp` or `convert_<...>.json.<pid>.follow.tmp`.
fn tmp_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("convert_")?;
    let rest = rest
        .strip_suffix(".follow.tmp")
        .or_else(|| rest.strip_suffix(".tmp"))?;
    let (_, pid) = rest.rsplit_once(".json.")?;
    (!pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()))
        .then(|| pid.parse().ok())
        .flatten()
}

/// The newest record with an entry Undo can work on, and those entries.
/// A batch whose demos are all on a drive that is away is passed over for
/// an older one, so it never holds "Undo Last Convert" while it can't run.
pub fn newest_undoable(dir: &Path) -> Option<(PathBuf, Vec<Live>)> {
    let entries = undoable_entries(dir);
    let record = entries.first()?.record.clone();
    let mine = entries.into_iter().filter(|l| l.record == record).collect();
    Some((record, mine))
}

/// The live entry for `demo`, when Undo can work on it.
pub fn entry_for(dir: &Path, demo: &Path) -> Option<Live> {
    undoable_entries(dir)
        .into_iter()
        .find(|l| same_path(&l.entry.path, demo))
}

/// Every live entry still converted, newest first.
pub fn converted_entries(dir: &Path) -> Vec<Live> {
    live_entries(dir)
        .into_iter()
        .filter(|l| l.entry.state == EntryState::Converted)
        .collect()
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
