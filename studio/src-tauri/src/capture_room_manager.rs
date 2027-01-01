//! Render While Capturing (#861), the running half: follows a capture batch
//! clip by clip, hands each recorded take to the Render tab, and holds the
//! batch between two clips when the next one would not fit until renders
//! free the space (`native::hlcr::capture_room` decides; this measures and
//! acts).
//!
//! - **A clip starts recording** (`START_RECORD`): is there room for it to
//!   finish *and* for the clip after it? If not, the hook's batch is asked to
//!   hold at the next clip boundary (`ds_capture_batch hold`), and a watcher
//!   checks the drive every second until `may_resume` says go.
//! - **A clip stops recording** (`STOP_RECORD`): once its take stops growing
//!   it is sent to the frontend (`capture_clip_ready`), which queues its
//!   render; the Render tab runs up to "Renders at once" of them while the
//!   capture runs (one by default) and deletes each take as its clip finishes, per "After a clip is
//!   finished" (#644).
//! - **Held and it can never fit** (every pending take rendered and deleted
//!   would still leave it short, or nothing is rendering any more): the batch
//!   is cancelled at the boundary, with what was recorded kept, rather than
//!   filling the drive.
//! - **The next clip can't record to its drive** (it can never fit there,
//!   the batch holds for its room, or the drive can't be read) and each clip
//!   has a folder link of its own: it records to the capture drive with the
//!   most room instead, before it starts (#1489, `capture_room_route.rs`).
//!
//! Only a batch the hook DLL runs (one that seeks) can hold: a patched
//! batch still renders as it goes, but can't wait.

use crate::capture_manager::Records;
use crate::render_manager::RenderManager;
use crate::render_manager::TakeRender;
use crate::settings_manager::SettingsManager;
use crate::take_cleanup_manager::Shortfall;
use crate::wrong_size_takes::settled_wrong_size;
use lines::{
    drive_label, holding_lines, moved_lines, partial_on, room_look, stuck_reason, unplanned_reason,
};
use lock_recover::lock_or_recover;
use native::capture_engine::ClipSummary;
use native::hlcr::capture_room::{
    ClipSizeModel, OutputRatio, PendingTake, TakeRenderState, render_coming,
};
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy, format_gb, volume_of};
use native::log_markdown;
use native::patch::types::CaptureBlock;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use watch::{Asked, Check, HoldState, Look, OtherDrive, Stuck, WatchEnv, WatchStart};

#[path = "capture_room_lines.rs"]
mod lines;
#[path = "capture_room_watch.rs"]
mod watch;

#[path = "capture_room_kept.rs"]
mod kept;
#[path = "capture_room_check.rs"]
mod room_check;
#[path = "capture_room_start.rs"]
mod room_start;
#[path = "capture_room_route.rs"]
pub(crate) mod route;

/// How long a take may keep changing after `STOP_RECORD` before it is left
/// on disk: HLAE's FFmpeg closes the video a moment after the stop.
pub(crate) const SETTLE_LIMIT: Duration = Duration::from_secs(120);
/// How often a settling take is looked at (`settle` waits twice this).
const POLL: Duration = Duration::from_millis(500);
/// How often the hold watcher looks at a held batch's drive
/// (`WatchEnv::pause`): its status line and debounce clocks count in these.
const HOLD_POLL: Duration = Duration::from_secs(1);
/// A block folder holding less than this has no take left in it.
const GONE_BELOW_BYTES: u64 = 1024 * 1024;

/// One block of the batch, in manifest order.
#[derive(Debug, Clone)]
struct RoomBlock {
    folder: PathBuf,
    /// The drive it records to (`volume_of`), read once when the batch
    /// starts: asking Windows can wait on the drive, and the checks compare
    /// it with the state lock held (#1614).
    volume: String,
    /// What the planner routed this block to its drive by
    /// (`CaptureBlock::planned_bytes`), the figure the size model learns
    /// against and never goes above (#1497); `None` when the block was not
    /// planned (#1613).
    planned_bytes: Option<u64>,
    /// What its room is checked against ([`clip_figure`]).
    figure: ClipFigure,
    /// The ticks its `START_RECORD` and `STOP_RECORD` markers name.
    start_tick: i64,
    stop_tick: i64,
    /// What the frontend needs to mark the block's highlights Captured and
    /// name its clip (`capture_clip_ready`).
    take_key: String,
    source_streak_indices: Vec<usize>,
    /// The folder link its take is written through, which Studio may point
    /// at another capture drive before the clip starts (#1489); `None`: its
    /// drive is fixed.
    link: Option<PathBuf>,
    /// What the batch planned it to hold, which a take with no sound is
    /// held to when it settles (#2300).
    plan: Option<native::hlcr::take_plan::TakePlan>,
}

/// Which block a record marker naming `tick` belongs to: the first from
/// `cursor` on whose tick (`tick_of`) matches. A demo the hook's batch
/// skipped sends no markers for its blocks, so the next marker can belong to
/// a block further on; with no tick, or none matching, the one at `cursor`.
fn resolve_block(
    blocks: &[RoomBlock],
    cursor: usize,
    tick: Option<i64>,
    tick_of: impl Fn(&RoomBlock) -> i64,
) -> usize {
    tick.and_then(|t| {
        blocks
            .iter()
            .enumerate()
            .skip(cursor)
            .find(|(_, b)| tick_of(b) == t)
            .map(|(i, _)| i)
    })
    .unwrap_or(cursor)
}

