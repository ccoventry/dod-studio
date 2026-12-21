//! Rename Demos' Undo log journal (#1945): each rename after a batch's
//! first is one JSON line in `rename_<time>_<n>.journal` beside the log, so
//! a batch cut off keeps the Undo for every rename it added. An Undo, or the
//! batch's end, moves the journal aside (`.taken`) before reading it, so a
//! batch still running adds its later lines to a new journal.

use std::path::{Path, PathBuf};

use super::{RenamePair, file_name};

/// The journal of the log at `path`: the renames added since the log was
/// last written whole, one JSON line each (#1945).
pub(super) fn journal_of(path: &Path) -> PathBuf {
    path.with_extension("journal")
}

/// Adds `pairs` to `journal`, one line each, in one write, so a Studio cut
/// off mid-write leaves at worst a torn last line, which [`read_journal`]
/// skips. Not flushed to the disk itself, which a closed or crashed Studio
/// does not need (the system writes it), only a power cut. The file is
/// opened for each write and closed after it, so an Undo in another Studio
/// can always take it aside.
pub(super) fn append_to_journal(journal: &Path, pairs: &[RenamePair]) -> std::io::Result<()> {
    use std::io::Write;
    let mut lines = Vec::new();
    for pair in pairs {
        lines.extend(serde_json::to_vec(pair)?);
        lines.push(b'\n');
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(journal)?
        .write_all(&lines)
}

/// The renames in `journal`, in order; none when there is none. A line that
/// can't be read (torn by a Studio cut off mid-write) is skipped.
pub(super) fn read_journal(journal: &Path) -> Vec<RenamePair> {
    let Ok(bytes) = std::fs::read(journal) else {
        return Vec::new();
    };
    bytes
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect()
}

/// Moves the journal of the log at `path` aside, to a name of this
/// process's own, so lines a running batch adds after this go to a new
/// journal; the taken file, or `None` when there was no journal (#1945).
pub(super) fn take_journal(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let journal = journal_of(path);
    let taken = journal.with_extension(format!(
        "journal.{}-{}.taken",
        std::process::id(),
        now_unix_nanos()
    ));
    match std::fs::rename(&journal, &taken) {
        Ok(()) => Ok(Some(taken)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The journals of the log at `path` taken aside and not yet removed,
/// oldest first.
pub(super) fn taken_journals(path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else {
        return Vec::new();
    };
    let prefix = format!("{}.journal.", stem.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut taken: Vec<(Option<std::time::SystemTime>, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = file_name(p);
            name.starts_with(&prefix) && name.ends_with(".taken")
        })
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).ok(), p))
        .collect();
    taken.sort();
    taken.into_iter().map(|(_, p)| p).collect()
}

/// Removes journals whose lines a log now holds; a failure is logged and
/// harmless, since the log names them in `folded`.
pub(super) fn remove_taken<'p>(files: impl Iterator<Item = &'p PathBuf>) {
    for file in files {
        if let Err(e) = std::fs::remove_file(file)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            crate::log_markdown(&crate::messages::rename_log_not_saved(file.display(), e));
        }
    }
}

fn now_unix_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}
