//! Converting protocol-47 demos in place, in bulk, with an Undo (#1553): the
//! Demo Auditor's Repair tab, the one place for demos that don't play right.
//!
//! The game's `viewdemo` refuses a protocol-47 demo (2004-era recordings),
//! and Studio's own `viewdemo` paths play a converted copy in its cache
//! (`protocol48_copies`, #1549); the stock game and other people's tools still
//! meet the original. This converts the files themselves with
//! `protocol47::convert_in_place`: the original is kept beside it as
//! `<stem>_p47.dem` and the converted demo takes its name, so every path
//! that pointed at the demo still does (`swap`).
//!
//! This is the one action that renames files in the game's own `dod\` folder
//! (Studio otherwise writes only into `dod_addon`): the demos are the user's,
//! and they asked for them converted where they are.
//!
//! - `find` lists the protocol-47 demos in a folder, and the converted ones
//!   Undo can put back;
//! - `swap` converts or puts back one demo;
//! - `record` keeps each batch on disk for Undo;
//! - `cache` carries the analyzer cache entries across both.

pub mod cache;
pub mod find;
pub mod record;
pub mod swap;

use serde::Serialize;
use std::path::{Path, PathBuf};

use record::{BatchFile, ConvertEntry, EntryState};
use swap::{SwapError, UndoError, UndoTarget};

/// Where a run keeps its record and finds the caches it carries over.
#[derive(Debug, Clone, Copy)]
pub struct Places<'a> {
    pub record_dir: &'a Path,
    pub analyzer_root: &'a Path,
    /// The Duplicates audit's key cache file.
    pub audit_keys: &'a Path,
}

/// One demo to convert, and the twin `find` found for it, if any (adopted
/// only when it sits beside it and still holds exactly the conversion).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Pick {
    pub path: PathBuf,
    #[serde(default)]
    pub twin: Option<PathBuf>,
}

/// One demo a run converted or put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Done {
    pub path: PathBuf,
    pub kept: PathBuf,
    /// The twin adopted (convert) or given its name back (undo).
    pub twin: Option<PathBuf>,
}

/// One demo a run skipped, and why in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: String,
}

/// What a Convert or an Undo run did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub done: Vec<Done>,
    pub skipped: Vec<Skipped>,
    /// The record a Convert run wrote (and an Undo of all of it reads).
    pub record: Option<PathBuf>,
    /// Converted demos an Undo moved aside and could not remove.
    pub leftovers: Vec<PathBuf>,
}

/// Converts each demo in `picks` in place, in order, recording each one in a
/// new batch record as soon as it is swapped. `on_done(done, total, demo)` is
/// called after each one, converted or skipped. A demo that can't be
/// converted is skipped with its reason, and the rest carry on.
///
/// # Errors
/// The record can't be started: nothing is converted then, since a
/// conversion with no record could not be undone.
pub fn convert_all(
    picks: &[Pick],
    places: Places<'_>,
    now_unix_secs: u64,
    on_done: &mut dyn FnMut(usize, usize, &Path),
) -> std::io::Result<Outcome> {
    if picks.is_empty() {
        // No record for a batch of nothing: Undo would offer it.
        return Ok(Outcome::default());
    }
    let mut file = record::start_batch(places.record_dir, now_unix_secs)?;
    let mut outcome = Outcome {
        record: Some(file.path.clone()),
        ..Outcome::default()
    };
    for (i, pick) in picks.iter().enumerate() {
        match convert_one(pick, places, &mut file) {
            Ok(done) => outcome.done.push(done),
            Err(reason) => outcome.skipped.push(Skipped {
                path: pick.path.clone(),
                reason,
            }),
        }
        on_done(i + 1, picks.len(), &pick.path);
    }
    let touched: Vec<PathBuf> = outcome
        .done
        .iter()
        .flat_map(|d| [d.path.clone(), d.kept.clone()])
        .collect();
    cache::remember_audit_keys(places.audit_keys, &touched);
    Ok(outcome)
}

/// Converts one demo and adds it to `file`'s record.
fn convert_one(pick: &Pick, places: Places<'_>, file: &mut BatchFile) -> Result<Done, String> {
    let path = pick.path.as_path();
    let entry = cache::read_entry(places.analyzer_root, path);
    let swapped =
        swap::convert_and_swap(path, pick.twin.as_deref()).map_err(|e| reason_for(path, &e))?;
    file.batch.entries.push(ConvertEntry {
        path: swapped.path.clone(),
        kept: swapped.kept.clone(),
        size_bytes: swapped.size_bytes,
        hash: swapped.hash.clone(),
        twin: swapped.adopted_twin.clone(),
        state: EntryState::Converted,
    });
    if let Err(e) = record::save(file) {
        // The demo is converted and its original kept: say where, since Undo
        // won't know.
        crate::log_markdown(&crate::messages::protocol47::record_not_saved(
            file.path.display(),
            swapped.kept.display(),
            e,
        ));
    }
    cache::carry_after_convert(places.analyzer_root, entry, &swapped.path, &swapped.kept);
    Ok(Done {
        path: swapped.path,
        kept: swapped.kept,
        twin: swapped.adopted_twin,
    })
}

