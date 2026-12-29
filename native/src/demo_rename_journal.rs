//! Rename Demos' Undo log journal (#1945): each rename after a batch's
//! first is one JSON line in `rename_<time>_<n>.journal` beside the log, so
//! a batch cut off keeps the Undo for every rename it added. An Undo, or the
//! batch's end, moves the journal aside (`.taken`) before reading it, so a
//! batch still running adds its later lines to a new journal.

use std::path::{Path, PathBuf};

use super::{LoggedRename, file_name};

/// The journal of the log at `path`: the renames added since the log was
/// last written whole, one JSON line each (#1945).
pub(super) fn journal_of(path: &Path) -> PathBuf {
    path.with_extension("journal")
}

/// Adds `renames` to `journal`, one line each, in one write, so a Studio cut
/// off mid-write leaves at worst a torn last line, which [`read_journal`]
/// skips. Each write starts with a newline, so a line torn by a write that
/// failed partway (a full disk, a network folder that dropped) is never
/// glued onto the first line of the next. Not flushed to the disk itself,
/// which a closed or crashed Studio does not need (the system writes it),
/// only a power cut. The file is opened for each write and closed after it,
/// so an Undo in another Studio can always take it aside.
pub(super) fn append_to_journal(journal: &Path, renames: &[LoggedRename]) -> std::io::Result<()> {
    use std::io::Write;
    if renames.is_empty() {
        return Ok(());
    }
    let mut lines = vec![b'\n'];
    for rename in renames {
        lines.extend(serde_json::to_vec(rename)?);
        lines.push(b'\n');
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(journal)?
        .write_all(&lines)
}

/// The renames in `journal`, in order; none when there is none. A line that
/// can't be read (torn by a Studio cut off mid-write) is skipped, and so is
/// the empty line each write starts with.
pub(super) fn read_journal(journal: &Path) -> Vec<LoggedRename> {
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
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    taken_journals_among(path, &taken_in(dir))
}

/// Every journal taken aside in the log folder `dir`, of any log.
fn taken_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_taken_journal(p))
        .collect()
}

/// Whether `file` in the log folder is a journal taken aside (of any log),
/// so a reader of many logs lists the folder once and finds each log's
/// with [`taken_journals_among`].
pub(super) fn is_taken_journal(file: &Path) -> bool {
    file_name(file).ends_with(".taken")
}

/// The journals of the log at `path` among `taken` (journals taken aside
/// in its folder, see [`is_taken_journal`]), oldest first.
pub(super) fn taken_journals_among(path: &Path, taken: &[PathBuf]) -> Vec<PathBuf> {
    let Some(stem) = path.file_stem() else {
        return Vec::new();
    };
    let prefix = format!("{}.journal.", stem.to_string_lossy());
    let mut own: Vec<(Option<std::time::SystemTime>, PathBuf)> = taken
        .iter()
        .filter(|p| file_name(p).starts_with(&prefix))
        .map(|p| {
            (
                std::fs::metadata(p).and_then(|m| m.modified()).ok(),
                p.clone(),
            )
        })
        .collect();
    own.sort();
    own.into_iter().map(|(_, p)| p).collect()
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
