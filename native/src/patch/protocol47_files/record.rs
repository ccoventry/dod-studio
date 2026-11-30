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
/// which: the page only ever sends [`EntryRef::Listed`], with every field,
/// and a row missing one is refused when it is read, never matched by its
/// path instead.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "ListedRow")]
pub enum EntryRef {
    /// A row of the page: its path and the record and index it was listed
    /// from.
    Listed {
        path: PathBuf,
        record: PathBuf,
        index: usize,
    },
    /// A demo named by its path alone, by a caller with no listing.
    ByPath(PathBuf),
}

/// What the page sends for a row: all three fields, none optional.
#[derive(Deserialize)]
struct ListedRow {
    path: PathBuf,
    record: PathBuf,
    index: usize,
}

impl From<ListedRow> for EntryRef {
    fn from(row: ListedRow) -> Self {
        Self::Listed {
            path: row.path,
            record: row.record,
            index: row.index,
        }
    }
}

impl EntryRef {
    /// A demo known by its path alone.
    pub fn path(path: impl Into<PathBuf>) -> Self {
        Self::ByPath(path.into())
    }

    /// The demo's path.
    pub fn demo(&self) -> &Path {
        match self {
            Self::Listed { path, .. } | Self::ByPath(path) => path,
        }
    }
}

