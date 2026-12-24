//! Running a split (#624): the demo is read once, then each map asked for is
//! cut out ([`extract`]), written next to the demo and
//! checked by reading it back, with each map's own progress and outcome
//! (#876). What the maps are and how one is cut out is `demo_split.rs`.

use crate::demo_split::{MapSegment, extract, found_segments, read_error, segments, split_name_at};
use crate::patch::protocol47::new_part_file;
use crate::patch::protocol47_files::recover::sweep_part_files_named;
use crate::patch::protocol47_files::swap::ASIDE_SUFFIX;
use crate::sys::file_in_use::retry_while_in_use;
use crate::sys::file_move::move_no_replace;

/// One demo a split wrote.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Written {
    /// Which map of the original this is ([`MapSegment::index`], 0 for the
    /// first). The original's own analysis covers map 0 only
    /// (`analysis::use_segment_boundary`), so the queue carries a highlight's
    /// work over to that piece alone (#217).
    pub index: usize,
    pub path: String,
    pub map: String,
    pub seconds: f32,
    pub size_bytes: u64,
}

/// Writes maps `keep` of the demo at `path` as demos of their own, next to
/// it, and checks each one reads back as a demo with exactly that one map.
/// The original is never changed. A map's BSP checksum, for a header that
/// needs one, is looked up in the demo's own `maps` folder and then in
/// `map_dirs`.
pub fn split_file(
    path: &std::path::Path,
    keep: &[usize],
    map_dirs: &[std::path::PathBuf],
) -> Result<Vec<Written>, String> {
    split_file_with_progress(path, Keep::These(keep), map_dirs, &mut |_| {})
}

/// Which maps a split writes.
pub enum Keep<'a> {
    /// These, by [`MapSegment::index`].
    These(&'a [usize]),
    /// Every map at least this many seconds long ([`keep_at_least`]).
    AtLeast(f32),
}

/// Every map at least `min_seconds` long. A shorter one is almost always the
/// next map loading as the recording stopped, so Split Maps leaves it
/// unticked too. When that leaves nothing, every map.
pub fn keep_at_least(segs: &[MapSegment], min_seconds: f32) -> Vec<usize> {
    let long: Vec<usize> = segs
        .iter()
        .filter(|s| s.seconds() >= min_seconds)
        .map(|s| s.index)
        .collect();
    if long.is_empty() {
        segs.iter().map(|s| s.index).collect()
    } else {
        long
    }
}

/// How far a split has got, for a progress bar and each map's row (#876).
#[derive(Clone, Debug, serde::Serialize)]
pub struct SplitProgress {
    /// 0.0 to 1.0 over the whole split.
    pub fraction: f32,
    /// "reading" the demo; then, for one map, "waiting" its turn, "writing"
    /// it (and waiting for room to check it), "checking" it read back, and "finished", "failed" or "cancelled".
    pub stage: &'static str,
    /// The map this is about; empty while reading.
    pub map: String,
    /// Which of `parts` (1-based); 0 while reading.
    pub part: usize,
    pub parts: usize,
    /// The map's [`MapSegment::index`]; `None` while reading.
    pub index: Option<usize>,
    /// 0.0 to 1.0 through this map's own write and check (the write is the
    /// first half); through the read itself while reading.
    pub map_fraction: f32,
    /// How many maps have finished, failed or been cancelled.
    pub done: usize,
    /// What a finished map wrote.
    pub file: Option<Written>,
    /// Why a failed map failed.
    pub error: Option<String>,
}

/// A map a split couldn't write.
#[derive(Clone, Debug, serde::Serialize)]
pub struct MapFailure {
    pub index: usize,
    pub map: String,
    pub error: String,
}

/// What a split did with each map it was asked for (#876): one map failing
/// no longer stops the others.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct SplitReport {
    /// In the order the maps were asked for.
    pub written: Vec<Written>,
    pub failed: Vec<MapFailure>,
    /// Cancel stopped at least one map.
    pub cancelled: bool,
}

