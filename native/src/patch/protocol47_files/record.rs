//! The record of in-place conversions that Undo reads (#1553): one JSON file
//! per batch in Studio's app data folder (`protocol47_converts\`), the way
//! Rename Demos keeps its undo logs (`demo_rename`), so an Undo still works
//! after Studio restarts.
//!
//! A batch's file is created when the batch starts and rewritten after each
//! demo it converts, so a batch cut short (Studio closed, a crash) still
//! records every demo it swapped. Each rewrite goes through a temporary file
//! and a rename, so a crash mid-write leaves the last whole record.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The record's folder inside Studio's app data folder.
pub const RECORD_FOLDER: &str = "protocol47_converts";

/// What became of one converted demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    /// Converted, and not undone yet.
    Converted,
    /// Undo put the original back.
    Undone,
    /// The files changed after Studio placed them (the converted demo was
    /// edited, or the kept original is gone or replaced), so Undo refused and
    /// the record no longer applies. Nothing was moved.
    ChangedSince,
}

/// One demo a batch converted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvertEntry {
    /// The demo's name, which the converted demo now has.
    pub path: PathBuf,
    /// Where the original was kept: `<stem>_p47.dem` beside it.
    pub kept: PathBuf,
    /// The converted demo's size and FNV-1a hash (16 hex digits) as Studio
    /// placed it: Undo removes it only while it still is that.
    pub size_bytes: u64,
    pub hash: String,
    /// The `_p48` copy that was adopted as the converted demo, when one was:
    /// Undo moves it back to this name instead of removing it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twin: Option<PathBuf>,
    pub state: EntryState,
}

/// One batch's record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvertBatch {
    pub created_unix_secs: u64,
    pub entries: Vec<ConvertEntry>,
}

impl ConvertBatch {
    /// Whether any of its demos can still be undone.
    pub fn is_undoable(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.state == EntryState::Converted)
    }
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

/// Writes `file`'s batch to its file, through a temporary file beside it.
///
/// # Errors
/// The record can't be written; the last whole one stays.
pub fn save(file: &BatchFile) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(&file.batch).map_err(std::io::Error::other)?;
    let tmp = file.path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    // Our own record file: replacing the last version is the point.
    std::fs::rename(&tmp, &file.path)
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
    paths
        .into_iter()
        .filter_map(|path| {
            let batch = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
            Some(BatchFile { path, batch })
        })
        .collect()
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

/// The newest batch with a demo still to undo.
pub fn newest_undoable(dir: &Path) -> Option<BatchFile> {
    batches(dir).into_iter().find(|b| b.batch.is_undoable())
}

/// Two spellings of one path compare equal (Windows paths ignore case and
/// take either slash).
pub fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// `path` as one comparable string.
pub fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// The newest batch holding `demo` still converted, and its entry's index.
pub fn entry_for(dir: &Path, demo: &Path) -> Option<(BatchFile, usize)> {
    batches(dir).into_iter().find_map(|b| {
        let i = b
            .batch
            .entries
            .iter()
            .position(|e| e.state == EntryState::Converted && same_path(&e.path, demo))?;
        Some((b, i))
    })
}

/// Every demo the records say is converted and not undone, newest first.
pub fn converted_entries(dir: &Path) -> Vec<(PathBuf, ConvertEntry)> {
    batches(dir)
        .into_iter()
        .flat_map(|b| {
            let path = b.path;
            b.batch
                .entries
                .into_iter()
                .filter(|e| e.state == EntryState::Converted)
                .map(move |e| (path.clone(), e))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn entry(path: &str, state: EntryState) -> ConvertEntry {
        ConvertEntry {
            path: PathBuf::from(path),
            kept: PathBuf::from(format!("{path}.kept")),
            size_bytes: 1,
            hash: "00".into(),
            twin: None,
            state,
        }
    }

    #[test]
    fn a_batch_is_kept_on_disk_and_read_back_newest_first() {
        let dir = Scratch::new("p47_record_order");
        let mut first = start_batch(dir.path(), 100).unwrap();
        first
            .batch
            .entries
            .push(entry("C:\\d\\a.dem", EntryState::Converted));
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
        assert_eq!(newest_undoable(dir.path()).unwrap().path, first.path);
    }

    #[test]
    fn an_entry_is_found_by_any_spelling_of_its_path_while_still_converted() {
        let dir = Scratch::new("p47_record_entry");
        let mut b = start_batch(dir.path(), 5).unwrap();
        b.batch
            .entries
            .push(entry("C:\\d\\gone.dem", EntryState::Undone));
        b.batch
            .entries
            .push(entry("C:\\d\\Match.dem", EntryState::Converted));
        save(&b).unwrap();
        let (found, i) = entry_for(dir.path(), Path::new("c:/d/match.dem")).unwrap();
        assert_eq!((found.path, i), (b.path, 1));
        assert!(entry_for(dir.path(), Path::new("C:\\d\\gone.dem")).is_none());
        assert_eq!(converted_entries(dir.path()).len(), 1);
    }

    #[test]
    fn no_record_folder_means_nothing_to_undo() {
        let dir = Scratch::new("p47_record_none");
        assert!(batches(&dir.path().join("missing")).is_empty());
        assert!(newest_undoable(&dir.path().join("missing")).is_none());
    }
}