#[derive(Debug, Default)]
struct State {
    sizes: ClipSizeModel,
    ratio: OutputRatio,
    /// Blocks recorded so far, with what they held once settled.
    recorded: Vec<(usize, u64)>,
    /// When each recorded block's take was handed to the Render tab, for
    /// whether its render is still coming (`render_coming`, #1438).
    handed_over: std::collections::HashMap<usize, Instant>,
    /// When each recorded block's renders were first seen all finished: a
    /// take still there long after was declined by take cleanup (#1438).
    finished_seen: std::collections::HashMap<usize, Instant>,
    /// The finished takes clean-up keeps until their room is needed, and
    /// the ones it couldn't delete (#1489).
    kept: kept::KeptTakes,
    /// Partial takes (#1105), with what they hold: kept for the user and
    /// never deleted from here, so a hold never counts on their space.
    partial: Vec<(usize, u64)>,
    /// Take folders OBS started recording late (#1109): partial takes too.
    started_late: Vec<PathBuf>,
    /// Take folders whose OBS stop failed and that were salvaged (#2066):
    /// partial takes too.
    salvaged: Vec<PathBuf>,
    /// Take folders with a game freeze in them (#2388): whole takes, rendered
    /// without their kill times.
    frozen: Vec<PathBuf>,
    /// The hook's summary of each clip so far (#1221): one that came up
    /// short is rendered without its kill times (#2067).
    reports: Vec<ClipSummary>,
    /// The block recording now, if any.
    recording: Option<usize>,
    /// The block a running watcher waits to have room for; `None`: no
    /// watcher runs.
    watching: Option<usize>,
    /// Blocks that started while a watcher waited for their room, oldest
    /// first, for the watcher to log each one (`take_slipped`): two clips
    /// can start between two of its looks (#1613).
    slipped: Vec<usize>,
    /// The game said it is holding.
    held: bool,
    /// Takes recorded but not yet settled: their size isn't learned yet, so
    /// no hold gives up while one is.
    settling: usize,
    /// The block the next `START_RECORD` / `STOP_RECORD` is looked for from.
    next_start: usize,
    next_stop: usize,
    /// The batch ended (`CaptureRoom::finish`): no hold starts after.
    finished: bool,
    /// The room-check worker runs (`room_start::run_checks`): one at a time,
    /// so two walks never share a drive (#1614).
    checking: bool,
    /// A clip started since the worker last took a boundary to check.
    check_wanted: bool,
    /// The batch's end is being handled: no clip changes drive after this
    /// (#1489), so nothing rewrites the manifest file once the end's outcome
    /// is going into it.
    routes_closed: bool,
    /// What is noted about each clip's drives (`route::RouteNote`): the
    /// lines said once, a clip that can never fit its own drive, and the
    /// drives that failed for it, never tried again.
    route_notes: std::collections::HashSet<(usize, route::RouteNote)>,
}

/// Whether a room check that wants a hold may start one ([`State::begin_hold`]).
#[derive(Debug, Clone, PartialEq)]
enum HoldStart {
    /// The hold is on for block `at`'s room. `slipped`: the blocks that
    /// started while the check measured, oldest first; when there are any,
    /// `at` is the boundary after the newest of them.
    Begun { at: usize, slipped: Vec<usize> },
    /// Clips started while the check measured (`slipped`), the last of them
    /// the batch's last clip: nothing is left to hold for.
    NothingLeft { slipped: Vec<usize> },
    /// The batch ended or was cancelled, or another hold is on.
    Over,
}

impl State {
    /// What the batch said of the take at `folder` before it settled: OBS
    /// started it late (#1109), and OBS's stop failed and it was salvaged
    /// (#2066).
    fn note_started_late(&mut self, folder: &Path) {
        self.started_late.push(folder.to_path_buf());
    }

    fn note_salvaged(&mut self, folder: &Path) {
        self.salvaged.push(folder.to_path_buf());
    }

    fn note_frozen(&mut self, folder: &Path) {
        self.frozen.push(folder.to_path_buf());
    }

    /// Whether the game froze while the take at `folder` recorded (#2388).
    fn froze_in(&self, folder: &Path) -> bool {
        self.frozen.iter().any(|f| f == folder)
    }

    fn heard(&self, folder: &Path) -> (bool, bool) {
        (
            self.started_late.iter().any(|f| f == folder),
            self.salvaged.iter().any(|f| f == folder),
        )
    }

    /// A `START_RECORD` naming `tick`: the block that started, when the
    /// caller is to start the room-check worker; `None` when the batch can't
    /// hold, a watcher runs, or the worker already runs (it checks the
    /// newest boundary next, and notes this clip as one that started while it
    /// measured).
    ///
    /// A clip can start while a watcher runs: the game passed the boundary
    /// before the hold reached it (the room check measures on its own thread
    /// and the hold goes out on the engine's next look after it). The block the
    /// watcher waited for is then recording, so its room no longer matters,
    /// and the hold lands at the boundary after this clip: the watcher moves
    /// to the block after it. Left waiting on the started block, it checked
    /// nothing for the next one, which then started unchecked (#1497).
    fn clip_started(
        &mut self,
        blocks: &[RoomBlock],
        tick: Option<i64>,
        can_hold: bool,
    ) -> Option<usize> {
        let index = resolve_block(blocks, self.next_start, tick, |b| b.start_tick);
        self.next_start = index + 1;
        self.recording = Some(index);
        match self.watching {
            Some(waiting_for) => {
                if index >= waiting_for {
                    self.watching = Some(index + 1);
                    self.slipped.push(index);
                }
                None
            }
            None if can_hold => {
                self.check_wanted = true;
                if self.checking {
                    self.slipped.push(index);
                    return None;
                }
                self.checking = true;
                Some(index)
            }
            None => None,
        }
    }

    /// The boundary the room-check worker measures next: the one after the
    /// newest clip that started, so clips that start faster than a walk
    /// lasts are checked once, not once each (#1614). `None` ends the worker:
    /// nothing new started, a hold is on, or the batch ended or was
    /// cancelled.
    fn next_check(&mut self, cancel: &AtomicBool) -> Option<usize> {
        let wanted = self.check_wanted
            && self.watching.is_none()
            && !self.finished
            && !cancel.load(Ordering::Relaxed);
        self.check_wanted = false;
        if !wanted {
            self.checking = false;
            return None;
        }
        // The clips that started before this boundary are past it: the
        // check covers what comes after them.
        self.slipped.clear();
        Some(self.next_start)
    }

