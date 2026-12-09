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
//! - `kept` tells a kept original from any other demo, for every folder scan;
//! - `swap` converts or puts back one demo;
//! - `record` keeps each batch on disk for Undo, each step recorded before
//!   its first rename;
//! - `lock` lets one job at a time, in any Studio, work on the records;
//! - `recover` finishes or rolls back a step that was cut short, and sweeps
//!   part files no record names;
//! - `cache` carries the analyzer cache entries across both.

pub mod cache;
pub mod find;
pub mod follow;
pub mod kept;
pub mod lock;
pub mod record;
pub mod recover;
pub mod swap;

use hl_demo_auditor::{ContentHashes, comparable_path};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use record::{BatchFile, ConvertEntry, EntryRef, EntryState, Live};
use swap::{Source, SwapError, UndoError, UndoTarget};

/// Where a run keeps its record and finds the caches it carries over.
#[derive(Debug, Clone, Copy)]
pub struct Places<'a> {
    pub record_dir: &'a Path,
    pub analyzer_root: &'a Path,
    /// The Duplicates audit's key cache file.
    pub audit_keys: &'a Path,
}

/// Which part of a Find, Convert or Undo a progress call is about, so the
/// bar can say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Reading each demo's header.
    Reading,
    /// Looking for a converted copy of each protocol-47 demo.
    Twins,
    Converting,
    PuttingBack,
    /// Saving the files' hashes for the Duplicates audit.
    Keys,
}

/// `(step, done, total, demo)`, called as a run goes.
pub type Progress<'a> = &'a mut dyn FnMut(Step, usize, usize, &Path);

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
    /// Cancel stopped it between two demos.
    pub cancelled: bool,
    /// Why the run stopped before its last demo: the record could not be
    /// saved, and a conversion with no record could not be undone.
    pub stopped: Option<String>,
}

/// Why one demo was not converted.
#[derive(Debug)]
pub enum ConvertFailure {
    /// This demo was skipped; the run carries on.
    Skipped(SwapError),
    /// The record could not be saved: the run stops. `converted` is set
    /// when the demo itself was converted before it (its step stays on
    /// record as cut short, which `recover` marks converted).
    RecordNotSaved {
        error: std::io::Error,
        converted: Option<Done>,
    },
}

/// A demo [`convert_one`] converted, and its files' hashes.
struct Converted {
    done: Done,
    hashes: [(PathBuf, ContentHashes); 2],
}

/// Converts each demo in `picks` in place, in order, recording each step
/// in a new batch record before its first rename and again after its last.
/// `progress` is called after each demo, converted or skipped. A demo that
/// can't be converted is skipped with its reason and the rest carry on;
/// `cancel` stops it between two demos; a record that can't be saved stops
/// it (said in [`Outcome::stopped`]).
///
/// # Errors
/// The record can't be started: nothing is converted then, since a
/// conversion with no record could not be undone.
pub fn convert_all(
    picks: &[Pick],
    places: Places<'_>,
    now_unix_secs: u64,
    cancel: &AtomicBool,
    progress: Progress<'_>,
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
    let mut keys = Vec::new();
    // The demos an older record still speaks for, read once.
    let earlier: HashSet<String> = record::live_entries(places.record_dir)
        .iter()
        .map(|l| comparable_path(&l.entry.path))
        .collect();
    for (i, pick) in picks.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            break;
        }
        match convert_one(pick, places, &mut file, &earlier) {
            Ok(converted) => {
                keys.extend(converted.hashes);
                outcome.done.push(converted.done);
            }
            Err(ConvertFailure::Skipped(e)) => {
                let reason = e.to_string();
                crate::log_markdown(&crate::messages::protocol47::swap_skipped(
                    pick.path.display(),
                    &reason,
                ));
                outcome.skipped.push(Skipped {
                    path: pick.path.clone(),
                    reason,
                });
            }
            Err(ConvertFailure::RecordNotSaved { error, converted }) => {
                let why = crate::messages::protocol47::batch_stopped(file.path.display(), &error);
                crate::log_markdown(&why);
                outcome.done.extend(converted);
                outcome.stopped = Some(why);
                progress(Step::Converting, i + 1, picks.len(), &pick.path);
                break;
            }
        }
        progress(Step::Converting, i + 1, picks.len(), &pick.path);
    }
    progress(Step::Keys, 0, 1, places.audit_keys);
    cache::remember_audit_keys(places.audit_keys, &keys);
    Ok(outcome)
}