/// The words for a skipped demo, logged with its path.
fn reason_for(path: &Path, e: &SwapError) -> String {
    let reason = e.to_string();
    crate::log_markdown(&crate::messages::protocol47::swap_skipped(
        path.display(),
        &reason,
    ));
    reason
}

/// Which converted demos an Undo puts back.
#[derive(Debug, Clone)]
pub enum UndoWhich {
    /// Every demo of the newest batch still converted.
    LastBatch,
    /// The demos at these paths, from whichever batch converted each.
    Demos(Vec<PathBuf>),
}

/// Puts back the converted demos `which` names, each refused one skipped with
/// its reason. One whose files changed since (the converted demo edited, the
/// kept original gone or replaced) is marked so in its record, and no Undo
/// offers it again; whatever is at its `_p47` name stays there.
pub fn undo(
    which: &UndoWhich,
    places: Places<'_>,
    on_done: &mut dyn FnMut(usize, usize, &Path),
) -> Outcome {
    let targets: Vec<(BatchFile, usize)> = match which {
        UndoWhich::LastBatch => record::newest_undoable(places.record_dir)
            .map(|b| {
                (0..b.batch.entries.len())
                    .rev()
                    .filter(|&i| b.batch.entries[i].state == EntryState::Converted)
                    .map(|i| (b.clone(), i))
                    .collect()
            })
            .unwrap_or_default(),
        UndoWhich::Demos(paths) => paths
            .iter()
            .filter_map(|p| record::entry_for(places.record_dir, p))
            .collect(),
    };
    let mut outcome = Outcome::default();
    if let UndoWhich::LastBatch = which {
        outcome.record = targets.first().map(|(b, _)| b.path.clone());
    }
    let total = targets.len();
    for (n, (file, i)) in targets.into_iter().enumerate() {
        let entry = file.batch.entries[i].clone();
        match undo_one(&entry, places) {
            Ok(leftover) => {
                set_state(&file.path, i, EntryState::Undone);
                outcome.leftovers.extend(leftover);
                outcome.done.push(Done {
                    path: entry.path.clone(),
                    kept: entry.kept.clone(),
                    twin: entry.twin.clone(),
                });
            }
            Err(e) => {
                // The files are no longer what the record says: it can never
                // apply again. Anything else (a file in use) may pass later.
                if matches!(
                    e,
                    UndoError::ConvertedChanged | UndoError::KeptGone | UndoError::KeptChanged
                ) {
                    set_state(&file.path, i, EntryState::ChangedSince);
                }
                let reason = e.to_string();
                crate::log_markdown(&crate::messages::protocol47::undo_skipped(
                    entry.path.display(),
                    &reason,
                ));
                outcome.skipped.push(Skipped {
                    path: entry.path.clone(),
                    reason,
                });
            }
        }
        on_done(n + 1, total, &entry.path);
    }
    let touched: Vec<PathBuf> = outcome
        .done
        .iter()
        .flat_map(|d| std::iter::once(d.path.clone()).chain(d.twin.clone()))
        .collect();
    cache::remember_audit_keys(places.audit_keys, &touched);
    outcome
}

/// Puts one demo back, carrying the kept original's cache entry home.
fn undo_one(entry: &ConvertEntry, places: Places<'_>) -> Result<Option<PathBuf>, UndoError> {
    let cached = cache::read_entry(places.analyzer_root, &entry.kept);
    let undone = swap::undo_swap(UndoTarget {
        path: &entry.path,
        kept: &entry.kept,
        size_bytes: entry.size_bytes,
        hash: &entry.hash,
        twin: entry.twin.as_deref(),
    })?;
    cache::carry_after_undo(places.analyzer_root, cached, &entry.path);
    Ok(undone.leftover)
}

/// Sets entry `i`'s state in the record at `path`, reading it fresh so two
/// entries of one batch undone in turn both keep their state.
fn set_state(path: &Path, i: usize, state: EntryState) {
    let Some(mut file) = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .map(|batch| BatchFile {
            path: path.to_path_buf(),
            batch,
        })
    else {
        return;
    };
    if let Some(e) = file.batch.entries.get_mut(i) {
        e.state = state;
    }
    if let Err(e) = record::save(&file) {
        crate::log_markdown(&crate::messages::protocol47::record_not_updated(
            path.display(),
            e,
        ));
    }
}

/// What the "Undo Last Convert" button would put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UndoableBatch {
    pub record: PathBuf,
    pub count: usize,
    pub created_unix_secs: u64,
}

/// The newest batch with a demo still converted, if any.
pub fn undoable(record_dir: &Path) -> Option<UndoableBatch> {
    record::newest_undoable(record_dir).map(|b| UndoableBatch {
        count: b
            .batch
            .entries
            .iter()
            .filter(|e| e.state == EntryState::Converted)
            .count(),
        created_unix_secs: b.batch.created_unix_secs,
        record: b.path,
    })
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