    /// A hold starts waiting for block `next`'s room.
    fn start_watch(&mut self, next: usize) {
        self.watching = Some(next);
        self.slipped.clear();
        self.kept.start_hold();
    }

    /// The blocks that started during the watch since the last call.
    fn take_slipped(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.slipped)
    }

    /// The Render tab's room volume is this batch's to change: it hasn't
    /// ended. A watcher still asleep when its batch ends wakes up to a room
    /// volume a newer batch may own.
    fn room_volume_is_ours(&self) -> bool {
        !self.finished
    }

    /// A finished watch's hold line may be cleared: no newer hold has
    /// started since, whose "holding" line it would blank (#1613).
    fn hold_line_is_stale(&self) -> bool {
        self.watching.is_none()
    }

    /// The watcher waiting for block `next` stops, unless a clip started
    /// meanwhile and moved it on ([`State::clip_started`]): then it goes on
    /// watching, and this returns false. Called with the state lock held
    /// around the hold's release, so a `START_RECORD` either moves the watch
    /// before it ends or comes after and is checked by `clip_started` itself.
    fn end_watch(&mut self, next: usize) -> bool {
        if self.watching != Some(next) {
            return false;
        }
        self.watching = None;
        true
    }

    /// A room check for the boundary before block `next` (of a batch of
    /// `block_count`) wants a hold there. It measured with the state
    /// unlocked (#1614), so the batch may have moved on meanwhile: clips that
    /// started since are past `next`, and the hold goes to the boundary the
    /// batch is at now, where the watcher's first look measures it (and lets
    /// the batch go at once if it has room). Dropping the hold instead let a
    /// walk slower than a clip skip every hold for good. No hold starts once
    /// the batch ended or was cancelled, or while another is on.
    fn begin_hold(&mut self, next: usize, block_count: usize, cancel: &AtomicBool) -> HoldStart {
        if self.finished || cancel.load(Ordering::Relaxed) || self.watching.is_some() {
            return HoldStart::Over;
        }
        let at = self.next_start.max(next);
        let slipped = std::mem::take(&mut self.slipped);
        // The hold (or the end of the batch) covers every clip started so far.
        self.check_wanted = false;
        if at >= block_count {
            return HoldStart::NothingLeft { slipped };
        }
        self.start_watch(at);
        HoldStart::Begun { at, slipped }
    }

    /// Block `index`'s take settled holding `settled` bytes (`None`: it
    /// didn't). A whole take is a pending one a render will free, and teaches
    /// the size model when the planner priced it; a partial one is never
    /// rendered or deleted from here, so it stays out of both and a hold
    /// never waits for its space.
    fn take_settled(
        &mut self,
        index: usize,
        planned_bytes: Option<u64>,
        settled: Option<u64>,
        partial: bool,
    ) {
        self.settling = self.settling.saturating_sub(1);
        if self.recording == Some(index) {
            self.recording = None;
        }
        match settled {
            Some(bytes) if partial => self.partial.push((index, bytes)),
            Some(bytes) => {
                // An unplanned take has nothing to learn a share against.
                if let Some(planned) = planned_bytes {
                    self.sizes.learn(bytes, planned);
                }
                self.recorded.push((index, bytes));
                self.handed_over.insert(index, Instant::now());
            }
            None => {}
        }
    }
}

/// What one look found about a recorded take on the drive a hold waits on.
struct TakeFacts<'a> {
    /// What the take holds on disk now.
    raw_bytes: u64,
    /// Its rows in the Render tab.
    renders: &'a [TakeRender],
    /// The drive (`volume_of`) the hold waits on.
    volume: &'a str,
    /// An export folder is on that drive.
    exports_here: bool,
    /// "After a clip is finished" deletes takes for good.
    deletes: bool,
    since_handover: Option<Duration>,
    since_finished: Option<Duration>,
    /// Take cleanup is deleting it now.
    deleting: bool,
}

/// What the take frees once rendered, as `capture_room::decide` counts it.
fn pending_take(take: &TakeFacts) -> PendingTake {
    let renders = take.renders;
    let statuses: Vec<&str> = renders.iter().map(|r| r.status.as_str()).collect();
    let finished: Vec<_> = renders.iter().filter(|r| r.status == "Finished").collect();
    let output_bytes = (!renders.is_empty() && finished.len() == renders.len())
        .then(|| finished.iter().filter_map(|r| r.output_size_bytes).sum());
    let output_on_same_drive = if finished.is_empty() {
        take.exports_here
    } else {
        finished
            .iter()
            .any(|r| volume_of(Path::new(&r.output_path)) == take.volume)
    };
    PendingTake {
        raw_bytes: take.raw_bytes,
        output_bytes,
        output_on_same_drive,
        deleted_after_render: take.deletes,
        render_coming: render_coming(&TakeRenderState {
            statuses: &statuses,
            since_handover: take.since_handover,
            since_finished: take.since_finished,
            deleting: take.deleting,
        }),
    }
}

/// What a take's videos hold, for the clip bytes a take's bytes come to
/// (`OutputRatio`). `None` until all its renders have finished, and for one
/// whose video stops before the take does: it is too small for the whole take,
/// and later clips would be given too little room.
fn whole_video_bytes(renders: &[TakeRender]) -> Option<u64> {
    let is_whole = |r: &TakeRender| r.status == "Finished" && !r.video_stops_short;
    (!renders.is_empty() && renders.iter().all(is_whole))
        .then(|| renders.iter().filter_map(|r| r.output_size_bytes).sum())
}