/// Converts one demo, recording it in `file` before its first rename and
/// after its last. `earlier` holds the demos an older record speaks for.
fn convert_one(
    pick: &Pick,
    places: Places<'_>,
    file: &mut BatchFile,
    earlier: &HashSet<String>,
) -> Result<Converted, ConvertFailure> {
    let path = pick.path.as_path();
    let entry = cache::read_entry(places.analyzer_root, path);
    let mut recorded = false;
    let result = swap::convert_and_swap(path, pick.twin.as_deref(), &mut |intent| {
        let (part, twin) = match intent.source {
            Source::Part(p) => (Some(p.clone()), None),
            Source::Twin(t) => (None, Some(t.clone())),
        };
        let step = ConvertEntry {
            path: path.to_path_buf(),
            kept: intent.kept.to_path_buf(),
            size_bytes: intent.size_bytes,
            hash: intent.hash.to_string(),
            twin,
            part,
            aside: None,
            volume: path.parent().and_then(crate::sys::volume::serial_of),
            state: EntryState::Converting,
        };
        // A `_p47` name taken in between: the same step, the next name.
        if recorded && let Some(last) = file.batch.entries.last_mut() {
            *last = step;
        } else {
            file.batch.entries.push(step);
            recorded = true;
        }
        record::save(file)
    });
    let swapped = match result {
        Ok(swapped) => swapped,
        Err(e) => {
            if recorded {
                end_step(file, &e);
            }
            return Err(match e {
                SwapError::Record(error) => ConvertFailure::RecordNotSaved {
                    error,
                    converted: None,
                },
                other => ConvertFailure::Skipped(other),
            });
        }
    };
    cache::carry_after_convert(places.analyzer_root, entry, &swapped.path, &swapped.kept);
    let done = Done {
        path: swapped.path.clone(),
        kept: swapped.kept.clone(),
        twin: swapped.adopted_twin.clone(),
    };
    if let Some(last) = file.batch.entries.last_mut() {
        last.state = EntryState::Converted;
        last.part = None;
    }
    if let Err(error) = record::save(file) {
        return Err(ConvertFailure::RecordNotSaved {
            error,
            converted: Some(done),
        });
    }
    // An older entry for this demo (its original put back outside Studio,
    // then converted again) must not come back once this one is undone.
    let superseded = match earlier.contains(&comparable_path(path)) {
        true => {
            record::supersede_older(places.record_dir, &file.path, file.batch.entries.len() - 1)
        }
        false => Ok(0),
    };
    match superseded {
        Ok(0) => {}
        Ok(n) => crate::log_markdown(&crate::messages::protocol47::superseded(path.display(), n)),
        Err(e) => crate::log_markdown(&crate::messages::protocol47::record_step_failed(
            "older entries of a demo converted again",
            e,
        )),
    }
    Ok(Converted {
        done,
        hashes: [
            (swapped.path, swapped.converted_hashes),
            (swapped.kept, swapped.original_hashes),
        ],
    })
}

/// Records how a recorded step that failed ended: nothing moved, so it is
/// put back as it was; but a demo whose original could not return to its
/// name stays a cut-short step, for `recover` to finish.
fn end_step(file: &mut BatchFile, e: &SwapError) {
    if matches!(
        e,
        SwapError::PlaceConverted {
            restored: false,
            ..
        }
    ) {
        return;
    }
    if let Some(last) = file.batch.entries.last_mut() {
        last.state = EntryState::RolledBack;
        last.part = None;
    }
    if let Err(err) = record::save(file) {
        crate::log_markdown(&crate::messages::protocol47::record_not_updated(
            file.path.display(),
            err,
        ));
    }
}

/// Which converted demos an Undo puts back.
#[derive(Debug, Clone)]
pub enum UndoWhich {
    /// Every demo of the newest batch still converted, in a folder that is
    /// there.
    LastBatch,
    /// The demos these rows name, each from the record entry it was listed
    /// from (#1561).
    Demos(Vec<EntryRef>),
}

/// The record entries `which` names, one per demo, and the demos named
/// that no record offers any more. A demo named whose files are away is
/// among the entries, so its Undo says why it waits (`undo_one`). Each row
/// is matched by its record entry ([`record::find_entry`]): two sticks
/// used at one letter can hold the same path (#1561).
fn undo_targets(which: &UndoWhich, record_dir: &Path) -> (Vec<Live>, Vec<PathBuf>) {
    match which {
        UndoWhich::LastBatch => (
            record::newest_undoable(record_dir)
                .map(|(_, entries)| entries)
                .unwrap_or_default(),
            Vec::new(),
        ),
        UndoWhich::Demos(rows) => {
            let entries = record::converted_entries(record_dir);
            let mut out: Vec<Live> = Vec::new();
            let mut not_on_record = Vec::new();
            for row in rows {
                match record::find_entry(&entries, row) {
                    Some(l) => {
                        if !out
                            .iter()
                            .any(|o| o.record == l.record && o.index == l.index)
                        {
                            out.push(l.clone());
                        }
                    }
                    None => not_on_record.push(row.path.clone()),
                }
            }
            (out, not_on_record)
        }
    }
}

