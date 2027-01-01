//! The automatic half of #644: "After a clip is finished" (Configuration >
//! Render Output) keeps a take, sends it to the Recycle Bin, or deletes it for
//! good, and "Only when space is needed" holds the permanent delete back until
//! a capture or finish job is short of room.
//!
//! Two moments act on it:
//!
//! - **A render batch ends** (`render_manager`'s scheduler, after its own
//!   `render_batch_finished`): each take that had a job finish in that run,
//!   with every one of its jobs Finished, goes. After the batch's end rather
//!   than as each job finishes, so the Render tab's summary and the finish
//!   step (#440) have counted the rows before they leave the list, and a Reset
//!   can't aim at a folder that's gone.
//! - **A capture or finish job is about to start** (`capture_manager`,
//!   `start_queued_render`): with "Only when space is needed", the oldest
//!   finished takes are deleted until the job fits, any whose delete failed
//!   in the last minute planned after the rest, and tried first when the plan
//!   still needs it, so failing again costs none of the others (#1988).
//!   A capture or render batch's start checks its room only once, so there a
//!   pass in which a take its plan didn't put last failed to delete, or one
//!   it chose stays after all, is followed by one more, straight away, which
//!   plans the one last and the other not at all ([`make_room_at_batch_start`]); a capture batch already running asks
//!   again by itself at its next look.
//!
//! Which takes may go is `native::hlcr::take_cleanup`'s (a verified render of
//! every stream, its clip file still there, nothing queued or rendering), and
//! the delete itself is `take_delete`'s, with the Delete Take button's safety
//! check. Every take that goes is written to the activity log with its size,
//! where it went, and why.

use crate::render_manager::RenderManager;
use crate::settings_manager::SettingsManager;
use crate::take_delete_manager::{DeletedTake, capture_dirs, send_takes_deleted, session_in_use};
use crate::take_delete_turn::{ROOM_DELETES, delete_in_turn};
use crate::take_leaving::leave_then;
use crate::take_readers::{STOP_WAIT, TakeReaders};
use lock_recover::{lock_or_recover, read_or_recover, write_or_recover};
use native::hlcr::capture_room::FREEING_BYTES;
use native::hlcr::render_locate::own_video_in_place;
use native::hlcr::take_cleanup::{
    AfterFinish, CleanupPolicy, FAILED_TRIED_LAST_FOR, FailedDeletes, KeptAfterFinish, RoomPlan,
    RoomStep, SpaceNeed, TakesAside, folder_key, format_gb, kept_after_finish, plan_room,
    volume_of,
};
use native::hlcr::take_delete::{
    TakeDeletion, Tidied, delete_take_permanently, plan_take_deletion, recycle_take,
    remove_emptied_session,
};
use native::log_markdown;
use native::sys::cloud_file::CloudCheck;
use native::sys::file_presence::{FilePresence, FolderLook};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The setting as saved.
fn policy(settings: &SettingsManager) -> CleanupPolicy {
    let s = lock_or_recover(&settings.inner);
    CleanupPolicy {
        after_finish: AfterFinish::from_setting(&s.take_after_finish),
        only_when_space_needed: s.take_delete_only_when_space_needed,
    }
}

/// Whether a job about to start should make room first. Checked before the
/// job's need is worked out, which costs a little.
pub(crate) fn makes_room(app: &AppHandle) -> bool {
    policy(&app.state::<SettingsManager>()).makes_room()
}

/// The job room is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoomFor {
    Capture,
    Finish,
}

/// Why a take went: the log line's reason and the toast's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Finished,
    Room(RoomFor),
}

impl Why {
    fn id(self) -> &'static str {
        match self {
            Why::Finished => "finished",
            Why::Room(RoomFor::Capture) => "capture",
            Why::Room(RoomFor::Finish) => "finish",
        }
    }

    fn because(self) -> &'static str {
        match self {
            Why::Finished => "its clip finished",
            Why::Room(RoomFor::Capture) => "space needed for a capture",
            Why::Room(RoomFor::Finish) => "space needed to finish clips",
        }
    }

    fn job(self) -> &'static str {
        match self {
            Why::Room(RoomFor::Capture) => "a capture",
            _ => "finishing clips",
        }
    }
}

/// The activity-log line for a take that went.
fn removed_line(take_folder: &Path, size_bytes: u64, method: AfterFinish, why: Why) -> String {
    let size = format_gb(size_bytes);
    match method {
        AfterFinish::Recycle => crate::messages::take_cleanup::take_cleanup_recycled(
            take_folder.display(),
            &size,
            why.because(),
        ),
        _ => crate::messages::take_cleanup::take_cleanup_deleted(
            take_folder.display(),
            &size,
            why.because(),
        ),
    }
}

/// Whether a take's jobs say its clip is done: listed, and every job (two for
/// a HUD pair) Finished. A failed, cancelled, queued or rendering half keeps
/// the take.
pub(crate) fn all_jobs_finished(statuses: &[String]) -> bool {
    !statuses.is_empty() && statuses.iter().all(|s| s == "Finished")
}

#[derive(Serialize, Debug, Clone, PartialEq)]
struct Removed {
    take_folder: String,
    take_key: String,
    size_bytes: u64,
    /// The whole block folder went (`TakeDeletion::removes_block`), for
    /// `takes_deleted` only (#2272).
    #[serde(skip)]
    removes_block: bool,
}

