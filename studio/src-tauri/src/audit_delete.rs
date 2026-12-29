//! Demo Auditor › Duplicates: deleting the copies the user ticked
//! (`audit_manager.rs` finds them). A group is keyed by its files' ends only,
//! so each copy is first compared byte for byte with the one its group keeps,
//! which must surely be another file, and both are looked at again just before
//! the copy goes. A copy found different has its whole-file hash remembered,
//! and later scans no longer group it with the kept one (#888).

use crate::audit_manager::key_cache_file;
use hl_demo_auditor::KeyCache;
use hl_demo_auditor::kept_copy::{CopyAndKept, Deleted, delete_unchanged, kept_goes_too};
use native::sys::one_folder::KnownFolders;
use native::sys::two_files::{Doubt, are_two_files};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicU32;
use std::time::Instant;
use tauri::{AppHandle, Emitter};

/// One file the delete could not remove, and why.
#[derive(Serialize, Debug, PartialEq)]
pub struct DeleteFailure {
    pub path: String,
    pub error: String,
    /// It differs from the copy its group keeps: not a duplicate, so the
    /// table marks it rather than leaving it ticked.
    pub not_a_copy: bool,
    /// It is the kept copy by another path, or that can't be ruled out: the
    /// table marks it and doesn't offer it again.
    pub may_be_kept: bool,
}

/// Why [`check_same_contents`] refused a copy.
#[derive(Debug, PartialEq)]
enum Refusal {
    /// The bytes differ: a different demo.
    NotACopy(String),
    /// It is the kept copy itself, or may be.
    MayBeKept(String),
    /// Anything else: the kept copy is gone, is ticked too, can't be read.
    Other(String),
}

impl Refusal {
    fn into_failure(self, path: String) -> DeleteFailure {
        let not_a_copy = matches!(self, Refusal::NotACopy(_));
        let may_be_kept = matches!(self, Refusal::MayBeKept(_));
        let (Refusal::NotACopy(error) | Refusal::MayBeKept(error) | Refusal::Other(error)) = self;
        DeleteFailure {
            path,
            error,
            not_a_copy,
            may_be_kept,
        }
    }
}

#[derive(Serialize, Debug, Default)]
pub struct DeleteOutcome {
    pub deleted: Vec<String>,
    pub failed: Vec<DeleteFailure>,
}

/// Only a demo file is ever deleted: the paths come from the frontend.
fn check_deletable(path: &Path) -> Result<(), String> {
    let is_demo = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dem"));
    let is_file = path.symlink_metadata().is_ok_and(|m| m.is_file());
    if is_demo && is_file {
        Ok(())
    } else {
        Err(crate::messages::not_a_demo_file(path))
    }
}

/// One copy to delete, and the copy its group keeps.
#[derive(Deserialize, Debug, Clone)]
pub struct DeleteCopy {
    pub path: String,
    pub keep: String,
}

/// The copies deleted between two looks at whether each is still as it was
/// compared: as many as the Recycle Bin takes in one call.
const DELETED_AT_ONCE: usize = 50;

/// Bytes read from each file per comparison step.
const COMPARE_CHUNK: usize = 1 << 20;

/// Fills `buf` from `file` until it is full or the file ends; how many bytes.
fn read_chunk(file: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// Whether `copy` is a true copy of `keep`: another file with every byte
/// the same. The audit's key reads only the first 64 KiB, so two different
/// demos can share a group; this keeps the delete from trusting that.
/// `folders` is what the pairs before this one asked about their folders.
fn check_same_contents(
    copy: &Path,
    keep: &Path,
    folders: &mut KnownFolders,
) -> Result<(), Refusal> {
    let kept_is_there = keep.symlink_metadata().is_ok_and(|m| m.is_file());
    if !kept_is_there {
        return Err(Refusal::Other(crate::messages::kept_copy_missing(
            copy, keep,
        )));
    }
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(copy), std::fs::canonicalize(keep))
        && a == b
    {
        let why = crate::messages::copy_is_the_kept_copy(copy);
        return Err(Refusal::MayBeKept(why));
    }
    // A NAS by its name and by its address: two canonical paths, one file.
    match are_two_files(copy, keep, folders) {
        Ok(true) => {}
        Ok(false) => {
            let why = crate::messages::copy_is_the_kept_copy(copy);
            return Err(Refusal::MayBeKept(why));
        }
        Err(doubt) => {
            let why = crate::messages::copy_may_be_the_kept_copy(copy, keep, &doubt);
            return Err(match doubt {
                Doubt::MayBeOne => Refusal::MayBeKept(why),
                Doubt::InUse(_) | Doubt::Unreadable(_) => Refusal::Other(why),
            });
        }
    }
    let unreadable =
        |e: std::io::Error| Refusal::Other(crate::messages::copy_compare_failed(copy, keep, e));
    let mut a = std::fs::File::open(copy).map_err(unreadable)?;
    let mut b = std::fs::File::open(keep).map_err(unreadable)?;
    let (len_a, len_b) = (
        a.metadata().map_err(unreadable)?.len(),
        b.metadata().map_err(unreadable)?.len(),
    );
    compare_readers(copy, keep, (&mut a, len_a), (&mut b, len_b))
}