impl SplitReport {
    /// Why each map that failed did, on one line.
    pub fn errors(&self) -> String {
        self.failed
            .iter()
            .map(|f| f.error.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The written maps and whether Cancel stopped it, or an error naming
    /// every map that failed, for callers that treat any failure as the
    /// split's. The other maps still run, so the error also names the files
    /// they wrote: the caller drops them (the queue keeps the demo), and they
    /// would otherwise sit next to it unmentioned.
    pub fn into_written(self) -> Result<(Vec<Written>, bool), String> {
        if self.failed.is_empty() {
            return Ok((self.written, self.cancelled));
        }
        let mut error = self.errors();
        if !self.written.is_empty() {
            let names: Vec<String> = self
                .written
                .iter()
                .map(|w| {
                    let path = std::path::Path::new(&w.path);
                    path.file_name()
                        .map_or_else(|| w.path.clone(), |n| n.to_string_lossy().to_string())
                })
                .collect();
            error.push_str(&crate::messages::demo_split::still_written(&names));
        }
        Err(error)
    }
}

/// How much [`run_bounded`] runs at once.
#[derive(Clone, Copy)]
struct Limits {
    jobs: usize,
    /// Of the files being worked on. One bigger than this runs alone.
    bytes: usize,
}

/// At most this many maps are checked at once.
const MAX_CHECKS_AT_ONCE: usize = 4;

/// The maps checked at once are at most this many bytes of demo together.
/// Each check decodes the written map whole, which takes 7-8 times its
/// file's size in memory (370-895 MB for demos of 47-124 MB,
/// `docs/demo_analyzer_load_performance.md`), on top of the source demo's
/// own decode: this keeps the checks to about 1.1 GB.
const MAX_CHECKED_BYTES_AT_ONCE: usize = 150_000_000;

/// The jobs [`run_bounded`] has going, and what the ended ones returned.
struct Running<R> {
    /// Each job, as it ends: its place, its bytes and its result.
    ended: std::sync::mpsc::Receiver<(usize, usize, std::thread::Result<R>)>,
    jobs: usize,
    bytes: usize,
    results: Vec<(usize, R)>,
}

impl<R> Running<R> {
    /// Waits until one job, whichever is first, ends. A job that panicked
    /// panics here.
    fn wait_for_one(&mut self) {
        // Never `Err`: `run_bounded` holds a sender of its own.
        let Ok((place, bytes, result)) = self.ended.recv() else {
            return;
        };
        self.jobs -= 1;
        self.bytes -= bytes;
        match result {
            Ok(r) => self.results.push((place, r)),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
}

/// Runs `work` on each job of `jobs`, each on a thread of its own, as many at
/// once as `limits` allow; `bytes_of` says how big a job is. The next job is
/// pulled, on this thread, only once fewer than `limits.jobs` are going, so
/// `jobs` can do work of its own (here: write the map out of a demo that
/// can't leave this thread) without running ahead; it then starts once its
/// bytes fit too. Results come back in the jobs' order, whichever ended first.
fn run_bounded<J: Send, R: Send>(
    limits: Limits,
    jobs: impl Iterator<Item = J>,
    bytes_of: &dyn Fn(&J) -> usize,
    work: &(dyn Fn(J) -> R + Sync),
) -> Vec<R> {
    let (sender, ended) = std::sync::mpsc::channel();
    let mut running = Running {
        ended,
        jobs: 0,
        bytes: 0,
        results: Vec::new(),
    };
    std::thread::scope(|s| {
        for (place, job) in jobs.enumerate() {
            let bytes = bytes_of(&job);
            while running.jobs > 0 && running.bytes + bytes > limits.bytes {
                running.wait_for_one();
            }
            running.jobs += 1;
            running.bytes += bytes;
            let sender = sender.clone();
            s.spawn(move || {
                // Caught so that a panicking job still says it ended; without
                // that, this would wait for it forever.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(job)));
                let _ = sender.send((place, bytes, result));
            });
            while running.jobs >= limits.jobs.max(1) {
                running.wait_for_one();
            }
        }
        while running.jobs > 0 {
            running.wait_for_one();
        }
    });
    running.results.sort_by_key(|(place, _)| *place);
    running.results.into_iter().map(|(_, r)| r).collect()
}

/// Saves `bytes` as `dir/name.dem`, or `name (2).dem` and so on when that
/// exists. Written to a part file first, so a Studio closed midway leaves no
/// cut-off demo that [`split_files`](crate::demo_maps_scan::split_files)
/// would take for the map already split.
fn save_new(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    let part = write_part(&dir.join(format!("{name}.dem")), bytes)?;
    place_part(&part, dir, name)
}

/// Writes `bytes` to a part file of its own beside `target` and returns its
/// path. Named by [`new_part_file`], so two splits of one demo never share
/// one; one a closed Studio left is cleared by [`sweep_left_parts`]. A failed
/// one is removed.
fn write_part(target: &std::path::Path, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    use std::io::Write as _;
    let failed = |e| crate::messages::could_not_write(target.display(), e);
    let (part, mut file) = new_part_file(target).map_err(failed)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(failed(e));
    }
    Ok(part)
}

/// Whether `name`, a part file's, is of a map a split writes: the name it was
/// for has `_split<N>_` in it ([`split_name_at`]). Undo's moved-aside demos
/// (`.undo.part`) are not.
fn is_split_part(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some((stem, rest)) = lower.rsplit_once(".dem.") else {
        return false;
    };
    let is_split_name = stem.match_indices("_split").any(|(at, tag)| {
        let after = &stem[at + tag.len()..];
        after
            .split_once('_')
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    });
    is_split_name && !rest.ends_with(ASIDE_SUFFIX)
}

/// Removes, in the folder of `demo`, the part files that splits cut off (a
/// closed Studio, a crash) left: before a new split writes there, since each
/// can be as large as a map's demo. Only by the rules of
/// `protocol47_files::recover::sweep_part_files`: Studio's own part naming,
/// its process gone, not written just now, in no program and not in `named`
/// (the ones a convert record names). Returns the removed ones.
pub fn sweep_left_parts(
    demo: &std::path::Path,
    named: &std::collections::HashSet<String>,
    now: std::time::SystemTime,
) -> Vec<std::path::PathBuf> {
    sweep_part_files_named(demo.parent(), &is_split_part, named, now).removed
}

/// Moves `part` to `dir/name.dem`, or to the first of `name (2).dem` and so
/// on that is free. The move itself claims the name, so two maps saved at
/// once can never take the same one. When it can't be moved, it is removed.
fn place_part(
    part: &std::path::Path,
    dir: &std::path::Path,
    name: &str,
) -> Result<std::path::PathBuf, String> {
    for n in 1.. {
        let path = if n == 1 {
            dir.join(format!("{name}.dem"))
        } else {
            dir.join(format!("{name} ({n}).dem"))
        };
        // A virus scan can hold the file just written for a moment (#2013).
        match retry_while_in_use(|| move_no_replace(part, &path)) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                let _ = std::fs::remove_file(part);
                return Err(crate::messages::could_not_write(path.display(), e));
            }
        }
    }
    unreachable!("an unused name")
}

/// What happened to one map.
enum MapOutcome {
    Written(Written),
    Failed(String),
    Cancelled,
}

/// One map cut out of the demo, to be checked and saved.
struct CutMap<'a> {
    /// [`MapSegment::index`].
    index: usize,
    map: &'a str,
    /// The whole demo file it will be.
    bytes: Vec<u8>,
    /// Where it is saved, and under what name (without the `.dem`).
    dir: &'a std::path::Path,
    name: String,
}