impl Removed {
    fn to_deleted_take(&self) -> DeletedTake {
        DeletedTake::new(&self.take_folder, &self.take_key, true, self.removes_block)
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
struct Failure {
    take_folder: String,
    error: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
struct Short {
    needed_bytes: u64,
    available_bytes: u64,
    moved_takes: usize,
}

/// `take_cleanup_done`: what went, what couldn't, or why nothing did.
#[derive(Serialize, Debug, Clone)]
struct Done {
    reason: &'static str,
    method: &'static str,
    deleted: Vec<Removed>,
    failed: Vec<Failure>,
    short: Option<Short>,
    /// Counted for the activity log only (#1527).
    #[serde(skip)]
    tidied: Tidied,
}

impl Done {
    fn new(why: Why, method: AfterFinish) -> Self {
        Self {
            reason: why.id(),
            method: if method == AfterFinish::Recycle {
                "recycle"
            } else {
                "delete"
            },
            deleted: Vec::new(),
            failed: Vec::new(),
            short: None,
            tidied: Tidied::default(),
        }
    }

    /// Logs and lists one take's outcome. `in_use`: whether a capture batch
    /// may still write into its emptied session folder, which then stays.
    fn record(
        &mut self,
        why: Why,
        method: AfterFinish,
        take_folder: &Path,
        outcome: Result<TakeDeletion, String>,
        in_use: impl FnOnce(&Path) -> bool,
    ) {
        match outcome {
            Ok(plan) => {
                if remove_emptied_session(&plan, in_use) {
                    self.tidied.sessions_removed += 1;
                }
                log_markdown(&removed_line(
                    &plan.take_folder,
                    plan.size_bytes,
                    method,
                    why,
                ));
                self.tidied.add(&plan);
                self.deleted.push(Removed {
                    take_folder: plan.take_folder.to_string_lossy().into_owned(),
                    take_key: plan.take_key,
                    size_bytes: plan.size_bytes,
                    removes_block: plan.removes_block,
                });
            }
            Err(error) => {
                log_markdown(&crate::messages::take_cleanup::take_cleanup_failed(&error));
                self.failed.push(Failure {
                    take_folder: take_folder.to_string_lossy().into_owned(),
                    error,
                });
            }
        }
    }

    /// One line of counts for the whole run, when any block folder went.
    fn log_tidied(&self) {
        if self.tidied.folders_removed > 0 {
            log_markdown(&crate::messages::take_cleanup::take_cleanup_folders_tidied(
                self.tidied.folders_removed,
                self.tidied.sessions_removed,
                self.tidied.records_kept,
            ));
        }
    }

    fn emit(self, app: &AppHandle) {
        let _ = app.emit("take_cleanup_done", self);
    }

    /// `takes_deleted` for the takes that went, quiet runs included (#2272).
    /// Cleanup deletes only takes whose every render finished, so each one
    /// is rendered.
    fn send_deleted(&self, app: &AppHandle) {
        send_takes_deleted(
            app,
            self.deleted.iter().map(Removed::to_deleted_take).collect(),
        );
    }
}

/// `take_cleanup_progress` events: which step, and takes done of total. At
/// most one every ~33 ms, plus the first and the last of each step.
struct Progress {
    app: AppHandle,
    reason: &'static str,
    step: &'static str,
    last: Option<Instant>,
}

impl Progress {
    fn new(app: AppHandle, why: Why) -> Self {
        Self {
            app,
            reason: why.id(),
            step: "",
            last: None,
        }
    }

    /// Emits when due and says whether it did, so a caller's own status line
    /// keeps the same pace.
    fn report(&mut self, step: &'static str, done: usize, total: usize) -> bool {
        let due = step != self.step
            || done == 0
            || done >= total
            || self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(33));
        if !due {
            return false;
        }
        self.step = step;
        self.last = Some(Instant::now());
        let _ = self.app.emit(
            "take_cleanup_progress",
            serde_json::json!({ "step": step, "done": done, "total": total, "reason": self.reason }),
        );
        true
    }

    /// A progress line has gone out, so the bar is up until a
    /// `take_cleanup_done` takes it down.
    fn shown(&self) -> bool {
        self.last.is_some()
    }
}

/// Why a take's rows keep it: one queued or rendering. Delete Take's own
/// check lets a queued row go with the rest, which is right for a click but
/// not here: a row queued again (Retry) after this cleanup looked is the
/// user asking for that take, so it stays.
pub(crate) fn busy_refusal(take_folder: &str, statuses: &[&str]) -> Option<String> {
    statuses
        .iter()
        .any(|s| *s == "Queued" || *s == "Rendering")
        .then(|| crate::messages::take_is_queued_or_rendering(take_folder))
}

/// The takes being deleted now or next (`folder_key`s), from before their
/// rows leave the Render tab until their delete returns. Render While Capturing
/// counts their space as coming back: with no rows left they otherwise look
/// like takes no render will ever delete, and a held batch could stop just
/// as they went (#1438).
static DELETING: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// A take on [`DELETING`] while this lives, so every way out of a delete
/// (refused, failed, done) takes it off again.
struct Deleting(String);

impl Deleting {
    fn start(take_folder: &Path) -> Self {
        let key = folder_key(&take_folder.to_string_lossy());
        write_or_recover(&DELETING).push(key.clone());
        Deleting(key)
    }
}

impl Drop for Deleting {
    fn drop(&mut self) {
        let mut list = write_or_recover(&DELETING);
        if let Some(i) = list.iter().position(|k| *k == self.0) {
            list.swap_remove(i);
        }
    }
}

/// `takes`, each on [`DELETING`] until its own turn is over. All at once: a
/// take behind a few slow deletes waits longer than a finished one counts on
/// being deleted (`FINISHED_GRACE`), and a capture would send its next clip to
/// another drive just before the space came back (#1489).
fn all_deleting(takes: Vec<String>) -> Vec<(Deleting, String)> {
    takes
        .into_iter()
        .map(|take| (Deleting::start(Path::new(&take)), take))
        .collect()
}

/// Whether a take in `folder` (a capture block's folder, or the take's own)
/// is being deleted now.
pub(crate) fn deleting_under(folder: &Path) -> bool {
    let key = folder_key(&folder.to_string_lossy());
    let inside = format!("{key}\\");
    read_or_recover(&DELETING)
        .iter()
        .any(|k| *k == key || k.starts_with(&inside))
}

/// Takes the rows of a take out of the Render tab before its folder goes, so a
/// Reset can't start a render of a folder that's gone. `remove_idle_take_rows`
/// re-checks under the job lock that none is queued or rendering. A take
/// that isn't listed has nothing to remove.
fn take_out_of_list(
    app: &AppHandle,
    render: &RenderManager,
    take_folder: &Path,
) -> Result<(), String> {
    let key = folder_key(&take_folder.to_string_lossy());
    match render.listed_take_folder(&key) {
        Some(listed) => render.remove_idle_take_rows(app, &listed),
        None => Ok(()),
    }
}

/// Stops the Render tab's pictures and checks passes reading or writing in
/// `take_folder`, and waits for them, so the delete isn't refused with "being
/// used by another process" (#1438, #2013). Called for every take, right
/// after its rows leave the list.
fn stop_take_readers(app: &AppHandle, take_folder: &Path) {
    app.state::<TakeReaders>()
        .stop_in(take_folder, STOP_WAIT)
        .log(
            |passes| {
                crate::messages::take_cleanup::take_cleanup_stopped_readers(
                    take_folder.display(),
                    passes,
                )
            },
            |passes| {
                crate::messages::take_cleanup::take_cleanup_readers_still_reading(
                    take_folder.display(),
                    passes,
                    STOP_WAIT.as_secs(),
                )
            },
        );
}

/// Whether clean-up may delete the take at `take_folder` now, asked right
/// before it goes (`kept_after_finish`). Logs why one stays.
fn still_finished(take_folder: &Path, cloud: &mut CloudCheck) -> bool {
    use crate::messages::take_cleanup as msg;
    let folder = take_folder.display();
    let stays = match kept_after_finish(take_folder, |r| own_video_in_place(r, cloud)) {
        None => return true,
        Some(KeptAfterFinish::Unfinished) => msg::take_cleanup_stays_unfinished(folder),
        Some(KeptAfterFinish::Partial(partial)) => msg::take_cleanup_stays_partial(folder, partial),
        Some(KeptAfterFinish::StopsShort(short)) => {
            msg::take_cleanup_stays_stops_short(folder, short)
        }
        Some(KeptAfterFinish::MayStopShort) => msg::take_cleanup_stays_may_stop_short(folder),
        Some(KeptAfterFinish::HoldsOtherFile(file)) => {
            native::messages::take_delete::stays_for_a_file(folder, file.display())
        }
    };
    log_markdown(&stays);
    false
}

/// [`still_finished`] for a take [`make_room`] chose, which another clean-up may
/// have deleted meanwhile: then there is nothing left to keep, only its rows to
/// take out. One whose drive can't be reached is still there, and stays.
fn may_still_go(take_folder: &Path, cloud: &mut CloudCheck) -> bool {
    match FilePresence::new().look_at_folder(take_folder) {
        FolderLook::Gone => true,
        FolderLook::There => still_finished(take_folder, cloud),
        FolderLook::OutOfReach => {
            log_markdown(&crate::messages::take_cleanup::take_cleanup_stays(
                take_folder.display(),
                native::messages::take_delete::OUT_OF_REACH,
            ));
            false
        }
    }
}

/// After a render batch: the takes in `finished_takes` (each had a job finish
/// in that run) go, if the setting says so right after finish. Runs on a
/// blocking thread; returns at once.
pub(crate) fn after_render_batch(app: &AppHandle, finished_takes: Vec<String>) {
    remove_finished(app, finished_takes, true);
}

/// While a capture batch renders as it goes (#861): the takes whose clip just
/// finished go at once, if the setting says so right after finish, so the
/// batch gets the space back. Quiet, since a long batch would toast every
/// clip: the activity log has each one, and a failure still toasts.
pub(crate) fn after_takes_rendered(app: &AppHandle, takes: Vec<String>) {
    remove_finished(app, takes, false);
}

fn remove_finished(app: &AppHandle, finished_takes: Vec<String>, report: bool) {
    if finished_takes.is_empty() {
        return;
    }
    let Some(method) = policy(&app.state::<SettingsManager>()).on_finish() else {
        return;
    };
    let app = app.clone();
    let going = all_deleting(finished_takes);
    tokio::task::spawn_blocking(move || {
        let render = app.state::<RenderManager>();
        let dirs = capture_dirs(&app.state::<SettingsManager>());
        let why = Why::Finished;
        let mut progress = Progress::new(app.clone(), why);
        let mut done = Done::new(why, method);
        let step = if method == AfterFinish::Recycle {
            "recycling"
        } else {
            "deleting"
        };
        let total = going.len();
        let mut cloud = CloudCheck::new();
        for (i, (_deleting, folder)) in going.into_iter().enumerate() {
            if report {
                progress.report(step, i, total);
            }
            let path = Path::new(&folder);
            if !all_jobs_finished(&render.take_statuses(&folder)) {
                continue;
            }
            if crate::takes_recording::look(&app).may_be_writing(path) {
                log_markdown(
                    &crate::messages::take_cleanup::take_cleanup_stays_recording(path.display()),
                );
                continue;
            }
            if !still_finished(path, &mut cloud) {
                continue;
            }
            // The Delete Take check first, so a take that won't be deleted
            // (say, rendered from outside the Destinations folders) keeps its
            // rows.
            if let Err(e) = plan_take_deletion(path, &dirs) {
                log_markdown(&crate::messages::take_cleanup::take_cleanup_stays(
                    path.display(),
                    e,
                ));
                continue;
            }
            // Marked leaving only now, right before its rows go: a take still
            // waiting its turn keeps its rows, and a scan lists it (#2022).
            let _leaving = match leave_then([path], || take_out_of_list(&app, &render, path)) {
                Ok((marks, ())) => marks,
                Err(e) => {
                    log_markdown(&crate::messages::take_cleanup::take_cleanup_stays(
                        path.display(),
                        e,
                    ));
                    continue;
                }
            };
            stop_take_readers(&app, path);
            let outcome = match method {
                AfterFinish::Recycle => plan_take_deletion(path, &dirs)
                    .and_then(|plan| recycle_take(&plan).map(|()| plan)),
                _ => delete_take_permanently(path, &dirs),
            };
            done.record(why, method, path, outcome, |s| session_in_use(&app, s));
        }
        done.log_tidied();
        done.send_deleted(&app);
        if report {
            progress.report(step, total, total);
            // Sent even when nothing went, so the progress bar goes away.
            done.emit(&app);
        } else if !done.failed.is_empty() {
            done.deleted.clear();
            done.emit(&app);
        }
    });
}

/// Why no deletion makes room, as the "No takes were deleted" line says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shortfall {
    pub needed_bytes: u64,
    pub available_bytes: u64,
    pub moved_takes: usize,
}

impl Shortfall {
    /// Whether this is news after `last`, the shortfall said before: the
    /// first one, or figures that moved by [`FREEING_BYTES`] or a different
    /// count of takes kept because their clips moved (#1684).
    pub(crate) fn worth_saying_after(&self, last: Option<&Shortfall>) -> bool {
        last.is_none_or(|last| {
            self.needed_bytes.abs_diff(last.needed_bytes) >= FREEING_BYTES
                || self.available_bytes.abs_diff(last.available_bytes) >= FREEING_BYTES
                || self.moved_takes != last.moved_takes
        })
    }
}

/// Whether [`make_room`] logs and toasts a plan that can't make room. A held
/// capture asks again and again at one boundary, and says a shortfall only
/// when it is news (#1684).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShortReport {
    Report,
    /// Only when [`Shortfall::worth_saying_after`] the one given.
    UnlessSaid(Option<Shortfall>),
}