/// Whether `a` (the copy, `len_a` bytes) and `b` (the kept copy) hold the
/// same bytes; `copy` and `keep` only name them in the refusal.
fn compare_readers(
    copy: &Path,
    keep: &Path,
    (a, len_a): (&mut dyn Read, u64),
    (b, len_b): (&mut dyn Read, u64),
) -> Result<(), Refusal> {
    let unreadable =
        |e: std::io::Error| Refusal::Other(crate::messages::copy_compare_failed(copy, keep, e));
    let differs =
        |at: u64| Refusal::NotACopy(crate::messages::copy_differs_from_kept(copy, keep, at));
    if len_a != len_b {
        return Err(differs(len_a.min(len_b)));
    }
    let mut buf_a = vec![0u8; COMPARE_CHUNK];
    let mut buf_b = vec![0u8; COMPARE_CHUNK];
    let mut offset: u64 = 0;
    loop {
        let n_a = read_chunk(a, &mut buf_a).map_err(unreadable)?;
        let n_b = read_chunk(b, &mut buf_b).map_err(unreadable)?;
        if let Some(i) = buf_a[..n_a.min(n_b)]
            .iter()
            .zip(&buf_b[..n_a.min(n_b)])
            .position(|(x, y)| x != y)
        {
            return Err(differs(offset + i as u64));
        }
        if n_a != n_b {
            // The file changed size while it was read.
            return Err(differs(offset + n_a.min(n_b) as u64));
        }
        if n_a == 0 {
            return Ok(());
        }
        offset += n_a as u64;
    }
}

/// Compares each of `copies` with the one its group keeps, by `compare`: the
/// pairs that may be deleted, and why each of the others may not.
/// `on_checked` gets how many are done. What differs is remembered in `cache`.
fn check_copies(
    copies: &[DeleteCopy],
    cache: &mut KeyCache,
    mut compare: impl FnMut(&Path, &Path) -> Result<(), Refusal>,
    on_checked: impl Fn(usize),
) -> (Vec<CopyAndKept>, Vec<DeleteFailure>) {
    let pairs: Vec<_> = copies
        .iter()
        .map(|c| (Path::new(&c.path), Path::new(&c.keep)))
        .collect();
    let goes_too = kept_goes_too(&pairs);
    let mut deletable = vec![];
    let mut refused = vec![];
    for (i, (path, keep)) in pairs.into_iter().enumerate() {
        let pair = CopyAndKept::look(path, keep);
        let checked = check_deletable(path)
            .map_err(Refusal::Other)
            .and_then(|()| {
                if goes_too[i] {
                    let why = crate::messages::kept_copy_goes_too(path, keep);
                    return Err(Refusal::Other(why));
                }
                compare(path, keep)
            });
        match checked {
            Ok(()) => deletable.push(pair),
            Err(refusal) => {
                if matches!(refusal, Refusal::NotACopy(_)) {
                    remember_differing(cache, path, keep);
                }
                refused.push(refusal.into_failure(copies[i].path.clone()));
            }
        }
        on_checked(i + 1);
    }
    (deletable, refused)
}

