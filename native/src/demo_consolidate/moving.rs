//! Moving one demo for Consolidate and its Undo (#872): on one drive a
//! rename, between drives a copy and then a delete of the original. Never
//! onto a file that is there.
//!
//! A demo converted in place from protocol 47 (#1553) is one of a pair, its
//! original kept beside it as `<stem>_p47.dem`: the pair moves together and
//! the convert record follows it, as in Rename Demos, so the convert's own
//! Undo still finds both.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{KeptPair, MovedPair};
use crate::messages::consolidate as msg;
use crate::patch::protocol47_files::follow::{self, FollowError};
use crate::patch::protocol47_files::{kept, record, swap};
use crate::sys::file_in_use::retry_while_in_use;
use crate::sys::file_move::move_no_replace;

#[derive(Debug)]
pub(super) enum MoveError {
    Cancelled,
    /// Nothing moved, and why.
    Failed(String),
    /// It failed partway and some of its files could not go back: `left` are
    /// the moves that stand, each file where it really is.
    Stuck {
        why: String,
        left: Vec<MovedPair>,
    },
}

/// Why a step on `path` failed, in plain words for the toast; Windows' own
/// words go to the activity log.
pub(super) fn plain_words(path: &Path, e: &std::io::Error) -> String {
    crate::log_markdown(&msg::raw_error(path, e));
    msg::plain_reason(e)
}

/// [`plain_words`] as a move's failure.
fn failed_at(path: &Path) -> impl Fn(std::io::Error) -> MoveError {
    move |e| MoveError::Failed(plain_words(path, &e))
}

pub(super) const COPY_CHUNK: usize = 1024 * 1024;

/// Where a copy between drives is written until it is whole: beside `to`,
/// under a name no demo scan reads, so a copy cut off is never taken for a
/// demo.
pub(super) fn part_of(to: &Path) -> PathBuf {
    let mut name = to.as_os_str().to_os_string();
    name.push(".dodstudio_part");
    PathBuf::from(name)
}

/// Copies `from` to the new file `to` (never replacing one) with its
/// modified time, so the analyzer cache's key still matches it. Reports
/// each chunk's bytes. A cancelled or failed copy is removed.
pub(super) fn copy_file(
    from: &Path,
    to: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), MoveError> {
    let part = part_of(to);
    let copied = copy_to(from, &part, cancel, on_bytes).and_then(|()| {
        // A virus scan can hold the file just written for a moment (#2013).
        retry_while_in_use(|| move_no_replace(&part, to)).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => MoveError::Failed(msg::TARGET_EXISTS.into()),
            _ => failed_at(to)(e),
        })
    });
    if copied.is_err() {
        // Studio's own half-written copy.
        let _ = std::fs::remove_file(&part);
    }
    copied
}

/// Writes `from`'s bytes to `part`, flushed to disk, and checks its size.
fn copy_to(
    from: &Path,
    part: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), MoveError> {
    let mut src = std::fs::File::open(from).map_err(failed_at(from))?;
    let meta = src.metadata().map_err(failed_at(from))?;
    let mut dst = std::fs::File::create(part).map_err(failed_at(part))?;
    let mut buf = vec![0u8; COPY_CHUNK];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(MoveError::Cancelled);
        }
        let n = src.read(&mut buf).map_err(failed_at(from))?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).map_err(failed_at(part))?;
        on_bytes(n as u64);
    }
    if let Ok(modified) = meta.modified() {
        let _ = dst.set_modified(modified);
    }
    dst.sync_all().map_err(failed_at(part))?;
    let copied = dst.metadata().map_err(failed_at(part))?.len();
    if copied != meta.len() {
        return Err(MoveError::Failed(msg::copy_mismatch(part)));
    }
    Ok(())
}

/// Moves one file, never over another, and its analyzer cache entry with it
/// (the cache is keyed on the demo's path).
pub(super) fn move_file(
    from: &Path,
    to: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), MoveError> {
    if !from.is_file() {
        return Err(MoveError::Failed(msg::SOURCE_GONE.to_string()));
    }
    if to.symlink_metadata().is_ok() {
        return Err(MoveError::Failed(msg::TARGET_EXISTS.to_string()));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(failed_at(parent))?;
    }
    let old_cache = crate::analyzer_cache_path(from);
    let size = std::fs::metadata(from).map(|m| m.len()).unwrap_or(0);
    match move_no_replace(from, to) {
        Ok(()) => on_bytes(size),
        // Only another drive is a reason to copy: a demo the game has open
        // fails here, and copying it would only fail at the delete.
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            copy_file(from, to, cancel, on_bytes)?;
            delete_original(from, to, || std::fs::remove_file(from))?;
        }
        Err(e) => return Err(failed_at(from)(e)),
    }
    if let Some(old_cache) = old_cache {
        crate::move_analyzer_cache_entry(&old_cache, to);
    }
    Ok(())
}

/// Ends a move between drives: `remove` deletes `from`, whose whole copy is
/// at `to`. When that fails with the original still there, the copy goes
/// instead, or there would be two. When the original can't be seen, the
/// delete may have worked after all (a network drive that lost its answer, a
/// drive just unplugged), so the copy may be the only one: it stays, and the
/// demo has moved.
pub(super) fn delete_original(
    from: &Path,
    to: &Path,
    remove: impl FnMut() -> std::io::Result<()>,
) -> Result<(), MoveError> {
    let Err(e) = retry_while_in_use(remove) else {
        return Ok(());
    };
    let still_there = from.symlink_metadata().is_ok_and(|m| m.is_file());
    if !still_there {
        crate::log_markdown(&msg::original_not_seen(from, to, &e));
        return Ok(());
    }
    if let Err(e) = std::fs::remove_file(to) {
        crate::log_markdown(&msg::raw_error(to, &e));
    }
    Err(failed_at(from)(e))
}