impl ShortReport {
    fn says(&self, fall: &Shortfall) -> bool {
        match self {
            Self::Report => true,
            Self::UnlessSaid(last) => fall.worth_saying_after(last.as_ref()),
        }
    }
}

/// The takes in the Destinations folders [`make_room`] may delete when a job
/// needs their room, oldest first. Walks those folders. Blocking.
pub(crate) fn deletable_takes(app: &AppHandle) -> Vec<PathBuf> {
    let dirs = capture_dirs(&app.state::<SettingsManager>());
    native::hlcr::take_cleanup::finished_takes(&dirs, &takes_in_use(app))
        .into_iter()
        .map(|take| take.take_folder)
        .collect()
}

/// What [`make_room`] would free by deleting the take at `folder`; `None`
/// when the delete's own check refuses it.
pub(crate) fn deletion_bytes(app: &AppHandle, folder: &Path) -> Option<u64> {
    plan_take_deletion(folder, &capture_dirs(&app.state::<SettingsManager>()))
        .ok()
        .map(|plan| plan.size_bytes)
}

/// What a [`make_room`] call came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MadeRoom {
    /// Nothing to do: the policy doesn't make room, the drives already had
    /// it, or their free space can't be read.
    Nothing,
    /// Takes were chosen and deleted (or the delete was cancelled midway).
    Deleted {
        /// The chosen takes that could not be deleted: room that didn't
        /// come. Not one queued to render again meanwhile.
        failed: Vec<PathBuf>,
        /// How many of `failed` were not among the takes this pass planned
        /// last ([`planned_last_next`]), so the next plan puts them last; one
        /// that was had been tried first, and the next plan is the same for it.
        newly_failed: usize,
        /// How many of the chosen takes stay after all, which isn't a failed
        /// delete: not finished any more, or queued again meanwhile. The next
        /// plan leaves them out, by the same rules.
        kept: usize,
    },
    /// No deletion makes room for all of the need, but the drives already have
    /// it for the need's smaller fallback.
    OnlyFallbackFits,
    /// No deletion makes room.
    Short(Shortfall),
}