/// Puts back the converted demos `which` names, each refused one skipped with
/// its reason. One whose files changed since (the converted demo edited, the
/// kept original gone or replaced) is marked so in its record, and no Undo
/// offers it again; whatever is at its `_p47` name stays there. One that
/// can't be told now (its folder away, a file in use) stays on offer.
/// `cancel` stops it between two demos.
pub fn undo(
    which: &UndoWhich,
    places: Places<'_>,
    cancel: &AtomicBool,
    progress: Progress<'_>,
) -> Outcome {
    let (targets, not_on_record) = undo_targets(which, places.record_dir);
    let mut outcome = Outcome::default();
    for path in not_on_record {
        let reason = crate::messages::protocol47::UNDO_NOT_ON_RECORD.to_string();
        crate::log_markdown(&crate::messages::protocol47::undo_skipped(
            path.display(),
            &reason,
        ));
        outcome.skipped.push(Skipped { path, reason });
    }
    if let UndoWhich::LastBatch = which {
        outcome.record = targets.first().map(|l| l.record.clone());
    }
    // Each record read once and rewritten after each of its demos.
    let mut files: HashMap<PathBuf, BatchFile> = HashMap::new();
    let mut keys = Vec::new();
    let total = targets.len();
    for (n, live) in targets.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            outcome.cancelled = true;
            break;
        }
        let entry = &live.entry;
        let file = match files.entry(live.record.clone()) {
            std::collections::hash_map::Entry::Occupied(o) => Some(o.into_mut()),
            std::collections::hash_map::Entry::Vacant(v) => {
                record::read(&live.record).map(|b| v.insert(b))
            }
        };
        let result = match file {
            Some(file) if file.batch.entries.get(live.index) == Some(entry) => {
                undo_one(file, live.index, places)
            }
            // The record changed under us: leave it for the next Undo.
            _ => Err(UndoError::Io(std::io::ErrorKind::NotFound.into())),
        };
        match result {
            Ok(undone) => {
                outcome.leftovers.extend(undone.leftover);
                keys.extend(undone.hashes);
                outcome.done.push(Done {
                    path: entry.path.clone(),
                    kept: entry.kept.clone(),
                    twin: entry.twin.clone(),
                });
            }
            Err(e) => {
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
        progress(Step::PuttingBack, n + 1, total, &entry.path);
    }
    progress(Step::Keys, 0, 1, places.audit_keys);
    cache::remember_audit_keys(places.audit_keys, &keys);
    outcome
}

/// Puts entry `i` of `file` back, recording the step before its first
/// rename and its end after, and carries the kept original's cache entry
/// home.
fn undo_one(file: &mut BatchFile, i: usize, places: Places<'_>) -> Result<swap::Undone, UndoError> {
    let entry = file.batch.entries[i].clone();
    // Nothing can be told about files that are away: not a change, a wait.
    // Checked here, on the entry as the record holds it now, as well as
    // when the list was made: the drive can go between the two.
    if let Some(away) = record::away(&entry) {
        return Err(UndoError::Away(away));
    }
    let cached = cache::read_entry(places.analyzer_root, &entry.kept);
    let mut recorded = false;
    let result = swap::undo_swap(
        UndoTarget {
            path: &entry.path,
            kept: &entry.kept,
            size_bytes: entry.size_bytes,
            hash: &entry.hash,
            twin: entry.twin.as_deref(),
        },
        &mut |aside| {
            let e = &mut file.batch.entries[i];
            e.state = EntryState::Undoing;
            e.aside = aside.map(Path::to_path_buf);
            recorded = true;
            record::save(file)
        },
    );
    let state = match &result {
        Ok(_) => EntryState::Undone,
        Err(e) if e.is_final() => EntryState::ChangedSince,
        // Left half done on record: `recover` finishes it.
        Err(UndoError::HalfDone(_)) => return result,
        Err(_) if recorded => EntryState::Converted,
        // Nothing moved and nothing recorded: the entry is as it was.
        Err(_) => return result,
    };
    let e = &mut file.batch.entries[i];
    e.state = state;
    e.aside = None;
    if let Err(err) = record::save(file) {
        crate::log_markdown(&crate::messages::protocol47::record_not_updated(
            file.path.display(),
            err,
        ));
    }
    if result.is_ok() {
        cache::carry_after_undo(places.analyzer_root, cached, &entry.path);
    }
    result
}