/// What a running batch's Render While Capturing needs; one per batch.
pub(crate) struct CaptureRoom {
    app: AppHandle,
    session_id: String,
    capture_fps: i32,
    capture_mode: String,
    /// The batch's blocks as each clip's drive stands now: a clip sent to
    /// another drive before it started (#1489) has its new folder here.
    /// Swapped whole under the state lock (`route`), read as a snapshot.
    blocks: RwLock<Arc<Vec<RoomBlock>>>,
    /// The capture drives a clip can be sent to (#1489), one per volume.
    drives: Vec<route::CaptureDrive>,
    /// The batch's session folder in each capture folder, removed as it
    /// ends when empty (`route::remove_unused_session_folders`).
    session_folders: Vec<PathBuf>,
    /// The batch's manifest (`CaptureManager::last_manifest`): a clip's new
    /// folder goes in, and into its file, so take verification and a
    /// catch-up after a restart look for the take where it is (#1489).
    manifest: Arc<Mutex<Option<crate::capture_manager::CaptureManifest>>>,
    /// Held while a clip's drive changes, until its manifest file is
    /// written (`route::Router::moving`).
    moving: Mutex<()>,
    /// True asks the hook batch to hold (`capture_engine` sends it).
    pub hold: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    /// Why this batch stops, when it does: set before `cancel` goes up, so
    /// the end of the batch is not reported as the user's Cancel (#1685).
    stop_cause: Arc<native::capture_engine::StopCause>,
    /// The batch can hold at all (the hook runs it).
    can_hold: bool,
    state: Mutex<State>,
}

/// The block folders, each with the figure the planner routed it by: the
/// running batch checks room against the same bytes the plan counted on, not
/// a share of the batch total by record span, which counted a merged block's
/// shared footage twice and split the rest by demo ticks, so a 30 fps demo's
/// clips came out at about half their size and a 100 fps demo's over (#1497).
fn room_blocks(blocks: &[CaptureBlock]) -> Vec<RoomBlock> {
    let planned: Vec<(String, Option<u64>)> = blocks
        .iter()
        .map(|b| (volume_of(&b.take_folder), b.planned_bytes))
        .collect();
    blocks
        .iter()
        .zip(&planned)
        .map(|(b, (volume, planned_bytes))| RoomBlock {
            folder: b.take_folder.clone(),
            volume: volume.clone(),
            planned_bytes: *planned_bytes,
            figure: clip_figure(&planned, volume, *planned_bytes),
            start_tick: i64::from(b.record_start_tick),
            stop_tick: i64::from(b.record_stop_tick),
            take_key: b.take_key.clone(),
            source_streak_indices: b.source_streak_indices.clone(),
            link: b.route_link.clone(),
            plan: b.plan.clone(),
        })
        .collect()
}

/// What a block's room is checked against (#1613).
#[derive(Debug, Clone, Copy, PartialEq)]
enum ClipFigure {
    /// The planner's own figure for it.
    Planned(u64),
    /// Not planned: another block's planned figure ([`clip_figure`]).
    Borrowed(u64),
    /// Not planned, and no block of the batch is: only the drive's headroom
    /// (and what the clip recording still writes there) is checked.
    Unknown,
}

/// What a block on `volume` with `planned_bytes` is checked against, among
/// the batch's (volume, planned bytes) pairs (#1613). A block with no planned
/// figure borrows the largest one on its drive, else the batch's largest, so
/// an unplanned clip never starts unchecked and is never counted as needing
/// nothing, and the hold stays on a figure the plan placed somewhere rather
/// than a guess of its own (the guess was #1497's bug). Its own drive's
/// figure comes first: a larger clip routed to another drive could be one
/// this drive never had room for, and a hold on it could only give up.
fn clip_figure(
    planned: &[(String, Option<u64>)],
    volume: &str,
    planned_bytes: Option<u64>,
) -> ClipFigure {
    if let Some(bytes) = planned_bytes {
        return ClipFigure::Planned(bytes);
    }
    let on_drive = planned.iter().filter(|(v, _)| v == volume);
    largest_planned(on_drive)
        .or_else(|| largest_planned(planned.iter()))
        .map_or(ClipFigure::Unknown, ClipFigure::Borrowed)
}

/// The largest planned figure among `planned`'s (volume, planned bytes) pairs.
fn largest_planned<'a>(planned: impl Iterator<Item = &'a (String, Option<u64>)>) -> Option<u64> {
    planned.filter_map(|&(_, bytes)| bytes).max()
}

/// What `block`'s clip is expected to need: the size model's figure for the
/// bytes it is checked against, or nothing past the headroom when no figure
/// is known ([`ClipFigure::Unknown`]).
fn clip_estimate(sizes: &ClipSizeModel, block: &RoomBlock) -> u64 {
    match block.figure {
        ClipFigure::Planned(bytes) | ClipFigure::Borrowed(bytes) => sizes.estimate(bytes),
        ClipFigure::Unknown => 0,
    }
}

fn policy(app: &AppHandle) -> CleanupPolicy {
    let settings = app.state::<SettingsManager>();
    let s = lock_or_recover(&settings.inner);
    CleanupPolicy {
        after_finish: AfterFinish::from_setting(&s.take_after_finish),
        only_when_space_needed: s.take_delete_only_when_space_needed,
    }
}

fn export_volumes(app: &AppHandle) -> Vec<String> {
    let settings = app.state::<SettingsManager>();
    let s = lock_or_recover(&settings.inner);
    s.render_export_dirs
        .iter()
        .filter(|d| !d.trim().is_empty())
        .map(|d| volume_of(Path::new(d)))
        .collect()
}

fn folder_bytes(path: &Path) -> u64 {
    native::sys::folder_walk::Walker::new()
        .files(path)
        .iter()
        .map(|file| std::fs::metadata(file).map(|m| m.len()).unwrap_or(0))
        .sum()
}

/// The drive and the app as a running batch's room check reads them.
struct AppDrive<'a>(&'a AppHandle);