/// What [`make_room`] sends when its plan deletes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EndReport {
    /// Nothing: no bar went up and nothing needs saying.
    Nothing,
    /// An empty `take_cleanup_done`: it only takes down the bar the plan's
    /// search put up (#1684). The render and batch-start callers' smaller
    /// fallback can end this way too.
    Empty,
    /// The "No takes were deleted" log line and its toast.
    Short,
}

/// What to send for a plan that deletes nothing: `short` when no deletion
/// makes room, `shown` when its search put the progress bar up, `say_short`
/// when a shortfall is to be said ([`ShortReport`]).
fn end_report(short: bool, shown: bool, say_short: bool) -> EndReport {
    if short && say_short {
        EndReport::Short
    } else if shown {
        EndReport::Empty
    } else {
        EndReport::Nothing
    }
}

/// The takes [`make_room`] failed to delete lately: its next plans try the
/// takes behind them first, so one with a file held open doesn't keep the
/// room the others would make from coming (#1988).
static FAILED_DELETES: Mutex<FailedDeletes> = Mutex::new(FailedDeletes::new());

/// Notes the takes [`make_room`] couldn't delete in `lately` (the static
/// [`FAILED_DELETES`]), and hands `say` each the first time it fails lately,
/// for the activity log.
fn note_failed_deletes(
    lately: &Mutex<FailedDeletes>,
    failed: &[PathBuf],
    mut say: impl FnMut(&Path),
) {
    let now = Instant::now();
    let mut lately = lock_or_recover(lately);
    for folder in failed {
        if lately.note(folder, now) {
            say(folder);
        }
    }
}

/// How many of the takes a [`make_room`] pass failed to delete were not in
/// `failed_lately`, the set it planned with: the ones its next plan puts last.
/// Counted against that set rather than the shared record at the pass's end:
/// another pass may have noted them meanwhile, or the minute of one tried
/// first may have run out (#1988 review 3, finding 13).
fn planned_last_next(failed: &[PathBuf], failed_lately: &HashSet<String>) -> usize {
    failed
        .iter()
        .filter(|f| !failed_lately.contains(&folder_key(&f.to_string_lossy())))
        .count()
}

/// The takes no clean-up may plan to delete, by `folder_key`: queued,
/// rendering or still being recorded. Blocking.
fn takes_in_use(app: &AppHandle) -> HashSet<String> {
    let mut busy = app.state::<RenderManager>().busy_take_keys();
    busy.extend(crate::takes_recording::look(app).watched_take_keys());
    busy
}

/// The takes [`make_room`]'s plan leaves out (`busy`) or puts last (those
/// `lately` holds, the static [`FAILED_DELETES`]).
fn takes_aside(busy: HashSet<String>, lately: &Mutex<FailedDeletes>) -> TakesAside {
    TakesAside {
        busy,
        failed_lately: lock_or_recover(lately).lately(Instant::now()),
    }
}

/// The order [`delete_chosen`] tries the plan's takes in: those in
/// `failed_lately` first, then the rest as planned. The plan holds one of them
/// only when the takes ahead of it on its drive can't make the room alone, so
/// trying it first means a repeat failure costs none of them (#1988 review).
fn deletion_order(chosen: &[TakeDeletion], failed_lately: &HashSet<String>) -> Vec<usize> {
    let tried_later =
        |i: &usize| !failed_lately.contains(&folder_key(&chosen[*i].take_folder.to_string_lossy()));
    let mut order: Vec<usize> = (0..chosen.len()).collect();
    // Stable: each half keeps the plan's order.
    order.sort_by_key(tried_later);
    order
}

/// The takes [`delete_chosen`] tried and left on the disk.
#[derive(Debug, Default, PartialEq, Eq)]
struct LeftThere {
    /// Could not be deleted.
    failed: Vec<PathBuf>,
    /// How many stay after all ([`MadeRoom::Deleted`]'s `kept`).
    kept: usize,
}

/// Deletes the takes [`make_room`] chose, in [`deletion_order`], each on
/// [`DELETING`] (room coming back) and leaving (`take_leaving`: a scan leaves
/// it out, #2022) from before its rows go until its delete returns; returns
/// the ones left there. A take in `failed_lately` that fails
/// again skips the rest of the plan on its drive, which can't make the room
/// without it; takes on other drives still go. `go_on(n)` is asked before the
/// `n`th take tried: false stops there. `still_finished` is asked right before
/// each one goes, as the plan can be minutes old: false keeps it, not as a
/// failure. `take_out` takes its rows out of the
/// Render tab: an `Err` keeps the take (queued again meanwhile), unmarked, so
/// an open scan still lists it. `delete` deletes it: false when it couldn't.
fn delete_chosen(
    chosen: &[TakeDeletion],
    failed_lately: &HashSet<String>,
    mut go_on: impl FnMut(usize) -> bool,
    mut still_finished: impl FnMut(&Path) -> bool,
    mut take_out: impl FnMut(&Path) -> Result<(), String>,
    mut delete: impl FnMut(&Path) -> bool,
) -> LeftThere {
    let mut left = LeftThere::default();
    let mut stuck_drives: HashSet<String> = HashSet::new();
    for (n, i) in deletion_order(chosen, failed_lately)
        .into_iter()
        .enumerate()
    {
        if !go_on(n) {
            break;
        }
        let folder = &chosen[i].take_folder;
        let drive = volume_of(folder);
        if stuck_drives.contains(&drive) {
            continue;
        }
        if !still_finished(folder) {
            left.kept += 1;
            continue;
        }
        let _deleting = Deleting::start(folder);
        let Ok((_leaving, ())) = leave_then([folder.as_path()], || take_out(folder)) else {
            left.kept += 1;
            continue;
        };
        if !delete(folder) {
            if failed_lately.contains(&folder_key(&folder.to_string_lossy())) {
                stuck_drives.insert(drive);
            }
            left.failed.push(folder.clone());
        }
    }
    left
}

