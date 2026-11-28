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
    pub state: EntryState,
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

/// Writes `file`'s batch to its file, through a temporary file beside it
/// that is flushed to disk first: a power cut after the rename must not
/// leave an empty record where the last whole one was.
///
/// # Errors
/// The record can't be written; the last whole one stays.
pub fn save(file: &BatchFile) -> std::io::Result<()> {
    use std::io::Write;
    let json = serde_json::to_vec_pretty(&file.batch).map_err(std::io::Error::other)?;
    let tmp = file.path.with_extension("json.tmp");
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

/// Every entry that still speaks for its demo, newest batch first: one per
/// demo path. An older batch's entry for a path a newer batch also lists
/// says nothing any more (the newer one saw the files since), so it is
/// left out and never offered.
pub fn live_entries(dir: &Path) -> Vec<Live> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for b in batches(dir) {
        // Newest entry first within a batch too: a demo picked twice.
        for (index, entry) in b.batch.entries.into_iter().enumerate().rev() {
            if seen.insert(comparable_path(&entry.path)) {
                out.push(Live {
                    record: b.path.clone(),
                    index,
                    entry,
                });
            }
        }
    }
    out
}

/// Whether the folder `path` is in is there now: a drive unplugged or a
/// network share away says nothing about the files, so nothing is decided.
pub fn folder_present(path: &Path) -> bool {
    path.parent().is_some_and(Path::is_dir)
}

/// The live entries Undo can work on: converted, and in a folder that is
/// there.
pub fn undoable_entries(dir: &Path) -> Vec<Live> {
    live_entries(dir)
        .into_iter()
        .filter(|l| l.entry.state == EntryState::Converted && folder_present(&l.entry.path))
        .collect()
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
            state,
        }
    }

    #[test]
    fn a_batch_is_kept_on_disk_and_read_back_newest_first() {
        let dir = Scratch::new("p47_record_order");
        let demo = dir.join("a.dem");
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
        assert!(!first.path.with_extension("json.tmp").exists());
    }

    #[test]
    fn an_entry_is_found_by_any_spelling_of_its_path_while_still_converted() {
        let dir = Scratch::new("p47_record_entry");
        let mut b = start_batch(dir.path(), 5).unwrap();
        b.batch
            .entries
            .push(entry(&dir.join("gone.dem"), EntryState::Undone));
        b.batch
            .entries
            .push(entry(&dir.join("Match.dem"), EntryState::Converted));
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

    /// Two records naming one demo give one entry, the newer: the older one
    /// is never offered, even while it still says "converted".
    #[test]
    fn an_older_record_of_the_same_demo_is_dead() {
        let dir = Scratch::new("p47_record_dead");
        let demo = dir.join("a.dem");
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&demo, EntryState::Converted));
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&demo, EntryState::Undone));
        save(&new).unwrap();
        assert_eq!(live_entries(dir.path()).len(), 1);
        assert!(converted_entries(dir.path()).is_empty());
        assert!(newest_undoable(dir.path()).is_none());
    }

    /// A batch whose folder is away (a drive unplugged) is passed over, and
    /// comes back once the folder does.
    #[test]
    fn a_batch_on_a_missing_drive_does_not_hold_undo_last() {
        let dir = Scratch::new("p47_record_away");
        let here = dir.join("a.dem");
        let away = dir.join("unplugged").join("b.dem");
        let mut old = start_batch(dir.path(), 1).unwrap();
        old.batch.entries.push(entry(&here, EntryState::Converted));
        save(&old).unwrap();
        let mut new = start_batch(dir.path(), 2).unwrap();
        new.batch.entries.push(entry(&away, EntryState::Converted));
        save(&new).unwrap();
        assert_eq!(newest_undoable(dir.path()).unwrap().0, old.path);
        std::fs::create_dir_all(dir.join("unplugged")).unwrap();
        assert_eq!(newest_undoable(dir.path()).unwrap().0, new.path);
    }

    #[test]
    fn no_record_folder_means_nothing_to_undo() {
        let dir = Scratch::new("p47_record_none");
        assert!(batches(&dir.path().join("missing")).is_empty());
        assert!(newest_undoable(&dir.path().join("missing")).is_none());
    }
}