impl room_check::RoomDrive for AppDrive<'_> {
    fn free_bytes(&self, folder: &Path) -> Option<u64> {
        native::sys::disk::get_available_bytes(existing_ancestor(folder))
    }

    fn headroom_bytes(&self, folder: &Path) -> u64 {
        block_headroom(folder)
    }

    fn policy(&self) -> CleanupPolicy {
        policy(self.0)
    }

    fn exports_on(&self, volume: &str) -> bool {
        export_volumes(self.0).iter().any(|v| v == volume)
    }

    fn exports_reserved_on(&self, volume: &str) -> u64 {
        self.0.state::<RenderManager>().exports_reserved_on(volume)
    }

    fn take_bytes(&self, folder: &Path) -> u64 {
        folder_bytes(folder)
    }

    fn renders_under(&self, folder: &Path) -> Vec<TakeRender> {
        self.0
            .state::<RenderManager>()
            .renders_under(&folder.to_string_lossy())
    }

    fn deleting_under(&self, folder: &Path) -> bool {
        crate::take_cleanup_manager::deleting_under(folder)
    }

    fn kept_takes(&self) -> Vec<kept::KeptTake> {
        crate::take_cleanup_manager::deletable_takes(self.0)
            .into_iter()
            .map(|folder| kept::KeptTake {
                volume: volume_of(&folder),
                folder,
            })
            .collect()
    }

    fn deletion_bytes(&self, folder: &Path) -> Option<u64> {
        crate::take_cleanup_manager::deletion_bytes(self.0, folder)
    }
}

/// Whether Render While Capturing is on in the saved settings.
pub(crate) fn enabled(app: &AppHandle) -> bool {
    lock_or_recover(&app.state::<SettingsManager>().inner).render_while_capturing
}

/// How many renders run at once beside the capture, from the saved
/// settings: 1 to 4.
fn renders_beside(app: &AppHandle) -> usize {
    lock_or_recover(&app.state::<SettingsManager>().inner)
        .renders_while_capturing
        .clamp(1, 4)
}