/// Reads `cut` back and, when it is a demo of exactly its one map, saves it.
/// `report` hears the map's own share of the split, from 0.5 (the write was
/// the first half) to 1.0. `cancel` is asked once more just before the save.
fn check_and_save(
    cut: &CutMap,
    report: &dyn Fn(f32),
    cancel: &(dyn Fn() -> bool + Sync),
) -> MapOutcome {
    report(0.5);
    let back = match dem::open_demo_from_bytes_with_progress(&cut.bytes, &mut |read, total| {
        report(0.5 + 0.5 * read as f32 / total.max(1) as f32)
    }) {
        Ok(back) => back,
        Err(e) => {
            return MapOutcome::Failed(crate::messages::demo_split::map_did_not_read_back(
                cut.index + 1,
                cut.map,
                e,
            ));
        }
    };
    let back_segs = segments(&back);
    if back_segs.len() != 1 || back_segs[0].map != cut.map {
        return MapOutcome::Failed(crate::messages::demo_split::map_read_back_as_other_maps(
            cut.index + 1,
            cut.map,
            back_segs.len(),
        ));
    }
    if cancel() {
        return MapOutcome::Cancelled;
    }
    match save_new(cut.dir, &cut.name, &cut.bytes) {
        Ok(target) => MapOutcome::Written(Written {
            index: cut.index,
            path: target.to_string_lossy().to_string(),
            map: cut.map.to_string(),
            seconds: back_segs[0].seconds(),
            size_bytes: cut.bytes.len() as u64,
        }),
        Err(e) => MapOutcome::Failed(e),
    }
}