/// Deletes the picked copies: to the Recycle Bin, or for good when
/// `permanent`. Each is first compared byte for byte with the copy its group
/// keeps, and one that differs is not deleted, nor one that changed, or whose
/// kept copy did, by the time its turn to be deleted comes. Emits
/// `audit_delete_progress` (`step` "checking" then "deleting", `done`,
/// `total`), throttled.
pub fn delete_audit_files_impl(
    app_handle: &AppHandle,
    copies: Vec<DeleteCopy>,
    permanent: bool,
) -> DeleteOutcome {
    let mut outcome = DeleteOutcome::default();
    let started = Instant::now();
    native::log_markdown(&crate::messages::audit_delete::start_log(
        copies.len(),
        permanent,
    ));
    let last_emit = AtomicU32::new(u32::MAX);
    let emit = |step: &str, done: usize, total: usize| {
        let now_ms = started.elapsed().as_millis().min(u32::MAX as u128 - 1) as u32;
        if done == total || crate::scan_manager::progress_emit_due(&last_emit, now_ms) {
            let _ = app_handle.emit(
                "audit_delete_progress",
                serde_json::json!({ "step": step, "done": done, "total": total }),
            );
        }
    };
    let checking = copies.len();
    let cache_file = key_cache_file();
    let mut cache = native::shared::audit_keys::load(&cache_file);
    let mut folders = KnownFolders::default();
    let compare = |copy: &Path, keep: &Path| check_same_contents(copy, keep, &mut folders);
    let (deletable, refused) = check_copies(&copies, &mut cache, compare, |done| {
        emit("checking", done, checking);
    });
    outcome.failed = refused;
    let total = deletable.len();
    let mut handled = 0;
    let deleted = delete_unchanged(deletable, DELETED_AT_ONCE, |list| {
        let before = handled;
        handled += list.len();
        if permanent {
            let remove = |(i, path): (usize, &std::path::PathBuf)| {
                let error = std::fs::remove_file(path).err();
                emit("deleting", before + i + 1, total);
                error.map(|e| e.to_string())
            };
            list.iter().enumerate().map(remove).collect()
        } else {
            native::sys::recycle_bin::recycle(list, |done| emit("deleting", before + done, total))
        }
    });
    if total > 0 {
        emit("deleting", total, total);
    }
    for (pair, what) in deleted {
        let path = pair.copy().to_string_lossy().into_owned();
        let error = match what {
            Deleted::Yes => {
                cache.forget(pair.copy());
                outcome.deleted.push(path);
                continue;
            }
            Deleted::Changed => crate::messages::changed_since_compared(pair.copy(), pair.kept()),
            Deleted::Failed(e) => crate::messages::failed_to_delete_audit_file(pair.copy(), e),
        };
        outcome
            .failed
            .push(Refusal::Other(error).into_failure(path));
    }
    native::shared::audit_keys::save(&mut cache, &cache_file);
    for line in crate::messages::audit_delete::end_logs(&outcome, started.elapsed().as_secs_f64()) {
        native::log_markdown(&line);
    }
    outcome
}

/// After the check found `copy` and `keep` differ: both files' whole-file
/// hashes into `cache`, so the next scan no longer groups them (#888). The
/// check stops at the first difference, so this reads both again, but only
/// for a copy that turned out not to be one; the common case, a true copy,
/// costs nothing extra. Files of two sizes are never grouped, so they are
/// not read; a file that changes while it is read is not remembered.
fn remember_differing(cache: &mut KeyCache, copy: &Path, keep: &Path) {
    use hl_demo_auditor::stamp;
    let sizes = (stamp(copy).map(|s| s.size), stamp(keep).map(|s| s.size));
    if sizes.0.is_none() || sizes.0 != sizes.1 {
        return;
    }
    for path in [copy, keep] {
        remember_contents_of(cache, path);
    }
}

/// `path`'s whole-file hash into `cache`, unless it changes while read.
fn remember_contents_of(cache: &mut KeyCache, path: &Path) {
    use hl_demo_auditor::{content_hashes, stamp};
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return;
    };
    if let (Some(before), Ok(hashes)) = (stamp(&canonical), content_hashes(&canonical))
        && stamp(&canonical) == Some(before)
    {
        cache.remember_contents(&canonical, before, hashes);
    }
}

#[cfg(test)]
#[path = "audit_delete_tests.rs"]
mod tests;