/// Before a job: with "Only when space is needed", deletes the oldest finished
/// takes on the drive that needs them until every piece of `need` fits on a
/// drive of its own. Blocking.
///
/// `cancel` stops it between takes. `short_report` says whether a plan that
/// can't make room logs and toasts it. `on_step(line, done, total)` gets each
/// progress line as it is emitted, for a caller with its own status line (the
/// Capture footer). Returns what the plan came to.
pub(crate) fn make_room(
    app: &AppHandle,
    room_for: RoomFor,
    need: SpaceNeed,
    cancel: Option<&AtomicBool>,
    short_report: ShortReport,
    on_step: impl Fn(&str, usize, usize),
) -> MadeRoom {
    let settings = app.state::<SettingsManager>();
    if !policy(&settings).makes_room() {
        return MadeRoom::Nothing;
    }
    // The Destinations folders are the only place a take is ever deleted from.
    let dirs: Vec<PathBuf> = capture_dirs(&settings);
    if dirs.is_empty() || need.targets.is_empty() {
        return MadeRoom::Nothing;
    }
    let render = app.state::<RenderManager>();
    let aside = takes_aside(takes_in_use(app), &FAILED_DELETES);
    let why = Why::Room(room_for);
    let mut progress = Progress::new(app.clone(), why);

    // The Windows drive counts only above "Keep free on the Windows drive"
    // (#1430), as the capture and render routing that follow count it.
    let headroom = need.headroom_bytes;
    let plan = plan_room(
        &need,
        &dirs,
        &aside,
        |target| {
            native::sys::disk::get_available_bytes(target)
                .map(|free| native::sys::windows_drive::free_for(target, headroom, free))
        },
        |step| match step {
            RoomStep::Looking => {
                if progress.report("looking", 0, 0) {
                    on_step(crate::messages::MAKING_ROOM_LOOKING, 0, 0);
                }
            }
            RoomStep::Measuring { done, total } => {
                if progress.report("measuring", done, total) {
                    on_step(
                        &crate::messages::making_room_measuring(done, total),
                        done,
                        total,
                    );
                }
            }
        },
    );

    let mut done = Done::new(why, AfterFinish::Delete);
    let chosen = match plan {
        plan @ (RoomPlan::Enough | RoomPlan::OnlyFallbackFits) => {
            if end_report(false, progress.shown(), false) == EndReport::Empty {
                done.emit(app);
            }
            return if matches!(plan, RoomPlan::OnlyFallbackFits) {
                MadeRoom::OnlyFallbackFits
            } else {
                MadeRoom::Nothing
            };
        }
        RoomPlan::Unknown => {
            log_markdown(&crate::messages::take_cleanup::take_cleanup_room_unknown(
                why.job(),
            ));
            return MadeRoom::Nothing;
        }
        RoomPlan::Short {
            needed_bytes,
            available_bytes,
            moved_takes,
        } => {
            let fall = Shortfall {
                needed_bytes,
                available_bytes,
                moved_takes,
            };
            match end_report(true, progress.shown(), short_report.says(&fall)) {
                EndReport::Short => {
                    log_markdown(&crate::messages::take_cleanup::take_cleanup_room_short(
                        why.job(),
                        format_gb(needed_bytes),
                        format_gb(available_bytes),
                        crate::messages::take_cleanup::moved_takes_note(moved_takes),
                    ));
                    done.short = Some(Short {
                        needed_bytes,
                        available_bytes,
                        moved_takes,
                    });
                    done.emit(app);
                }
                EndReport::Empty => done.emit(app),
                EndReport::Nothing => {}
            }
            return MadeRoom::Short(fall);
        }
        RoomPlan::Delete(chosen) => chosen,
    };

    let total = chosen.len();
    let mut cloud = CloudCheck::new();
    let LeftThere { failed, kept } = delete_chosen(
        &chosen,
        &aside.failed_lately,
        |i| {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                log_markdown(&crate::messages::take_cleanup::take_cleanup_room_cancelled(
                    why.job(),
                    i,
                    total,
                ));
                return false;
            }
            if progress.report("deleting", i, total) {
                on_step(&crate::messages::making_room_deleting(i, total), i, total);
            }
            true
        },
        |folder| may_still_go(folder, &mut cloud),
        |folder| {
            let out = take_out_of_list(app, &render, folder);
            if let Err(e) = &out {
                log_markdown(&crate::messages::take_cleanup::take_cleanup_stays(
                    folder.display(),
                    e,
                ));
            }
            out
        },
        |folder| {
            delete_in_turn(&ROOM_DELETES, folder, cancel, || {
                stop_take_readers(app, folder);
                let outcome = delete_take_permanently(folder, &dirs);
                let deleted = outcome.is_ok();
                done.record(why, AfterFinish::Delete, folder, outcome, |s| {
                    session_in_use(app, s)
                });
                deleted
            })
        },
    );
    let newly_failed = planned_last_next(&failed, &aside.failed_lately);
    note_failed_deletes(&FAILED_DELETES, &failed, |folder| {
        log_markdown(&crate::messages::take_cleanup::take_cleanup_tried_last(
            folder.display(),
            FAILED_TRIED_LAST_FOR.as_secs(),
        ));
    });
    done.log_tidied();
    done.send_deleted(app);
    // The job's own space check runs next, within the free-space cache's 2 s,
    // and would still see the deleted takes' bytes as taken.
    native::sys::disk::forget_free_space();
    if progress.report("deleting", total, total) {
        on_step(
            &crate::messages::making_room_deleting(total, total),
            total,
            total,
        );
    }
    done.emit(app);
    MadeRoom::Deleted {
        failed,
        newly_failed,
        kept,
    }
}

/// What calls for one more [`make_room`] pass at a batch's start: how many
/// takes the pass failed to delete that its plan didn't put last
/// ([`planned_last_next`]), and how many it chose that stay after all. The next
/// plan puts the first last (#1988) and leaves the others out, so the takes
/// behind them may make the room they didn't. A take this pass planned last was
/// tried first, and with only such failures (or none) a second pass would plan
/// the same (#1988 review 2, finding 9).
fn planned_otherwise_next(made: &MadeRoom) -> (usize, usize) {
    match made {
        MadeRoom::Deleted {
            newly_failed, kept, ..
        } => (*newly_failed, *kept),
        MadeRoom::Nothing | MadeRoom::OnlyFallbackFits | MadeRoom::Short(_) => (0, 0),
    }
}

/// Runs `pass` (a [`make_room`]) once, and once more when its next plan would
/// be another one ([`planned_otherwise_next`]) and `cancelled` says the start
/// goes on, handing `say_again` how many takes failed and how many stay. Never
/// a third time: a second pass that still falls short is the start's to refuse.
/// Returns the last pass's outcome.
fn once_more_after_a_take_stayed(
    mut pass: impl FnMut() -> MadeRoom,
    cancelled: impl FnOnce() -> bool,
    say_again: impl FnOnce(usize, usize),
) -> MadeRoom {
    let first = pass();
    let (newly_failed, kept) = planned_otherwise_next(&first);
    if (newly_failed == 0 && kept == 0) || cancelled() {
        return first;
    }
    say_again(newly_failed, kept);
    pass()
}