impl CaptureRoom {
    #[expect(
        clippy::too_many_arguments,
        reason = "one call site where every argument is independent; a params struct would exist only to satisfy the lint"
    )]
    pub(crate) fn new(
        app: AppHandle,
        blocks: &[CaptureBlock],
        drives: Vec<route::CaptureDrive>,
        session_folders: Vec<PathBuf>,
        manifest: Arc<Mutex<Option<crate::capture_manager::CaptureManifest>>>,
        session_id: String,
        capture_fps: i32,
        capture_mode: String,
        cancel: Arc<AtomicBool>,
        stop_cause: Arc<native::capture_engine::StopCause>,
        can_hold: bool,
    ) -> Arc<Self> {
        let renders = renders_beside(&app);
        app.state::<RenderManager>()
            .set_while_capturing(true, renders);
        log_markdown(&crate::messages::capture::room_on(
            blocks.len(),
            renders,
            can_hold,
        ));
        let blocks = room_blocks(blocks);
        if let Some(reason) = unplanned_reason(&blocks, can_hold) {
            // Only the planner's blocks reach a running batch, and it prices
            // every one, so this line marks a builder that forgot to (#1613).
            log_markdown(&crate::messages::capture::room_unplanned_clips(&reason));
        }
        Arc::new(Self {
            app,
            blocks: RwLock::new(Arc::new(blocks)),
            drives,
            session_folders,
            manifest,
            moving: Mutex::new(()),
            session_id,
            capture_fps,
            capture_mode,
            hold: Arc::new(AtomicBool::new(false)),
            cancel,
            stop_cause,
            can_hold,
            state: Mutex::new(State::default()),
        })
    }

    /// The batch ended, however it ended.
    pub(crate) fn finish(&self) {
        let render = self.app.state::<RenderManager>();
        {
            // Under the state lock, so a room check still walking the drive
            // when the batch ends starts no hold after this (`begin_hold`).
            let mut state = self.lock();
            state.finished = true;
            self.hold.store(false, Ordering::Relaxed);
            render.set_room_volume(None);
        }
        render.set_while_capturing(false, 1);
        let _ = self
            .app
            .emit("capture_room_status", serde_json::Value::Null);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        lock_or_recover(&self.state)
    }

    /// The batch's blocks as each clip's drive stands now.
    fn blocks(&self) -> Arc<Vec<RoomBlock>> {
        Arc::clone(&lock_recover::read_or_recover(&self.blocks))
    }

    /// `START_RECORD` naming `tick`. The room check for the boundary after
    /// the clip runs on a worker thread of its own (`room_start::run_checks`):
    /// it walks the drive's recorded takes, and on the engine-event thread
    /// that walk held up every event behind it and was the delay before the
    /// hold went out, the window in which the next clip starts before the
    /// hold reaches the game (#1614).
    pub(crate) fn clip_started(self: &Arc<Self>, tick: Option<i64>) {
        if self
            .lock()
            .clip_started(&self.blocks(), tick, self.can_hold)
            .is_none()
        {
            return;
        }
        let room = AfterClip(Arc::clone(self));
        std::thread::spawn(move || room_start::run_checks(&room));
    }

    /// `STOP_RECORD` naming `tick`: hand the take over once it settles.
    pub(crate) fn clip_recorded(self: &Arc<Self>, tick: Option<i64>) {
        let (index, block) = {
            let mut state = self.lock();
            let blocks = self.blocks();
            let index = resolve_block(&blocks, state.next_stop, tick, |b| b.stop_tick);
            state.next_stop = index + 1;
            let Some(block) = blocks.get(index).cloned() else {
                return;
            };
            state.settling += 1;
            (index, block)
        };
        let room = Arc::clone(self);
        std::thread::spawn(move || {
            let settled = settle(&block.folder, SETTLE_LIMIT);
            // A take that stopped writing early (#1105) is partial: never
            // rendered (and so never deleted) from here, nor learned from.
            // Take verification after the batch calls it out.
            let short = settled.and_then(|_| {
                native::hlcr::take_length::short_take(
                    &block.folder,
                    room.capture_fps,
                    block.plan.as_ref(),
                )
            });
            let (started_late, salvaged) = room.lock().heard(&block.folder);
            let held = crate::capture_room_partial::held_back(
                &room.capture_mode,
                started_late,
                salvaged,
                &block.folder,
                short,
                settled.and_then(|_| {
                    settled_wrong_size(&room.manifest, &room.session_id, &block.folder)
                }),
            );
            room.lock()
                .take_settled(index, block.planned_bytes, settled, held.is_some());
            let Some(bytes) = settled else {
                // Nothing there, or still changing: a take still being
                // written is never rendered (and so never deleted) from here.
                // Nothing after the batch renders it either (the finish step
                // leaves this setting's batches out), so the user is told of
                // one there is to render.
                if take_renderable(&block.folder) {
                    let _ = room.app.emit(
                        "capture_clip_unsettled",
                        serde_json::json!({
                            "clip": index + 1,
                            "batch_ended": room.lock().finished,
                        }),
                    );
                }
                log_markdown(&crate::messages::capture::room_clip_did_not_settle(
                    index + 1,
                    block.folder.display(),
                ));
                return;
            };
            // Before its render is queued: that scan has to find it.
            crate::takes_recording::clip_settled(&block.folder);
            if let Some(held) = held {
                log_markdown(&held.log_line(index + 1, &block.folder));
                return;
            }
            log_markdown(&crate::messages::capture::room_clip_recorded(
                index + 1,
                format_gb(bytes),
            ));
            // The batch's end writes the take's whole file; its render starts
            // before that and needs the plan for the kill times (#2067).
            // Copied out first: the write waits on the drive, and a clip being
            // moved to another one waits on the manifest.
            let (reports, frozen) = {
                let state = room.lock();
                (state.reports.clone(), state.froze_in(&block.folder))
            };
            let planned = lock_or_recover(&room.manifest)
                .as_ref()
                .filter(|m| m.session_id == room.session_id)
                .map(|m| {
                    let plan =
                        crate::clip_verdicts::plan_so_far(m, &reports, frozen, &block.folder);
                    (plan, m.settings.clone())
                });
            if let Some((plan, settings)) = planned {
                native::hlcr::take_meta::note_plan(&block.folder, plan, settings);
            }
            let _ = room.app.emit(
                "capture_clip_ready",
                serde_json::json!({
                    "session_id": room.session_id,
                    "block_index": index,
                    "take_folder": block.folder.to_string_lossy(),
                    "take_key": block.take_key,
                    "source_streak_indices": block.source_streak_indices,
                    "capture_fps": room.capture_fps,
                    "capture_mode": room.capture_mode,
                }),
            );
        });
    }

    /// OBS started recording the clip at `folder` after its first frame
    /// (#1109): its take is partial, so it is never rendered from here.
    /// Comes at the clip's `START_RECORD`, before its take settles.
    pub(crate) fn clip_started_late(&self, folder: &Path) {
        self.lock().note_started_late(folder);
    }

    /// OBS's stop failed at the end of the clip at `folder` and its take was
    /// salvaged (#2066): partial, so it is never rendered from here. Comes
    /// before the clip's `STOP_RECORD` reaches the room.
    pub(crate) fn clip_salvaged(&self, folder: &Path) {
        self.lock().note_salvaged(folder);
    }

    /// The game froze. Comes ahead of the `STOP_RECORD` of the clip it froze
    /// in, if any: the engine prints nothing until it is back.
    pub(crate) fn game_froze(&self, records: Records) {
        let folder = lock_or_recover(&self.manifest)
            .as_ref()
            .filter(|m| m.session_id == self.session_id)
            .and_then(|m| crate::clip_verdicts::frozen_take(m, records))
            .map(Path::to_path_buf);
        if let Some(folder) = folder {
            self.lock().note_frozen(&folder);
        }
    }

    /// The hook summed up a clip, as it ended.
    pub(crate) fn clip_reported(&self, clip: &ClipSummary) {
        self.lock().reports.push(clip.clone());
    }

    /// A recorded take is still settling, to be handed to its render.
    pub(crate) fn settling(&self) -> bool {
        self.lock().settling > 0
    }

    /// The game held (`BATCH_HELD`) or went on (`BATCH_GOING`). The hook
    /// repeats `BATCH_HELD` while it holds, to notice a Studio that has gone,
    /// so only a change is logged.
    pub(crate) fn game_held(&self, held: bool) {
        let was = std::mem::replace(&mut self.lock().held, held);
        self.app.state::<RenderManager>().set_capture_held(held);
        if held && !was {
            log_markdown(crate::messages::capture::ROOM_BATCH_HOLDING);
        }
    }

    /// Learns clip bytes per take byte from this batch's finished renders.
    /// The Render tab's list is read with the state unlocked (#1614).
    fn learn_ratio(&self) {
        let render = self.app.state::<RenderManager>();
        let recorded = self.lock().recorded.clone();
        let blocks = self.blocks();
        let learned: Vec<(u64, u64)> = recorded
            .into_iter()
            .filter_map(|(index, raw)| {
                let block = blocks.get(index)?;
                let renders = render.renders_under(&block.folder.to_string_lossy());
                Some((raw, whole_video_bytes(&renders)?))
            })
            .collect();
        let mut state = self.lock();
        for (raw, out) in learned {
            state.ratio.learn(raw, out);
        }
    }

    fn emit_status(&self, state: HoldState, short: Option<(u64, Option<f64>)>) {
        let _ = self.app.emit(
            "capture_room_status",
            serde_json::json!({
                "state": state.wire_name(),
                "short_bytes": short.map(|s| s.0),
                "eta_seconds": short.and_then(|s| s.1),
            }),
        );
    }
}

/// A running batch as the room-check worker after a clip start sees it
/// (`room_start::run_checks` decides). Owns its `Arc`: the worker hands it
/// on to the watcher it starts.
struct AfterClip(Arc<CaptureRoom>);

impl room_start::StartEnv for AfterClip {
    fn state(&self) -> &Mutex<State> {
        &self.0.state
    }

    fn cancel(&self) -> &AtomicBool {
        &self.0.cancel
    }

    fn block_count(&self) -> usize {
        self.0.blocks().len()
    }

    fn measure(&self, next: usize) -> Option<Check> {
        self.0.router().check(next)
    }

    /// Only renders of takes on that drive free its room: they go first.
    fn raise_hold(&self, at: usize, waiting_on: Option<&OtherDrive>) {
        let room = &self.0;
        room.hold.store(true, Ordering::Relaxed);
        let volume = waiting_on
            .map(|d| d.volume.clone())
            .or_else(|| room.blocks().get(at).map(|b| b.volume.clone()));
        if let Some(volume) = volume {
            room.app
                .state::<RenderManager>()
                .set_room_volume(Some(volume));
        }
    }