/// The first `_p47` name for a kept original beside `demo` that `taken`
/// doesn't hold.
pub(super) fn free_kept_name(demo: &Path, taken: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    (1..=1000)
        .map_while(|n| swap::kept_name(demo, n))
        .find(|name| !taken(name))
}

/// The move of `from` to `to` as it will be done now: with the originals
/// kept beside `from` at this moment, each to its name in `planned` when
/// that is free, else to the first free one beside `to`. The kept originals
/// are looked for again here since a convert, or its Undo, can have run
/// since the plan or the log was made.
pub(super) fn resolve(from: &str, to: &str, planned: &[KeptPair]) -> MovedPair {
    let mut kept_pairs: Vec<KeptPair> = Vec::new();
    for original in kept::kept_originals_of(Path::new(from)) {
        let taken = |p: &Path| {
            p.symlink_metadata().is_ok()
                || kept_pairs
                    .iter()
                    .any(|k| record::same_path(Path::new(&k.to), p))
        };
        let wanted = planned
            .iter()
            .find(|k| record::same_path(Path::new(&k.from), &original))
            .map(|k| PathBuf::from(&k.to))
            .filter(|p| !taken(p));
        if let Some(name) = wanted.or_else(|| free_kept_name(Path::new(to), &taken)) {
            kept_pairs.push(KeptPair {
                from: original.to_string_lossy().into_owned(),
                to: name.to_string_lossy().into_owned(),
            });
        }
    }
    MovedPair {
        from: from.to_string(),
        to: to.to_string(),
        kept: kept_pairs,
    }
}

/// Moves a demo and its kept originals (`pair`, from [`resolve`]), and
/// points the convert records in `records` at their new places. All of it or
/// none: a failure puts back what moved, and one that can't
/// ([`MoveError::Stuck`]) says what stays moved. A Cancel stops only the demo's own
/// copy; its original then follows whatever it takes, a pair being two files
/// at most as a rule. The caller holds the record lock.
pub(super) fn move_pair(
    pair: &MovedPair,
    records: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), MoveError> {
    let moves: Vec<(PathBuf, PathBuf)> = pair
        .files()
        .map(|(from, to)| (PathBuf::from(from), PathBuf::from(to)))
        .collect();
    let from = &moves[0].0;
    // Its files are where the record says until they move, so the volume to
    // tell its entries by is the one they leave. The record takes the new
    // one from `record::adopt_volumes` at the batch's end.
    let volume = from.parent().and_then(crate::sys::volume::serial_of);
    let prepared = match pair.kept.is_empty() && !record::names(records, from) {
        true => None,
        false => Some(
            follow::prepare_follow(records, &moves, volume)
                .map_err(|e| not_followed(records, e))?,
        ),
    };
    let finish = AtomicBool::new(false);
    let mut moved: Vec<&(PathBuf, PathBuf)> = Vec::new();
    let mut result = Ok(());
    for (i, one) in moves.iter().enumerate() {
        let stop = if i == 0 { cancel } else { &finish };
        match move_file(&one.0, &one.1, stop, on_bytes) {
            Ok(()) => moved.push(one),
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    if let Some(p) = &prepared
        && result.is_ok()
        && let Err(e) = p.commit()
    {
        result = Err(not_followed(records, e));
    }
    let Err(e) = result else {
        return Ok(());
    };
    let stuck = put_back(&moved);
    let left = pair.part(|to| stuck.iter().any(|s| s.at == to));
    if let Some(p) = &prepared
        && stuck.is_empty()
    {
        // With a file stuck, the temporary record stays for the convert's
        // start-up recovery, which judges it by where the files are.
        p.cancel();
    }
    Err(match e {
        MoveError::Failed(why) if !stuck.is_empty() => {
            let lines: Vec<String> = stuck.into_iter().map(|s| s.line).collect();
            MoveError::Stuck {
                why: msg::not_put_back_after(&why, &lines),
                left,
            }
        }
        e => e,
    })
}

/// A convert record in `records` that could not follow its demo.
fn not_followed(records: &Path, e: FollowError) -> MoveError {
    MoveError::Failed(match e {
        FollowError::Io(e) => msg::record_not_followed(plain_words(records, &e)),
        other => msg::record_not_followed(other),
    })
}

/// A moved file that could not go back.
struct StuckFile {
    /// Where it is.
    at: String,
    /// What the message says of it.
    line: String,
}

/// Moves `moved` back, last first; the files that could not go.
fn put_back(moved: &[&(PathBuf, PathBuf)]) -> Vec<StuckFile> {
    let finish = AtomicBool::new(false);
    moved
        .iter()
        .rev()
        .filter_map(
            |(from, to)| match move_file(to, from, &finish, &mut |_| {}) {
                Err(MoveError::Failed(why)) => Some(StuckFile {
                    at: to.to_string_lossy().into_owned(),
                    line: msg::stuck(to, &why),
                }),
                _ => None,
            },
        )
        .collect()
}