/// Tells `progress` how each map is doing, from whichever thread is on it.
struct Reporter<'a> {
    progress: &'a mut (dyn FnMut(SplitProgress) + Send),
    /// Each map's own 0.0-1.0, by its place in the maps asked for.
    fractions: Vec<f32>,
    done: usize,
}

impl Reporter<'_> {
    /// Map `index` (`map`), the `k`th asked for, is at `stage`.
    fn map(
        &mut self,
        k: usize,
        index: usize,
        map: &str,
        stage: &'static str,
        map_fraction: f32,
        outcome: Option<&MapOutcome>,
    ) {
        if let Some(f) = self.fractions.get_mut(k) {
            *f = map_fraction;
        }
        if outcome.is_some() {
            self.done += 1;
        }
        let parts = self.fractions.len().max(1);
        let sum: f32 = self.fractions.iter().sum();
        (self.progress)(SplitProgress {
            fraction: READ_SHARE + (1.0 - READ_SHARE) * sum / parts as f32,
            stage,
            map: map.to_string(),
            part: k + 1,
            parts,
            index: Some(index),
            map_fraction,
            done: self.done,
            file: match outcome {
                Some(MapOutcome::Written(w)) => Some(w.clone()),
                _ => None,
            },
            error: match outcome {
                Some(MapOutcome::Failed(e)) => Some(e.clone()),
                _ => None,
            },
        });
    }
}

/// Reading the demo is this much of a split; the rest is shared between the
/// maps written, half writing and half reading each one back.
const READ_SHARE: f32 = 0.4;

/// [`split_file`], parsing the demo once even when the maps to keep depend on
/// their lengths, and calling `progress` as it goes: about every 1% of a
/// parse, and at each map.
pub fn split_file_with_progress(
    path: &std::path::Path,
    keep: Keep,
    map_dirs: &[std::path::PathBuf],
    progress: &mut (dyn FnMut(SplitProgress) + Send),
) -> Result<Vec<Written>, String> {
    split_file_cancellable(path, keep, map_dirs, progress, &|| false).map(|(written, _)| written)
}

/// [`split_file_report`] for callers that treat any map failing as the
/// split failing. Returns what was written and whether Cancel stopped it.
pub fn split_file_cancellable(
    path: &std::path::Path,
    keep: Keep,
    map_dirs: &[std::path::PathBuf],
    progress: &mut (dyn FnMut(SplitProgress) + Send),
    cancel: &(dyn Fn() -> bool + Sync),
) -> Result<(Vec<Written>, bool), String> {
    split_file_report(path, keep, map_dirs, progress, cancel)?.into_written()
}