    fn send_holding(&self, next: usize, check: &Check) {
        if let Some(block) = self.0.blocks().get(next) {
            for line in holding_lines(next + 1, &block.folder, check) {
                log_markdown(&line);
            }
        }
    }

    fn send_slipped(&self, from: usize, slipped: &[usize], at: usize, check: &Check) {
        for line in moved_lines(&self.0.blocks(), from, slipped, at, Some(check)) {
            log_markdown(&line);
        }
    }

    fn start_watch(&self, start: WatchStart) {
        self.0.emit_status(HoldState::Holding, None);
        let room = Arc::clone(&self.0);
        std::thread::spawn(move || watch::run_watch(&*room, start));
    }
}

/// The hold watcher's view of a running batch: its drive, its renders and
/// the game's hold (`watch::run_watch` decides).
impl WatchEnv for CaptureRoom {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn pause(&self) {
        std::thread::sleep(HOLD_POLL);
    }

    fn is_over(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || !self.hold.load(Ordering::Relaxed)
    }

    fn watching(&self) -> Option<usize> {
        self.lock().watching
    }

    fn take_slipped(&self) -> Vec<usize> {
        self.lock().take_slipped()
    }

    /// Logs [`moved_lines`]; then, with a clip left to hold for, puts the
    /// renders of takes on block `next`'s drive first. Past the last block
    /// nothing is left to hold for: the next look finds no clip and lets the
    /// batch go.
    fn send_moved(&self, from: usize, slipped: &[usize], next: usize, last: Option<&Check>) {
        let blocks = self.blocks();
        for line in moved_lines(&blocks, from, slipped, next, last) {
            log_markdown(&line);
        }
        if let Some(block) = blocks.get(next) {
            self.app
                .state::<RenderManager>()
                .set_room_volume(Some(block.volume.clone()));
        }
    }

    fn send_boundary(&self, next: usize, check: &Check) {
        let blocks = self.blocks();
        let Some(block) = blocks.get(next) else {
            return;
        };
        log_markdown(&crate::messages::capture::room_hold_boundary(
            next + 1,
            room_look(check, &block.folder),
        ));
    }

    fn look(&self, next: usize) -> Look {
        self.learn_ratio();
        self.router().look(next)
    }

    /// Under the state lock, as [`WatchEnv::release`]: a clip that started
    /// meanwhile moved the watch on, and `send_moved` picks its drive.
    fn send_drive_changed(&self, next: usize, check: &Check) {
        let blocks = self.blocks();
        let Some(block) = blocks.get(next) else {
            return;
        };
        {
            let state = self.lock();
            if state.watching != Some(next) || !state.room_volume_is_ours() {
                return;
            }
            self.app
                .state::<RenderManager>()
                .set_room_volume(Some(check.volume(&block.volume).to_string()));
        }
        // A hold about to end puts nothing first.
        if !check.resume() {
            log_markdown(&crate::messages::capture::room_renders_first(&drive_label(
                check.folder(&block.folder),
            )));
        }
    }

    fn try_other_drives(&self, next: usize) -> bool {
        self.lock().first_note(next, route::RouteNote::NeverFits)
    }

    /// `take_cleanup_manager::make_room` itself does nothing unless take
    /// cleanup waits for need to delete.
    fn make_room(&self, next: usize, check: &Check, said: Option<Shortfall>) -> Asked {
        use crate::take_cleanup_manager::{RoomFor, ShortReport, make_room};
        let blocks = self.blocks();
        let block = &blocks[next];
        let began = Instant::now();
        let made = make_room(
            &self.app,
            RoomFor::Capture,
            space_need(check, &block.folder),
            Some(&self.cancel),
            ShortReport::UnlessSaid(said),
            |_, _, _| {},
        );
        self.lock()
            .kept
            .asked_for(check, &block.volume, began, made)
    }

    /// The room volume clears before the hold lifts, so a hold starting
    /// right after keeps its own drive. Under the state lock, so a
    /// `START_RECORD` either moves the watch first (`State::end_watch`
    /// refuses) or comes after and is checked by `clip_started` itself.
    fn release(&self, next: usize) -> bool {
        let mut state = self.lock();
        if !state.end_watch(next) {
            return false;
        }
        self.app.state::<RenderManager>().set_room_volume(None);
        self.hold.store(false, Ordering::Relaxed);
        true
    }

    fn has_pending_renders(&self) -> bool {
        self.app.state::<RenderManager>().has_pending_renders()
    }

    fn send_going_on(&self, next: usize, free_bytes: u64, waited: Duration) {
        log_markdown(&crate::messages::capture::room_going_on(
            next + 1,
            format_gb(free_bytes),
            waited.as_secs_f64(),
        ));
    }

    fn send_going_on_without_spare(&self, next: usize, free_bytes: u64, waited: Duration) {
        log_markdown(&crate::messages::capture::room_going_on_without_spare(
            next + 1,
            format_gb(free_bytes),
            waited.as_secs_f64(),
        ));
    }

    fn send_released_unmeasured(&self, next: usize, waited: Duration) {
        let waited_secs = waited.as_secs_f64();
        let blocks = self.blocks();
        log_markdown(&match blocks.get(next) {
            Some(block) => crate::messages::capture::room_hold_unreadable(
                next + 1,
                &drive_label(&block.folder),
                waited_secs,
            ),
            None => crate::messages::capture::room_hold_nothing_left(blocks.len(), waited_secs),
        });
    }