/// Stops offering Undo for the demos `rows` name, converted or a step cut
/// short that waits (its files away for good): each row's entry (matched as
/// Undo matches it, so another stick's entry for the same path stays,
/// #1561), and any older live entry for the same demo it hides, are marked
/// [`EntryState::Forgotten`], so none comes back; their files stay as they
/// are. Returns how many demos were found.
///
/// # Errors
/// A record could not be saved.
pub fn forget(rows: &[EntryRef], record_dir: &Path) -> std::io::Result<usize> {
    let mut count = 0;
    let live = record::live_entries(record_dir);
    let entries: Vec<&Live> = rows
        .iter()
        .filter_map(|row| record::find_entry(&live, row))
        .collect();
    for live in entries {
        let forgotten = record::retire(
            record_dir,
            &live.entry.path,
            live.entry.volume,
            None,
            EntryState::Forgotten,
        )?;
        count += usize::from(forgotten > 0);
    }
    Ok(count)
}

/// Whether process `pid` is running and is this program: a temporary
/// record names its writer by process id, and Windows hands a dead Studio's
/// id to any new process, which must not keep its record waiting (#1943).
fn studio_runs_as(processes: &sysinfo::System, pid: u32) -> bool {
    let own = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.file_name().map(|n| n.to_os_string()));
    processes
        .process(sysinfo::Pid::from_u32(pid))
        .is_some_and(|p| {
            own.as_deref()
                .is_some_and(|n| p.name().eq_ignore_ascii_case(n))
        })
}

/// Finishes or rolls back every step the records show cut short
/// (`recover`), logging what it did and why any waits. Run at start-up and
/// before each Find and Convert, with the record lock held.
pub fn put_right(record_dir: &Path, _lock: &lock::RecordLock) -> recover::Recovered {
    use crate::messages::protocol47 as m;
    // The process list is read only when a temporary file is found: most
    // runs have none, and a snapshot of every process is not free (#1561).
    let running = std::cell::OnceCell::new();
    let alive = |pid: u32| studio_runs_as(running.get_or_init(crate::sys::process::snapshot), pid);
    for outcome in follow::recover_follow_tmps(record_dir, &alive) {
        let tmp = outcome.tmp.display();
        match outcome.kind {
            follow::FollowKind::Finished(moves) => {
                for (old, new) in moves {
                    crate::log_markdown(&m::rename_follow_finished(old.display(), new.display()));
                }
            }
            follow::FollowKind::Dropped(why) => {
                crate::log_markdown(&m::rename_follow_dropped(tmp, why));
            }
            follow::FollowKind::Waiting(why) => {
                crate::log_markdown(&m::rename_follow_waits(tmp, why));
            }
        }
    }
    for path in record::remove_stale_tmps(record_dir, &alive) {
        crate::log_markdown(&m::stale_tmp_removed(path.display()));
    }
    match record::adopt_volumes(record_dir) {
        Ok(0) => {}
        Ok(n) => crate::log_markdown(&m::volumes_adopted(n)),
        Err(e) => crate::log_markdown(&m::record_step_failed("a new drive's serial", e)),
    }
    let done = recover::recover(record_dir);
    for path in &done.converted {
        crate::log_markdown(&m::recovered_converted(path.display()));
    }
    for path in &done.put_back {
        crate::log_markdown(&m::recovered_put_back(path.display()));
    }
    for path in &done.changed {
        crate::log_markdown(&m::recovered_changed(path.display()));
    }
    for w in &done.waiting {
        crate::log_markdown(&m::recover_waiting(w.path.display(), &w.why));
    }
    for path in &done.removed {
        crate::log_markdown(&m::part_file_removed(path.display()));
    }
    done
}

/// What the "Undo Last Convert" button would put back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UndoableBatch {
    pub record: PathBuf,
    pub count: usize,
    pub created_unix_secs: u64,
    /// The folders its demos are in, for the confirm.
    pub folders: Vec<PathBuf>,
}

/// The newest batch with a demo Undo can put back now, if any.
pub fn undoable(record_dir: &Path) -> Option<UndoableBatch> {
    let (record, entries) = record::newest_undoable(record_dir)?;
    let created_unix_secs = record::read(&record).map_or(0, |b| b.batch.created_unix_secs);
    let mut folders: Vec<PathBuf> = Vec::new();
    for l in &entries {
        if let Some(dir) = l.entry.path.parent()
            && !folders.iter().any(|f| record::same_path(f, dir))
        {
            folders.push(dir.to_path_buf());
        }
    }
    Some(UndoableBatch {
        record,
        count: entries.len(),
        created_unix_secs,
        folders,
    })
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