/// Writes maps `keep` of the demo at `path` as demos of their own, reading
/// the demo once (#876). The maps are cut out and written one at a time on
/// this thread (the parsed demo stays on it), and each is checked, read
/// back as a demo with exactly that one map, and saved on a thread of its
/// own while the next is written: up to `MAX_CHECKS_AT_ONCE` maps and
/// `MAX_CHECKED_BYTES_AT_ONCE` at once.
///
/// One map failing doesn't stop the others. `cancel` stops it after the
/// demo is read, before a map starts, while one is written, and before one
/// is saved; a map already saved stays. Every map asked for ends with a
/// "finished", "failed" or "cancelled" `progress` call. `Err` only when the
/// demo can't be read at all.
pub fn split_file_report(
    path: &std::path::Path,
    keep: Keep,
    map_dirs: &[std::path::PathBuf],
    progress: &mut (dyn FnMut(SplitProgress) + Send),
    cancel: &(dyn Fn() -> bool + Sync),
) -> Result<SplitReport, String> {
    let bytes =
        std::fs::read(path).map_err(|e| crate::messages::could_not_read(path.display(), e))?;
    let demo = dem::open_demo_from_bytes_with_progress(&bytes, &mut |read, total| {
        progress(SplitProgress {
            fraction: READ_SHARE * read as f32 / total.max(1) as f32,
            stage: "reading",
            map: String::new(),
            part: 0,
            parts: 0,
            index: None,
            // How far through the read itself.
            map_fraction: read as f32 / total.max(1) as f32,
            done: 0,
            file: None,
            error: None,
        })
    })
    .map_err(|e| read_error(&bytes, e))?;
    let segs = found_segments(&demo)?;
    let mut keep: Vec<usize> = match keep {
        Keep::These(k) => k.to_vec(),
        Keep::AtLeast(min) => keep_at_least(&segs, min),
    };
    // A map asked for twice is written once.
    let mut seen = std::collections::HashSet::new();
    keep.retain(|i| seen.insert(*i));
    let dir = path
        .parent()
        .ok_or_else(crate::messages::demo_split::demo_has_no_folder)?;
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut dirs = vec![dir.join("maps")];
    dirs.extend(map_dirs.iter().cloned());
    let find_bsp = |map: &str| {
        dirs.iter().find_map(|d| {
            let bytes = std::fs::read(d.join(format!("{map}.bsp"))).ok()?;
            crate::maps::bsp::map_checksum(&bytes).ok()
        })
    };
    let map_names: Vec<&str> = segs.iter().map(|s| s.map.as_str()).collect();
    let map_name = |i: usize| map_names.get(i).map_or_else(String::new, |m| m.to_string());

    let reporter = std::sync::Mutex::new(Reporter {
        progress,
        fractions: vec![0.0; keep.len()],
        done: 0,
    });
    let report = |k: usize, i: usize, stage, fraction, outcome: Option<&MapOutcome>| {
        lock_recover::lock_or_recover(&reporter).map(k, i, &map_name(i), stage, fraction, outcome);
    };
    for (k, &i) in keep.iter().enumerate() {
        report(k, i, "waiting", 0.0, None);
    }

    /// A map on its way: settled on this thread, or written and to be checked.
    enum Job<'a> {
        Settled(usize, usize, MapOutcome),
        Check(usize, CutMap<'a>),
    }
    let jobs = keep.iter().enumerate().map(|(k, &i)| {
        if cancel() {
            return Job::Settled(k, i, MapOutcome::Cancelled);
        }
        let Some(seg) = segs.get(i) else {
            return Job::Settled(
                k,
                i,
                MapOutcome::Failed(crate::messages::demo_split::demo_has_no_map(i + 1)),
            );
        };
        report(k, i, "writing", 0.0, None);
        let Some(part) = extract(&demo, i, &find_bsp) else {
            return Job::Settled(
                k,
                i,
                MapOutcome::Failed(crate::messages::demo_split::map_could_not_be_cut_out(
                    i + 1,
                    &seg.map,
                )),
            );
        };
        match part.write_to_bytes_reusing_source_cancellable(&bytes, cancel) {
            Ok(Some(bytes)) => Job::Check(
                k,
                CutMap {
                    index: i,
                    map: &seg.map,
                    bytes,
                    dir,
                    name: split_name_at(&stem, &map_names, i),
                },
            ),
            Ok(None) => Job::Settled(k, i, MapOutcome::Cancelled),
            Err(e) => Job::Settled(
                k,
                i,
                MapOutcome::Failed(crate::messages::split_part_not_written(i + 1, &seg.map, e)),
            ),
        }
    });
    let work = |job: Job| -> (usize, MapOutcome) {
        let (k, i, outcome) = match job {
            Job::Settled(k, i, outcome) => (k, i, outcome),
            Job::Check(k, cut) => {
                let checked = |fraction| report(k, cut.index, "checking", fraction, None);
                (k, cut.index, check_and_save(&cut, &checked, cancel))
            }
        };
        let stage = match &outcome {
            MapOutcome::Written(_) => "finished",
            MapOutcome::Failed(_) => "failed",
            MapOutcome::Cancelled => "cancelled",
        };
        report(k, i, stage, 1.0, Some(&outcome));
        (i, outcome)
    };
    let limits = Limits {
        jobs: std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(MAX_CHECKS_AT_ONCE),
        bytes: MAX_CHECKED_BYTES_AT_ONCE,
    };
    let bytes_of = |job: &Job| match job {
        Job::Settled(..) => 0,
        Job::Check(_, cut) => cut.bytes.len(),
    };

    let mut out = SplitReport::default();
    for (i, outcome) in run_bounded(limits, jobs, &bytes_of, &work) {
        match outcome {
            MapOutcome::Written(w) => out.written.push(w),
            MapOutcome::Failed(error) => out.failed.push(MapFailure {
                index: i,
                map: map_name(i),
                error,
            }),
            MapOutcome::Cancelled => out.cancelled = true,
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "demo_split_run_tests.rs"]
mod tests;