    fn stop_batch(&self, next: usize, check: &Check, why: Stuck) {
        let blocks = self.blocks();
        let block = &blocks[next];
        let partial = self.lock().partial.clone();
        let why = stuck_reason(next + 1, &block.folder, check, why)
            + stop_hint(block)
            + &partial_on(&blocks, &partial, check.volume(&block.volume))
            + &windows_drive_note(check.folder(&block.folder));
        // Under the state lock, which `finish` takes to end the batch: a
        // watcher that outlives its batch must not stop the next one (#1685).
        let state = self.lock();
        if !stop_allowed(state.finished, &self.cancel) {
            return;
        }
        log_markdown(&crate::messages::capture::room_stopping_batch(
            next + 1,
            &why,
        ));
        stop_for_room(&self.stop_cause, &self.cancel, next + 1, why);
    }

    fn send_status(&self, state: HoldState, short_bytes: u64, eta_secs: Option<f64>) {
        self.emit_status(state, Some((short_bytes, eta_secs)));
    }

    /// After `finish` the room volume is not this batch's to clear: `finish`
    /// cleared it, and a batch started since may have set its own.
    fn end_unreleased(&self) {
        let mut state = self.lock();
        state.watching = None;
        if state.room_volume_is_ours() {
            self.app.state::<RenderManager>().set_room_volume(None);
        }
    }

    /// Under the state lock: a hold that `clip_started` begins after this
    /// watch ended either set `watching` first (and this clears nothing,
    /// leaving its "holding" line) or sends its line after this clear.
    fn send_cleared(&self) {
        let state = self.lock();
        if !state.hold_line_is_stale() {
            return;
        }
        let _ = self
            .app
            .emit("capture_room_status", serde_json::Value::Null);
    }
}

/// What a hold asks take clean-up for: [`Check::cleanup_pieces`] on the
/// drive `check` is for, the clip's own (its folder there `own`) or another
/// it will record to once there is room (#1489).
fn space_need(check: &Check, own: &Path) -> native::hlcr::take_cleanup::SpaceNeed {
    let (pieces, fallback_pieces) = check.cleanup_pieces();
    native::hlcr::take_cleanup::SpaceNeed {
        targets: vec![existing_ancestor(check.folder(own)).to_path_buf()],
        pieces,
        fallback_pieces,
        headroom_bytes: native::sys::disk::MIN_DRIVE_HEADROOM_BYTES,
    }
}

/// Whether the room watch may still stop its batch: not once the batch ended,
/// and not once the cancel flag is up, which is the user's Cancel (or an
/// earlier stop) and must not get a room reason after the fact (#1685).
fn stop_allowed(finished: bool, cancel: &AtomicBool) -> bool {
    !finished && !cancel.load(Ordering::Relaxed)
}

/// Ends the batch because clip `clip` can't get room (#1685): the reason goes
/// in before the cancel flag goes up, so the engine and the end-of-batch
/// toast report it as a stop for room, not as the user's Cancel. Nothing is
/// set when the flag is already up.
fn stop_for_room(
    stop_cause: &native::capture_engine::StopCause,
    cancel: &AtomicBool,
    clip: usize,
    why: String,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    stop_cause.set(native::capture_engine::StopReason::Room { clip, why });
    cancel.store(true, Ordering::Relaxed);
}

/// Waits for a take to stop changing (HLAE's FFmpeg closes the video a
/// moment after the stop) and returns what it holds. `None` when it holds
/// nothing or was still changing after `limit`: a take that may still be
/// written is never handed over. The batch ending or being cancelled
/// meanwhile stops no wait: the clip was recorded whole before that, and
/// nothing after the batch would render it.
fn settle(folder: &Path, limit: Duration) -> Option<u64> {
    let started = Instant::now();
    let mut last = None;
    let mut steady = 0;
    while started.elapsed() < limit {
        let bytes = folder_bytes(folder);
        if bytes > 0 && Some(bytes) == last {
            steady += 1;
            // Looks a second apart with nothing written, and a take the
            // Render tab would admit.
            if native::hlcr::take_writing::is_settled(folder, steady) && take_renderable(folder) {
                return Some(bytes);
            }
        } else {
            steady = 0;
        }
        last = Some(bytes);
        std::thread::sleep(POLL * 2);
    }
    None
}

/// What a capture keeps free on the drive of the block at `folder`: the usual
/// headroom, or on the Windows drive "Keep free on the Windows drive" when
/// that is more (#1430). Read at every check, so a change applies to the next
/// clip boundary of a running batch.
fn block_headroom(folder: &Path) -> u64 {
    native::sys::windows_drive::headroom_for(
        existing_ancestor(folder),
        native::sys::disk::MIN_DRIVE_HEADROOM_BYTES,
    )
}

/// The note a stopped batch adds when the block at `folder` is on the Windows
/// drive and the setting raised its headroom (#1430), so the player knows
/// which setting held it; empty otherwise.
fn windows_drive_note(folder: &Path) -> String {
    let headroom = native::sys::disk::MIN_DRIVE_HEADROOM_BYTES;
    if block_headroom(folder) > headroom {
        native::messages::windows_drive::kept_free_in_reason(
            native::sys::windows_drive::keep_free_bytes(),
        )
    } else {
        String::new()
    }
}

/// What a batch stopped for room adds to its reason: how the clips left
/// can still be captured. A clip with a link of its own (#1489) already
/// looked at every capture drive, so starting again finds no other.
fn stop_hint(block: &RoomBlock) -> &'static str {
    if block.link.is_some() {
        crate::messages::capture::ROOM_NO_DRIVE_HINT
    } else {
        crate::messages::capture::ROOM_REPLAN_HINT
    }
}

/// The nearest folder of `path` that exists, for the free-space query: a
/// block's folder (and its session's) only appear once HLAE writes there.
fn existing_ancestor(path: &Path) -> &Path {
    path.ancestors().find(|p| p.is_dir()).unwrap_or(path)
}

/// HLAE writes the take into a numbered folder inside the block's.
fn take_renderable(folder: &Path) -> bool {
    native::hlcr::scanner::is_renderable_take(folder)
        || std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .flatten()
                    .any(|e| native::hlcr::scanner::is_renderable_take(&e.path()))
            })
            .unwrap_or(false)
}

#[cfg(test)]
#[path = "capture_room_manager_tests.rs"]
mod tests;