/// The entry of `entries` that `row` names. A listed row: only the entry it
/// was listed from, while it still names the row's path (a list made before
/// a change says nothing about another entry). By path alone: the first
/// entry for it whose files are not away, else the first.
pub fn find_entry<'a>(entries: &'a [Live], row: &EntryRef) -> Option<&'a Live> {
    let mut at_path = entries
        .iter()
        .filter(|l| same_path(&l.entry.path, row.demo()));
    if let EntryRef::Listed { record, index, .. } = row {
        return at_path.find(|l| l.index == *index && same_path(&l.record, record));
    }
    let at_path: Vec<&Live> = at_path.collect();
    at_path
        .iter()
        .find(|l| !is_away(&l.entry))
        .or_else(|| at_path.first())
        .copied()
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
                this && !same_volume(e.volume, volume) && !holds_its_files(&renamed);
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
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn entry(path: &Path, state: EntryState) -> ConvertEntry {
        ConvertEntry {
            path: path.to_path_buf(),
            kept: path.with_extension("kept"),
            size_bytes: 1,
            hash: "00".into(),
            twin: None,
            part: None,
            aside: None,
            volume: None,
            state,
        }
    }

    /// `path` as a file on disk, so its entry is not away.
    fn on_disk(path: &Path) -> &Path {
        std::fs::write(path, b"x").unwrap();
        path
    }

    #[test]
    fn a_batch_is_kept_on_disk_and_read_back_newest_first() {
        let dir = Scratch::new("p47_record_order");
        let demo = on_disk(&dir.join("a.dem")).to_path_buf();
        let mut first = start_batch(dir.path(), 100).unwrap();
        first
            .batch
            .entries
            .push(entry(&demo, EntryState::Converted));
        save(&first).unwrap();
        let second = start_batch(dir.path(), 100).unwrap();
        assert_ne!(first.path, second.path);
        let third = start_batch(dir.path(), 99).unwrap();

        let read = batches(dir.path());
        assert_eq!(
            read.iter().map(|b| &b.path).collect::<Vec<_>>(),
            vec![&second.path, &first.path, &third.path]
        );
        assert_eq!(read[1].batch, first.batch);
        // The empty newer batch has nothing to undo: Undo reaches the first.
        assert_eq!(newest_undoable(dir.path()).unwrap().0, first.path);
        // No temporary file is left beside it.
        assert!(!tmp_path(&first.path).exists());
    }

    #[test]
    fn an_entry_is_found_by_any_spelling_of_its_path_while_still_converted() {
        let dir = Scratch::new("p47_record_entry");
        let mut b = start_batch(dir.path(), 5).unwrap();
        b.batch
            .entries
            .push(entry(&dir.join("gone.dem"), EntryState::Undone));
        b.batch.entries.push(entry(
            on_disk(&dir.join("Match.dem")),
            EntryState::Converted,
        ));
        save(&b).unwrap();
        let spelled = format!(
            "{}/match.DEM",
            dir.path().to_string_lossy().replace('\\', "/")
        );
        let found = entry_for(dir.path(), Path::new(&spelled)).unwrap();
        assert_eq!((found.record, found.index), (b.path, 1));
        assert!(entry_for(dir.path(), &dir.join("gone.dem")).is_none());
        assert_eq!(converted_entries(dir.path()).len(), 1);
    }

    /// Two live records naming one demo give one entry, the newer: the
    /// older one is never offered, even while it still says "converted".
    #[test]
    fn an_older_record_of_the_same_demo_is_dead() {
        let dir = Scratch::new("p47_record_dead");
        let demo = on_disk(&dir.join("a.dem")).to_path_buf();
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&demo, EntryState::Converted));
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&demo, EntryState::Converting));
        save(&new).unwrap();
        let live = live_entries(dir.path());
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].record, new.path);
        assert!(converted_entries(dir.path()).is_empty());
        assert!(newest_undoable(dir.path()).is_none());
    }

    /// History never hides a live entry: a converted pair Rename Demos moved
    /// onto the name of a demo a newer batch converted and undid stays
    /// offered.
    #[test]
    fn a_newer_undone_entry_never_hides_a_live_one() {
        let dir = Scratch::new("p47_record_dead_no_shadow");
        let demo = on_disk(&dir.join("b.dem")).to_path_buf();
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&demo, EntryState::Converted));
        save(&old).unwrap();
        for state in [EntryState::Undone, EntryState::Forgotten] {
            let mut new = start_batch(dir.path(), 2).unwrap();
            new.batch.entries.push(entry(&demo, state));
            save(&new).unwrap();
        }
        assert_eq!(newest_undoable(dir.path()).unwrap().0, old.path);
    }

    /// The same path on two volumes (two sticks used at one letter) is two
    /// demos: a newer entry on one never hides a step cut short on the other.
    #[test]
    fn the_same_path_on_another_volume_is_another_demo() {
        let dir = Scratch::new("p47_record_two_volumes");
        let demo = dir.join("a.dem");
        let mut old = start_batch(dir.path(), 1).unwrap();
        let mut cut_short = entry(&demo, EntryState::Converting);
        cut_short.volume = Some(1);
        old.batch.entries.push(cut_short);
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        let mut other = entry(&demo, EntryState::Converted);
        other.volume = Some(2);
        new.batch.entries.push(other.clone());
        save(&new).unwrap();
        assert_eq!(live_entries(dir.path()).len(), 2);
        assert_eq!(cut_short_entries(dir.path())[0].record, old.path);
        // A newer entry with no volume can't speak for a known one, as in
        // `retires`, so it does not hide it either (#1561 review).
        other.volume = None;
        new.batch.entries[0] = other.clone();
        save(&new).unwrap();
        assert_eq!(cut_short_entries(dir.path())[0].record, old.path);
        // A newer entry on the same volume does hide it.
        other.volume = Some(1);
        new.batch.entries[0] = other;
        save(&new).unwrap();
        assert!(cut_short_entries(dir.path()).is_empty());
    }

    /// A new convert of a demo makes every older live entry for it history,
    /// so none comes back once the new one is undone.
    #[test]
    fn a_new_convert_supersedes_older_entries() {
        let dir = Scratch::new("p47_record_supersede");
        let demo = dir.join("a.dem");
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&demo, EntryState::Converted));
        old.batch
            .entries
            .push(entry(&dir.join("b.dem"), EntryState::Converted));
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&demo, EntryState::Converted));
        save(&new).unwrap();
        assert_eq!(supersede_older(dir.path(), &new.path, 0).unwrap(), 1);
        let got = read(&old.path).unwrap().batch.entries;
        assert_eq!(got[0].state, EntryState::ChangedSince);
        assert_eq!(got[1].state, EntryState::Converted);
        assert_eq!(
            read(&new.path).unwrap().batch.entries[0].state,
            EntryState::Converted
        );
    }

    /// An entry whose real size and hash `bytes` give, at `path`.
    fn placed_entry(path: &Path, bytes: &[u8]) -> ConvertEntry {
        std::fs::write(path, bytes).unwrap();
        ConvertEntry {
            size_bytes: bytes.len() as u64,
            hash: super::super::swap::hash_text(bytes),
            ..entry(path, EntryState::Converted)
        }
    }

    /// Another serial with the files still the ones Studio placed (a library
    /// copied to a new drive at the same letter, a drive formatted and
    /// restored) is not away; with other files there it is.
    #[test]
    fn another_serial_with_the_same_files_is_not_away() {
        let dir = Scratch::new("p47_record_new_drive");
        let mut e = placed_entry(&dir.join("a.dem"), b"converted bytes");
        e.volume = Some(7);
        assert_eq!(away_by(&e, &|_| Some(8)), None);
        std::fs::write(&e.path, b"another stick's").unwrap();
        assert_eq!(away_by(&e, &|_| Some(8)), Some(Away::OtherVolume));
    }

    /// Once its files are found on the new volume, the entry takes that
    /// volume's serial, so the next look reads nothing; another stick's
    /// files leave it as it is.
    #[test]
    fn an_entry_takes_the_new_volume_of_its_files() {
        let dir = Scratch::new("p47_record_adopt_volume");
        let mut e = placed_entry(&dir.join("a.dem"), b"converted bytes");
        e.volume = Some(7);
        let mut other = placed_entry(&dir.join("b.dem"), b"b bytes");
        other.volume = Some(7);
        std::fs::write(&other.path, b"not b's").unwrap();
        let mut b = start_batch(dir.path(), 1).unwrap();
        b.batch.entries = vec![e, other];
        save(&b).unwrap();
        assert_eq!(adopt_volumes_by(dir.path(), &|_| Some(8)).unwrap(), 1);
        let got = read(&b.path).unwrap().batch.entries;
        assert_eq!((got[0].volume, got[1].volume), (Some(8), Some(7)));
    }

    /// A batch whose folder is away (a drive unplugged) is passed over, and
    /// comes back once the folder does.
    #[test]
    fn a_batch_on_a_missing_drive_does_not_hold_undo_last() {
        let dir = Scratch::new("p47_record_away");
        let here = on_disk(&dir.join("a.dem")).to_path_buf();
        let away = dir.join("unplugged").join("b.dem");
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&here, EntryState::Converted));
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&away, EntryState::Converted));
        save(&new).unwrap();
        assert_eq!(newest_undoable(dir.path()).unwrap().0, old.path);
        std::fs::create_dir_all(dir.join("unplugged")).unwrap();
        on_disk(&away);
        assert_eq!(newest_undoable(dir.path()).unwrap().0, new.path);
    }

    /// Another stick at the same letter: the folder is there, but the
    /// volume is not the recorded one, or (in a record made before volumes
    /// were kept) not one of the entry's files is there. Either way the
    /// entry is away, never judged against those files.
    #[test]
    fn another_volume_at_the_same_path_is_away() {
        let dir = Scratch::new("p47_record_other_volume");
        let mut e = entry(on_disk(&dir.join("a.dem")), EntryState::Converted);
        e.volume = Some(7);
        assert_eq!(away_by(&e, &|_| Some(7)), None);
        // Another serial, and the file there is not the one Studio placed.
        assert_eq!(away_by(&e, &|_| Some(8)), Some(Away::OtherVolume));
        // The serial can't be read: decided by the files.
        assert_eq!(away_by(&e, &|_| None), None);
        e.volume = None;
        assert_eq!(away_by(&e, &|_| Some(8)), None);
        // At a drive root the folder is always there; none of its files is.
        std::fs::remove_file(&e.path).unwrap();
        assert_eq!(away_by(&e, &|_| None), Some(Away::NoFiles));
        // The kept original alone is enough to tell.
        on_disk(&e.kept);
        assert_eq!(away_by(&e, &|_| None), None);
        e.path = dir.join("gone").join("a.dem");
        assert_eq!(away_by(&e, &|_| None), Some(Away::FolderMissing));
    }

    /// Rename Demos moves an entry's demo and kept original to their new
    /// names, in every record naming them.
    #[test]
    fn a_rename_is_followed_by_every_record() {
        let dir = Scratch::new("p47_record_follow");
        let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&a, EntryState::Undone));
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&a, EntryState::Converted));
        new.batch
            .entries
            .push(entry(&dir.join("other.dem"), EntryState::Converted));
        save(&new).unwrap();
        let kept = a.with_extension("kept");
        let moves = [(a.clone(), b.clone()), (kept, dir.join("b_p47.dem"))];
        assert_eq!(follow_rename(dir.path(), &moves, None).unwrap(), 2);
        let got = read(&new.path).unwrap();
        assert_eq!(got.batch.entries[0].path, b);
        assert_eq!(got.batch.entries[0].kept, dir.join("b_p47.dem"));
        assert_eq!(got.batch.entries[1].path, dir.join("other.dem"));
        assert_eq!(read(&old.path).unwrap().batch.entries[0].path, b);
        assert!(!follow_tmp_path(&new.path).exists());
        // Nothing names a file: nothing is written.
        let none = [(dir.join("x.dem"), dir.join("y.dem"))];
        assert_eq!(follow_rename(dir.path(), &none, None).unwrap(), 0);
    }

    /// The records follow a rename whole or not at all: one that can't be
    /// written leaves every record as it was.
    #[test]
    fn a_rename_is_followed_by_every_record_or_none() {
        let dir = Scratch::new("p47_record_follow_all_or_none");
        let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&a, EntryState::Undone));
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&a, EntryState::Converted));
        save(&new).unwrap();
        // The older record (renamed in last) can't be replaced.
        let readonly = |on: bool| {
            let mut perms = std::fs::metadata(&old.path).unwrap().permissions();
            perms.set_readonly(on);
            std::fs::set_permissions(&old.path, perms).unwrap();
        };
        readonly(true);
        let result = follow_rename(dir.path(), &[(a.clone(), b.clone())], None);
        readonly(false);
        assert!(matches!(result, Err(FollowError::Io(_))), "{result:?}");
        assert_eq!(read(&new.path).unwrap().batch.entries[0].path, a);
        assert_eq!(read(&old.path).unwrap().batch.entries[0].path, a);
        assert!(!follow_tmp_path(&new.path).exists() && !follow_tmp_path(&old.path).exists());
    }

    /// A rename onto a name a live entry not being moved holds (a converted
    /// demo renamed away outside Studio) is refused: one would hide the
    /// other.
    #[test]
    fn a_rename_onto_a_live_entrys_name_is_refused() {
        let dir = Scratch::new("p47_record_follow_taken");
        let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
        let mut file = start_batch(dir.path(), 1).unwrap();
        file.batch.entries.push(entry(&b, EntryState::Converted));
        file.batch.entries.push(entry(&a, EntryState::Converted));
        save(&file).unwrap();
        let result = follow_rename(dir.path(), &[(a.clone(), b.clone())], None);
        assert!(
            matches!(result, Err(FollowError::Taken(ref p)) if *p == b),
            "{result:?}"
        );
        assert_eq!(read(&file.path).unwrap().batch.entries[1].path, a);
        // History at that name is no reason to refuse.
        file.batch.entries[0].state = EntryState::Undone;
        save(&file).unwrap();
        assert_eq!(follow_rename(dir.path(), &[(a, b)], None).unwrap(), 1);
    }

    /// A rename on one volume moves that volume's entry (and one whose
    /// volume is not known) and leaves another volume's entry for the same
    /// path alone, unless the renamed files are that entry's own (#1561).
    #[test]
    fn a_rename_is_followed_only_on_its_own_volume() {
        let dir = Scratch::new("p47_record_follow_volume");
        let (a, b) = (dir.join("a.dem"), dir.join("b.dem"));
        let mut file = start_batch(dir.path(), 1).unwrap();
        for volume in [Some(1), Some(2), None] {
            let mut e = entry(&a, EntryState::Converted);
            e.volume = volume;
            file.batch.entries.push(e);
        }
        save(&file).unwrap();
        std::fs::write(&b, b"this stick's converted demo").unwrap();
        assert_eq!(
            follow_rename(dir.path(), &[(a.clone(), b.clone())], Some(1)).unwrap(),
            2
        );
        let paths: Vec<PathBuf> = read(&file.path)
            .unwrap()
            .batch
            .entries
            .into_iter()
            .map(|e| e.path)
            .collect();
        assert_eq!(paths, vec![b.clone(), a.clone(), b.clone()]);
        // The renamed files are the other volume's own (a library copied to
        // a new drive, its serial not adopted yet): it follows.
        let bytes = b"volume 2's converted demo";
        file = read(&file.path).unwrap();
        file.batch.entries[1].size_bytes = bytes.len() as u64;
        file.batch.entries[1].hash = super::super::swap::hash_text(bytes);
        save(&file).unwrap();
        let c = dir.join("c.dem");
        std::fs::write(&c, bytes).unwrap();
        assert_eq!(
            follow_rename(dir.path(), &[(a.clone(), c.clone())], Some(1)).unwrap(),
            1
        );
        assert_eq!(read(&file.path).unwrap().batch.entries[1].path, c);
    }

    /// Only live entries' part files are kept from the sweep.
    #[test]
    fn a_forgotten_steps_part_file_is_nobodys() {
        let dir = Scratch::new("p47_record_named_parts");
        let mut file = start_batch(dir.path(), 1).unwrap();
        let mut e = entry(&dir.join("a.dem"), EntryState::Converting);
        e.part = Some(dir.join("a.dem.1-0.part"));
        file.batch.entries.push(e);
        save(&file).unwrap();
        assert_eq!(named_part_files(dir.path()).len(), 1);
        file.batch.entries[0].state = EntryState::Forgotten;
        save(&file).unwrap();
        assert!(named_part_files(dir.path()).is_empty());
    }

    /// A temporary record file of a Studio no longer running is removed;
    /// a running one's, and anything else, stays.
    #[test]
    fn stale_temporary_records_are_removed() {
        let dir = Scratch::new("p47_record_stale_tmps");
        let names = [
            "convert_1_000.json.4242.tmp",
            "convert_1_000.json.4242.follow.tmp",
            "convert_1_000.json.77.tmp",
            "convert_1_000.json",
            "notes.4242.tmp",
        ];
        for n in names {
            std::fs::write(dir.join(n), b"{}").unwrap();
        }
        let removed = remove_stale_tmps(dir.path(), &|pid| pid == 77);
        assert_eq!(removed.len(), 2);
        assert!(!dir.join(names[0]).exists() && !dir.join(names[1]).exists());
        assert!(names[2..].iter().all(|n| dir.join(n).exists()));
    }

    /// An entry with no volume (its serial unreadable) can't speak for a
    /// known volume: retiring it leaves other volumes' entries for the path
    /// alone. A known volume still retires an unknown one, which may be it
    /// (#1561).
    #[test]
    fn an_entry_with_no_volume_retires_only_entries_with_none() {
        let dir = Scratch::new("p47_record_retire_no_volume");
        let demo = dir.join("a.dem");
        let mut file = start_batch(dir.path(), 1).unwrap();
        for volume in [None, Some(1), Some(2)] {
            let mut e = entry(&demo, EntryState::Converted);
            e.volume = volume;
            file.batch.entries.push(e);
        }
        save(&file).unwrap();
        let states = || -> Vec<EntryState> {
            read(&file.path)
                .unwrap()
                .batch
                .entries
                .iter()
                .map(|e| e.state)
                .collect()
        };
        assert_eq!(
            retire(dir.path(), &demo, None, None, EntryState::Forgotten).unwrap(),
            1
        );
        use EntryState::{Converted, Forgotten};
        assert_eq!(states(), vec![Forgotten, Converted, Converted]);
        file.batch.entries[0].state = Converted;
        save(&file).unwrap();
        assert_eq!(
            retire(dir.path(), &demo, Some(1), None, EntryState::Forgotten).unwrap(),
            2
        );
        assert_eq!(states(), vec![Forgotten, Forgotten, Converted]);
    }

    /// A newer entry hides exactly the older ones retiring it retires:
    /// forgetting the listed row never brings back one it was hiding
    /// (#1561 review, finding 3).
    #[test]
    fn forgetting_a_listed_entry_never_brings_back_a_hidden_one() {
        let dir = Scratch::new("p47_record_hide_as_retire");
        let demo = dir.join("a.dem");
        let listed = |d: &Path| -> Vec<(usize, Option<u32>)> {
            live_entries(d)
                .iter()
                .map(|l| (l.index, l.entry.volume))
                .collect()
        };
        for (older, newer) in [(Some(1), None), (None, Some(1)), (Some(1), Some(1))] {
            let records = dir.join(format!("r{older:?}{newer:?}"));
            let mut file = start_batch(&records, 1).unwrap();
            for volume in [older, newer] {
                let mut e = entry(&demo, EntryState::Converted);
                e.volume = volume;
                file.batch.entries.push(e);
            }
            save(&file).unwrap();
            let before = listed(&records);
            assert_eq!(before[0], (1, newer), "{older:?} {newer:?}");
            retire(&records, &demo, newer, None, EntryState::Forgotten).unwrap();
            let after = listed(&records);
            assert!(
                after.iter().all(|row| before.contains(row)),
                "{older:?} then {newer:?}: {before:?} -> {after:?}"
            );
        }
    }

    /// A row from the page names its record entry; one missing its record
    /// or index is refused when read, never matched by its path instead
    /// (#1561 review).
    #[test]
    fn a_half_filled_row_is_refused_not_matched_by_path() {
        let full: EntryRef =
            serde_json::from_str(r#"{"path":"a.dem","record":"r.json","index":0}"#).unwrap();
        assert_eq!(
            full,
            EntryRef::Listed {
                path: "a.dem".into(),
                record: "r.json".into(),
                index: 0
            }
        );
        for half in [
            r#"{"path":"a.dem","record":"r.json"}"#,
            r#"{"path":"a.dem","index":0}"#,
            r#"{"path":"a.dem","record":null,"index":null}"#,
            r#"{"path":"a.dem"}"#,
        ] {
            assert!(serde_json::from_str::<EntryRef>(half).is_err(), "{half}");
        }
    }

    #[test]
    fn no_record_folder_means_nothing_to_undo() {
        let dir = Scratch::new("p47_record_none");
        assert!(batches(&dir.path().join("missing")).is_empty());
        assert!(newest_undoable(&dir.path().join("missing")).is_none());
    }
}