/// [`make_room`] for a capture or render batch about to start (`room_for`).
/// The start makes room once, right before its first jobs take theirs, so a
/// take whose delete failed for the first time (a video player holding its
/// file) would refuse a capture's Start with "Not enough free space on any
/// capture drive", or fail a render batch's first jobs with "no export folder
/// with room", though the takes behind it make the room, and only starting
/// again found it (#1988 review). Here such a pass is followed at once by one
/// more, which plans that take last; so is one in which a chosen take stays
/// after all, which the next leaves out. An ordinary shortage, or a take that
/// had already failed lately and was tried first, is not asked again. `cancel`
/// stops it between takes and between the passes. Blocking.
pub(crate) fn make_room_at_batch_start(
    app: &AppHandle,
    room_for: RoomFor,
    need: &SpaceNeed,
    cancel: &AtomicBool,
    on_step: impl Fn(&str, usize, usize),
) -> MadeRoom {
    once_more_after_a_take_stayed(
        || {
            make_room(
                app,
                room_for,
                need.clone(),
                Some(cancel),
                ShortReport::Report,
                &on_step,
            )
        },
        || cancel.load(Ordering::Relaxed),
        |newly_failed, kept| {
            log_markdown(&crate::messages::take_cleanup::take_cleanup_room_again(
                Why::Room(room_for).job(),
                newly_failed,
                kept,
            ));
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take_leaving::{leaving, take_leaving};

    /// #1438: from just before its rows leave the list until its delete
    /// returns, a take reads as being deleted, from its block folder too.
    #[test]
    fn a_take_reads_as_deleting_only_while_its_delete_runs() {
        let block = std::env::temp_dir()
            .join("dod_test_deleting_1438")
            .join("clip_b0");
        let take = block.join("take0000");
        assert!(!deleting_under(&block));
        {
            let _deleting = Deleting::start(&take);
            assert!(deleting_under(&block));
            assert!(deleting_under(&take));
            assert!(!deleting_under(&block.with_file_name("clip_b1")));
        }
        assert!(!deleting_under(&block));
    }

    /// #2022: a take waiting its turn behind a cleanup delete (on `DELETING`
    /// through `all_deleting`) is not leaving, so a scan lists it, and a
    /// leaving take is not counted as room coming back.
    #[test]
    fn a_take_waiting_its_turn_is_not_leaving() {
        let take = PathBuf::from("dod_test_going_2022")
            .join("clip_b0")
            .join("take0000");
        let name = take.to_string_lossy().into_owned();
        let waiting = all_deleting(vec![name.clone()]);
        assert!(!take_leaving(&name), "waiting its turn: rows still there");
        assert!(deleting_under(&take));
        drop(waiting);
        {
            let _leaving = leaving(&take);
            assert!(take_leaving(&name));
            assert!(!deleting_under(&take), "leaving frees no room by itself");
        }
        assert!(!take_leaving(&name));
    }

    /// #1489: a take waiting its turn behind a slow delete reads as deleting
    /// from the start, and no longer once its own turn is over.
    #[test]
    fn takes_waiting_behind_a_delete_read_as_deleting_too() {
        let block = |n: &str| PathBuf::from("dod_test_waiting_1489").join(n);
        let (first, second) = (block("clip_b0"), block("clip_b1"));
        let take = |b: &Path| b.join("take0000").to_string_lossy().into_owned();
        let mut going = all_deleting(vec![take(&first), take(&second)]).into_iter();
        let deleting = going.next();
        assert!(deleting_under(&first) && deleting_under(&second));
        drop(deleting);
        assert!(!deleting_under(&first) && deleting_under(&second));
        drop(going);
        assert!(!deleting_under(&second));
    }

    fn chosen(names: &[&str]) -> Vec<TakeDeletion> {
        let folder = |name: &&str| PathBuf::from("dod_test_chosen_1489").join(name);
        chosen_at(names.iter().map(folder).collect())
    }

    fn chosen_at(folders: Vec<PathBuf>) -> Vec<TakeDeletion> {
        folders
            .into_iter()
            .map(|take_folder| TakeDeletion {
                take_folder,
                take_key: String::new(),
                recycle: vec![],
                size_bytes: 1,
                preview_bytes: 0,
                removes_block: false,
                record: None,
                session_folder: None,
            })
            .collect()
    }

    fn keys(takes: &[&TakeDeletion]) -> HashSet<String> {
        takes
            .iter()
            .map(|t| folder_key(&t.take_folder.to_string_lossy()))
            .collect()
    }

    /// #1988 review: a take whose delete failed lately is planned last but
    /// tried first, and failing again leaves the good takes on its drive,
    /// which can't make the room without it. A take on another drive still
    /// goes, as it may be for another piece.
    #[test]
    fn a_take_that_failed_lately_is_tried_first_and_failing_again_keeps_the_takes_on_its_drive() {
        let drive = PathBuf::from("dod_test_stuck_1988");
        let mut folders: Vec<PathBuf> = ["a", "b", "c", "stuck"]
            .iter()
            .map(|name| drive.join(name))
            .collect();
        folders.push(PathBuf::from(r"Q:\dod_test_stuck_1988\other"));
        let takes = chosen_at(folders);
        let failed_lately = keys(&[&takes[3]]);
        assert_eq!(deletion_order(&takes, &failed_lately), vec![3, 0, 1, 2, 4]);

        let mut tried = Vec::new();
        let LeftThere { failed, kept } = delete_chosen(
            &takes,
            &failed_lately,
            |_| true,
            |_| true,
            |_| Ok(()),
            |folder| {
                tried.push(folder.to_path_buf());
                !folder.ends_with("stuck")
            },
        );
        assert_eq!((failed, kept), (vec![takes[3].take_folder.clone()], 0));
        assert_eq!(
            tried,
            vec![takes[3].take_folder.clone(), takes[4].take_folder.clone()],
            "the stuck take first, then only the other drive's"
        );
    }

    /// #1988 review: a take that failed lately and now deletes lets the rest
    /// of the plan go, in the plan's order.
    #[test]
    fn a_take_that_failed_lately_and_now_deletes_lets_the_rest_go() {
        let takes = chosen(&["a", "b", "stuck"]);
        let failed_lately = keys(&[&takes[2]]);
        let mut tried = Vec::new();
        let LeftThere { failed, kept } = delete_chosen(
            &takes,
            &failed_lately,
            |_| true,
            |_| true,
            |_| Ok(()),
            |folder| {
                tried.push(folder.to_path_buf());
                true
            },
        );
        assert_eq!((failed, kept), (vec![], 0));
        let order: Vec<PathBuf> = [2, 0, 1]
            .iter()
            .map(|&i| takes[i].take_folder.clone())
            .collect();
        assert_eq!(tried, order);
    }

    /// #1988 review: what `make_room` failed to delete is noted, said once,
    /// and put last by the next plan's aside.
    #[test]
    fn a_failed_delete_is_noted_and_the_next_plan_puts_it_last() {
        let lately = Mutex::new(FailedDeletes::new());
        let take = PathBuf::from("E:/caps/s/b0/take0000");
        let mut said = Vec::new();
        for _ in 0..2 {
            note_failed_deletes(&lately, std::slice::from_ref(&take), |folder| {
                said.push(folder.to_path_buf());
            });
        }
        assert_eq!(said, vec![take], "said once while it keeps failing");
        let busy = HashSet::from(["busy".to_string()]);
        let aside = takes_aside(busy.clone(), &lately);
        assert_eq!(aside.busy, busy);
        assert_eq!(
            aside.failed_lately,
            HashSet::from([folder_key("E:/caps/s/b0/take0000")])
        );
    }

    /// #1988 review 3 (finding 13): a failed take counts as new only when the
    /// pass's own plan didn't have it aside, whatever the shared record says
    /// by the time the pass ends.
    #[test]
    fn a_failed_take_counts_as_new_only_when_its_plan_had_not_put_it_last() {
        let held = PathBuf::from("E:/caps/s/b0/take0000");
        let other = PathBuf::from("E:/caps/s/b0/take0001");
        let aside = HashSet::from([folder_key(&held.to_string_lossy())]);
        assert_eq!(planned_last_next(std::slice::from_ref(&held), &aside), 0);
        assert_eq!(planned_last_next(std::slice::from_ref(&other), &aside), 1);
        assert_eq!(planned_last_next(&[held, other], &aside), 1);
    }

    /// #1489: the room that didn't come is the takes whose delete failed. One
    /// queued to render again is kept, not failed, and never deleted.
    #[test]
    fn only_a_take_whose_delete_failed_is_reported_failed() {
        let takes = chosen(&["gone", "queued", "locked"]);
        let mut tried = Vec::new();
        let scan = crate::take_leaving::scan_window();
        let LeftThere { failed, kept } = delete_chosen(
            &takes,
            &HashSet::new(),
            |_| true,
            |_| true,
            |folder| {
                // Marked before its rows go (#2022, review 2 finding 11).
                assert!(take_leaving(&folder.to_string_lossy()));
                if folder.ends_with("queued") {
                    Err("queued again".to_string())
                } else {
                    Ok(())
                }
            },
            |folder| {
                assert!(deleting_under(folder));
                assert!(take_leaving(&folder.to_string_lossy()));
                tried.push(folder.to_path_buf());
                !folder.ends_with("locked")
            },
        );
        assert_eq!((failed, kept), (vec![takes[2].take_folder.clone()], 1));
        assert_eq!(
            tried,
            vec![takes[0].take_folder.clone(), takes[2].take_folder.clone()]
        );
        assert!(!deleting_under(&takes[2].take_folder));
        for take in &takes {
            assert!(!take_leaving(&take.take_folder.to_string_lossy()));
        }
        // #2022 (review 3, finding 18): a refused take-out kept its rows, so
        // an open scan still lists it; a failed delete's rows left, so that
        // scan leaves it out and the next one lists it.
        let name = |i: usize| takes[i].take_folder.to_string_lossy().into_owned();
        assert!(!scan.leaves_out(&name(1)));
        assert!(scan.leaves_out(&name(2)));
    }

    /// A cancel stops before the next take: the ones not tried aren't failed.
    #[test]
    fn a_cancel_stops_before_the_next_take() {
        let takes = chosen(&["a", "b", "c"]);
        let mut tried = 0;
        let LeftThere { failed, kept } = delete_chosen(
            &takes,
            &HashSet::new(),
            |i| i < 1,
            |_| true,
            |_| Ok(()),
            |_| {
                tried += 1;
                false
            },
        );
        assert_eq!((failed.len(), kept, tried), (1, 0, 1));
    }

    /// The plan can be minutes old when a take's turn comes: its video was
    /// deleted, or a render again failed. It stays, its rows too, and it isn't
    /// a failed delete; the takes behind it still go.
    #[test]
    fn a_take_that_is_not_finished_any_more_stays() {
        let takes = chosen(&["a", "video gone", "c"]);
        let (mut taken_out, mut tried) = (Vec::new(), Vec::new());
        let LeftThere { failed, kept } = delete_chosen(
            &takes,
            &HashSet::new(),
            |_| true,
            |folder| !folder.ends_with("video gone"),
            |folder| {
                taken_out.push(folder.to_path_buf());
                Ok(())
            },
            |folder| {
                tried.push(folder.to_path_buf());
                true
            },
        );
        let others = [&takes[0], &takes[2]].map(|take| take.take_folder.clone());
        assert_eq!(taken_out, others);
        assert_eq!(tried, others);
        assert_eq!((failed, kept), (vec![], 1));
    }

    /// A drive that drops out between the plan and the delete keeps the rows of
    /// its takes; one deleted meanwhile has only its rows left. The drive is a
    /// junction's target, so the test can take it away.
    #[test]
    fn a_chosen_take_out_of_reach_stays_and_a_deleted_one_loses_its_rows() {
        let dir = crate::test_support::Scratch::new("cleanup_drive_unplugged");
        let (drive, captures) = (dir.path().join("drive"), dir.path().join("captures"));
        let take = drive.join("session_1").join("b0").join("take0000");
        std::fs::create_dir_all(&take).unwrap();
        native::sys::junction::create(&captures, &drive).unwrap();
        let chosen = captures.join("session_1").join("b0").join("take0000");
        let may_go = || may_still_go(&chosen, &mut CloudCheck::new());

        std::fs::rename(&drive, dir.path().join("unplugged")).unwrap();
        assert!(!may_go(), "unplugged");
        std::fs::rename(dir.path().join("unplugged"), &drive).unwrap();
        std::fs::remove_dir_all(&take).unwrap();
        assert!(may_go(), "deleted");
    }

    /// Runs [`once_more_after_a_take_stayed`] over `passes` in turn, not
    /// cancelled unless `cancelled`: the outcome, how many passes ran and
    /// what the second pass's log line was handed: how many takes failed, how
    /// many stay.
    fn start_passes(
        passes: Vec<MadeRoom>,
        cancelled: bool,
    ) -> (MadeRoom, usize, Option<(usize, usize)>) {
        let mut passes = std::collections::VecDeque::from(passes);
        let mut ran = 0;
        let mut said = None;
        let made = once_more_after_a_take_stayed(
            || {
                ran += 1;
                passes.pop_front().expect("no more passes than planned")
            },
            || cancelled,
            |failed, kept| said = Some((failed, kept)),
        );
        (made, ran, said)
    }

    /// A pass that failed to delete the held take, `newly` when it hadn't
    /// failed lately before.
    fn failed_on_held(newly: bool) -> MadeRoom {
        MadeRoom::Deleted {
            failed: vec![PathBuf::from("dod_test_start_1988").join("take0000")],
            newly_failed: usize::from(newly),
            kept: 0,
        }
    }

    /// A pass that deleted every take it chose.
    fn made_room() -> MadeRoom {
        MadeRoom::Deleted {
            failed: vec![],
            newly_failed: 0,
            kept: 0,
        }
    }

    fn short() -> MadeRoom {
        MadeRoom::Short(Shortfall {
            needed_bytes: 2 << 30,
            available_bytes: 1 << 30,
            moved_takes: 0,
        })
    }

    /// #1988 review: at a batch's start, a pass whose held take failed to
    /// delete is followed by one more, and the Start goes on with what that
    /// one made: the takes behind it deleted, or the room already there.
    #[test]
    fn a_start_whose_delete_failed_asks_once_more_and_goes_on_with_its_room() {
        assert_eq!(
            start_passes(vec![failed_on_held(true), made_room()], false),
            (made_room(), 2, Some((1, 0)))
        );
        assert_eq!(
            start_passes(vec![failed_on_held(true), MadeRoom::Nothing], false),
            (MadeRoom::Nothing, 2, Some((1, 0)))
        );
        // The line counts only the takes the second plan puts last.
        let one_new_of_two = MadeRoom::Deleted {
            failed: vec![PathBuf::from("a"), PathBuf::from("b")],
            newly_failed: 1,
            kept: 0,
        };
        assert_eq!(
            start_passes(vec![one_new_of_two, made_room()], false),
            (made_room(), 2, Some((1, 0)))
        );
    }

    /// A chosen take that stays (its video deleted meanwhile) leaves the start
    /// as short of room as a failed delete does, and the next plan is without
    /// it. Still never a third pass.
    #[test]
    fn a_start_whose_chosen_take_stays_asks_once_more() {
        let one_stays = || MadeRoom::Deleted {
            failed: vec![],
            newly_failed: 0,
            kept: 1,
        };
        assert_eq!(
            start_passes(vec![one_stays(), made_room()], false),
            (made_room(), 2, Some((0, 1)))
        );
        assert_eq!(
            start_passes(vec![one_stays(), one_stays()], false),
            (one_stays(), 2, Some((0, 1)))
        );
        assert_eq!(
            start_passes(vec![one_stays()], true),
            (one_stays(), 1, None)
        );
    }

    /// #1988 review 2 (finding 9): a held take that had already failed lately
    /// was tried first, so the second pass would plan the same, try it again
    /// and say what isn't so; the start has its answer at once.
    #[test]
    fn a_start_whose_failures_had_all_failed_lately_is_not_asked_again() {
        assert_eq!(
            start_passes(vec![failed_on_held(false)], false),
            (failed_on_held(false), 1, None)
        );
    }

    /// #1988 review: an ordinary shortage, or a pass with no failed delete,
    /// is the start's answer at once; a second pass would plan the same.
    #[test]
    fn a_start_with_no_failed_delete_is_not_asked_again() {
        assert_eq!(start_passes(vec![short()], false), (short(), 1, None));
        assert_eq!(
            start_passes(vec![made_room()], false),
            (made_room(), 1, None)
        );
        assert_eq!(
            start_passes(vec![MadeRoom::Nothing], false),
            (MadeRoom::Nothing, 1, None)
        );
    }

    /// #1988 review: a second pass that still falls short, or fails again,
    /// is the last: the start refuses it, with no third pass.
    #[test]
    fn a_start_asked_again_that_still_falls_short_is_asked_no_more() {
        assert_eq!(
            start_passes(vec![failed_on_held(true), short()], false),
            (short(), 2, Some((1, 0)))
        );
        assert_eq!(
            start_passes(vec![failed_on_held(true), failed_on_held(true)], false),
            (failed_on_held(true), 2, Some((1, 0)))
        );
    }

    /// #1988 review: a cancel during the first pass ends it there; the
    /// start's own cancel check follows.
    #[test]
    fn a_cancelled_start_is_not_asked_again() {
        assert_eq!(
            start_passes(vec![failed_on_held(true)], true),
            (failed_on_held(true), 1, None)
        );
    }

    /// #1684: a plan that deletes nothing takes down only a bar its search
    /// put up, and a quiet caller's shortfall isn't said again.
    #[test]
    fn a_plan_that_deletes_nothing_sends_only_what_it_must() {
        assert_eq!(end_report(false, false, true), EndReport::Nothing);
        assert_eq!(end_report(false, true, true), EndReport::Empty);
        assert_eq!(end_report(true, true, true), EndReport::Short);
        assert_eq!(end_report(true, false, true), EndReport::Short);
        assert_eq!(end_report(true, true, false), EndReport::Empty);
        assert_eq!(end_report(true, false, false), EndReport::Nothing);
        assert_eq!(end_report(false, true, false), EndReport::Empty);
    }

    /// #1684 review: a shortfall is said again only when its figures change.
    #[test]
    fn a_shortfall_is_said_again_only_when_it_changed() {
        const GB: u64 = 1 << 30;
        let fall = Shortfall {
            needed_bytes: 2 * GB,
            available_bytes: GB,
            moved_takes: 3,
        };
        let report = ShortReport::UnlessSaid(Some(fall));
        assert!(ShortReport::Report.says(&fall));
        assert!(ShortReport::UnlessSaid(None).says(&fall));
        assert!(!report.says(&fall));
        // A few MB either way is the same shortfall.
        assert!(!report.says(&Shortfall {
            available_bytes: GB + (16 << 20),
            ..fall
        }));
        assert!(report.says(&Shortfall {
            needed_bytes: 4 * GB,
            ..fall
        }));
        assert!(report.says(&Shortfall {
            available_bytes: GB / 2,
            ..fall
        }));
        assert!(report.says(&Shortfall {
            moved_takes: 5,
            ..fall
        }));
    }

    #[test]
    fn a_take_goes_only_when_every_job_of_it_finished() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(all_jobs_finished(&s(&["Finished"])));
        assert!(all_jobs_finished(&s(&["Finished", "Finished"])));
        assert!(!all_jobs_finished(&s(&[])), "not listed");
        assert!(
            !all_jobs_finished(&s(&["Finished", "Error"])),
            "HUD half failed"
        );
        assert!(!all_jobs_finished(&s(&["Finished", "Cancelled"])));
        assert!(!all_jobs_finished(&s(&["Finished", "Queued"])));
        assert!(!all_jobs_finished(&s(&["Rendering"])));
    }

    #[test]
    fn a_queued_or_rendering_row_keeps_its_take() {
        assert!(busy_refusal("t", &["Finished"]).is_none());
        assert!(busy_refusal("t", &["Finished", "Error"]).is_none());
        assert!(busy_refusal("t", &[]).is_none(), "not listed");
        assert!(busy_refusal("t", &["Finished", "Queued"]).is_some());
        assert!(busy_refusal("t", &["Rendering"]).is_some());
    }

    #[test]
    fn the_log_line_says_which_take_how_much_where_and_why() {
        let take = PathBuf::from("D:")
            .join("cap")
            .join("s1")
            .join("b0")
            .join("take0000");
        let gib = 1_073_741_824 * 3 / 2;
        let line = removed_line(&take, gib, AfterFinish::Recycle, Why::Finished);
        assert!(line.contains(&take.display().to_string()), "{line}");
        assert!(line.contains("Recycle Bin"), "{line}");
        assert!(line.contains("1.5 GB"), "{line}");
        assert!(line.contains("its clip finished"), "{line}");
        let line = removed_line(&take, gib, AfterFinish::Delete, Why::Room(RoomFor::Capture));
        assert!(line.contains("for good"), "{line}");
        assert!(line.contains("space needed for a capture"), "{line}");
        let line = removed_line(&take, gib, AfterFinish::Delete, Why::Room(RoomFor::Finish));
        assert!(line.contains("space needed to finish clips"), "{line}");
    }

    /// #2272: cleanup deletes only finished takes, so the Last Batch panel
    /// hears each one as rendered.
    #[test]
    fn a_take_cleanup_deleted_is_sent_as_rendered() {
        let removed = Removed {
            take_folder: "D:/cap/s1/b0/take0000".to_string(),
            take_key: "b0".to_string(),
            size_bytes: 5,
            removes_block: true,
        };
        assert!(removed.to_deleted_take().rendered);
    }

    /// #2272: cleanup names the block only when the whole block went; one
    /// that keeps another take is still on disk.
    #[test]
    fn a_take_cleanup_deleted_names_its_block_only_when_the_block_went() {
        let removed = |removes_block| Removed {
            take_folder: "D:/cap/s1/b0/take0000".to_string(),
            take_key: "b0".to_string(),
            size_bytes: 5,
            removes_block,
        };
        assert_eq!(
            removed(true).to_deleted_take().block_folder.as_deref(),
            Some("D:/cap/s1/b0")
        );
        assert_eq!(removed(false).to_deleted_take().block_folder, None);
    }

    #[test]
    fn a_done_event_names_its_reason_and_method() {
        let done = Done::new(Why::Room(RoomFor::Capture), AfterFinish::Delete);
        assert_eq!((done.reason, done.method), ("capture", "delete"));
        let done = Done::new(Why::Finished, AfterFinish::Recycle);
        assert_eq!((done.reason, done.method), ("finished", "recycle"));
    }
}
