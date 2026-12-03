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
//!
//! Only a batch the hook DLL runs (Seek Between Clips) can hold: a patched
//! batch still renders as it goes, but can't wait.

use crate::render_manager::RenderManager;
use crate::render_manager::TakeRender;
use crate::settings_manager::SettingsManager;
use lock_recover::lock_or_recover;
use native::hlcr::capture_room::{
    ClipSizeModel, OutputRatio, PendingTake, RoomDecision, TakeRenderState, render_coming,
};
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy, format_gb, volume_of};
use native::log_markdown;
use native::patch::types::CaptureBlock;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use watch::{Check, HoldState, Look, Stuck, WatchEnv};

#[path = "capture_room_watch.rs"]
mod watch;

#[path = "capture_room_check.rs"]
mod room_check;

/// How long a take may keep changing after `STOP_RECORD` before it is handed
/// over anyway: HLAE's FFmpeg closes the video a moment after the stop.
const SETTLE_LIMIT: Duration = Duration::from_secs(120);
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
    /// Partial takes (#1105), with what they hold: kept for the user and
    /// never deleted from here, so a hold never counts on their space.
    partial: Vec<(usize, u64)>,
    /// Take folders OBS started recording late (#1109): partial takes too.
    started_late: Vec<PathBuf>,
    /// The block recording now, if any.
    recording: Option<usize>,
    /// The block a running watcher waits to have room for; `None`: no
    /// watcher runs.
    watching: Option<usize>,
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
}

/// Whether a room check that wants a hold may start one ([`State::begin_hold`]).
#[derive(Debug, Clone, Copy, PartialEq)]
enum HoldStart {
    /// The hold is on: the watcher waits for the block.
    Begun,
    /// The block the check was for started recording while it walked the
    /// drive; `next_start` is the block after the newest clip that started.
    Overtaken { next_start: usize },
    /// The batch ended, or another hold is on.
    Over,
}

impl State {
    /// A `START_RECORD` naming `tick`: the block that started, when the
    /// boundary after it is to be checked by the caller; `None` when the batch
    /// can't hold or a watcher runs.
    ///
    /// A clip can start while a watcher runs: the game passed the boundary
    /// before the hold reached it (the hold goes out on the engine's next
    /// look, after the room check walked the drive's takes). The block the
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
                }
                None
            }
            None => can_hold.then_some(index),
        }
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

    /// A room check for the boundary before block `next`, made when block
    /// `next - 1` started, wants a hold there. The check walked the drive
    /// with the state unlocked (#1614), so the batch may have moved on
    /// meanwhile: the hold starts only when no clip started since (block
    /// `next` starting brings its own check for the boundary after it), the
    /// batch hasn't ended and no other hold is on.
    fn begin_hold(&mut self, next: usize) -> HoldStart {
        if self.finished {
            return HoldStart::Over;
        }
        if self.next_start > next {
            return HoldStart::Overtaken {
                next_start: self.next_start,
            };
        }
        if self.watching.is_some() {
            return HoldStart::Over;
        }
        self.watching = Some(next);
        HoldStart::Begun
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

/// What a hold that gives up adds about the partial takes on its drive:
/// space it could never get back, since they are kept for the user.
fn partial_note(partial_bytes: u64, count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    format!(
        " ({} of the drive is {count} partial take{} kept for you to check, which Studio never deletes)",
        format_gb(partial_bytes),
        if count == 1 { "" } else { "s" }
    )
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

/// What a running batch's Render While Capturing needs; one per batch.
pub(crate) struct CaptureRoom {
    app: AppHandle,
    blocks: Vec<RoomBlock>,
    session_id: String,
    capture_fps: i32,
    capture_mode: String,
    /// True asks the hook batch to hold (`capture_engine` sends it).
    pub hold: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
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
    let largest_on = |same_drive: bool| {
        planned
            .iter()
            .filter(|(v, _)| !same_drive || v == volume)
            .filter_map(|&(_, bytes)| bytes)
            .max()
    };
    largest_on(true)
        .or_else(|| largest_on(false))
        .map_or(ClipFigure::Unknown, ClipFigure::Borrowed)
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

/// Why some of the batch's clips are checked against another figure than
/// their own (#1613), for the log and a toast; `None` when every clip has its
/// own, or the batch can't hold and so checks no room.
fn unplanned_reason(blocks: &[RoomBlock], can_hold: bool) -> Option<String> {
    let unplanned = blocks.iter().filter(|b| b.planned_bytes.is_none()).count();
    if !can_hold || unplanned == 0 {
        return None;
    }
    if blocks.iter().any(|b| b.figure == ClipFigure::Unknown) {
        Some(crate::messages::capture::room_unplanned_headroom_reason(
            blocks.len(),
        ))
    } else {
        Some(crate::messages::capture::room_unplanned_borrowed_reason(
            unplanned,
            blocks.len(),
        ))
    }
}

/// The activity-log line for a clip that started while the hold waited for
/// block `from`'s room, which moved the watch to block `next` (#1497,
/// #1613). The clip that started is block `next - 1`; `last` (the last look
/// at `from`'s boundary) says what it started with only when that is the
/// block it was taken for: past a demo the hook skipped, it is another clip,
/// maybe on another drive.
fn slip_line(blocks: &[RoomBlock], from: usize, next: usize, last: Option<&Check>) -> String {
    let started = next;
    let measured = last.filter(|_| next == from + 1).zip(blocks.get(from));
    let Some((check, block)) = measured else {
        return crate::messages::capture::room_clip_slipped(started);
    };
    let look = room_look(check, &block.folder);
    if check.free_bytes < check.needed_bytes {
        crate::messages::capture::room_clip_slipped_short(started, look)
    } else {
        crate::messages::capture::room_clip_slipped_with_room(started, look)
    }
}

/// A look's figures for a log line, on the drive of the block at `folder`.
fn room_look(check: &Check, folder: &Path) -> crate::messages::capture::RoomLook<String> {
    crate::messages::capture::RoomLook {
        needed: format_gb(check.needed_bytes),
        free: format_gb(check.free_bytes),
        drive: drive_label(folder),
    }
}

/// Why a hold that can't end on its own stops the batch before clip `clip`
/// on `drive`.
fn stuck_reason(clip: usize, drive: &str, why: Stuck) -> String {
    match why {
        Stuck::CannotFit { short_bytes } => {
            crate::messages::capture::room_cannot_fit_reason(clip, drive, format_gb(short_bytes))
        }
        Stuck::Idle { short_bytes } => {
            crate::messages::capture::room_idle_reason(clip, drive, format_gb(short_bytes))
        }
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
    pub(crate) fn new(
        app: AppHandle,
        blocks: &[CaptureBlock],
        session_id: String,
        capture_fps: i32,
        capture_mode: String,
        cancel: Arc<AtomicBool>,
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
            // No production path builds such a batch today (#1613); one that
            // does tells the player as well as the log.
            log_markdown(&crate::messages::capture::room_unplanned_clips(&reason));
            let _ = app.emit(
                "capture_room_notice",
                serde_json::json!({ "reason": reason }),
            );
        }
        Arc::new(Self {
            app,
            blocks,
            session_id,
            capture_fps,
            capture_mode,
            hold: Arc::new(AtomicBool::new(false)),
            cancel,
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

    /// What block `recording`'s clip is expected to write to block `next`'s
    /// drive: its whole estimate when both record to the same drive, nothing
    /// when it records elsewhere (or either block is past the last).
    fn writes_to_drive_of(&self, state: &State, recording: usize, next: usize) -> u64 {
        match (self.blocks.get(recording), self.blocks.get(next)) {
            (Some(clip), Some(after)) if clip.volume == after.volume => {
                clip_estimate(&state.sizes, clip)
            }
            _ => 0,
        }
    }

    /// The decision for the boundary before block `next`, with
    /// `writing_bytes` still to come from the clip recording now
    /// ([`room_check::check_room`], which walks the drive's takes with the
    /// state unlocked).
    fn check(&self, next: usize, writing_bytes: u64) -> Option<Check> {
        room_check::check_room(
            &self.state,
            &self.blocks,
            next,
            writing_bytes,
            &AppDrive(&self.app),
        )
    }

    /// Whether blocks `a` and `b` record to the same drive.
    fn same_drive(&self, a: usize, b: usize) -> bool {
        match (self.blocks.get(a), self.blocks.get(b)) {
            (Some(a), Some(b)) => a.volume == b.volume,
            _ => false,
        }
    }

    /// `START_RECORD` naming `tick`. The room check for the boundary after
    /// the clip runs on a thread of its own: it walks the drive's recorded
    /// takes, and on the engine-event thread that walk held up every event
    /// behind it and was the delay before the hold went out, the window in
    /// which the next clip starts before the hold reaches the game (#1614).
    pub(crate) fn clip_started(self: &Arc<Self>, tick: Option<i64>) {
        let Some(index) = self.lock().clip_started(&self.blocks, tick, self.can_hold) else {
            return;
        };
        let room = Arc::clone(self);
        std::thread::spawn(move || room.check_after_clip(index));
    }

    /// Checks the boundary after block `index`'s clip, which just started,
    /// and holds the batch there when the clip after it would not fit.
    fn check_after_clip(self: &Arc<Self>, index: usize) {
        let next = index + 1;
        // The clip recording now only takes room from the next one's drive
        // when it records there too.
        let writing = self.writes_to_drive_of(&self.lock(), index, next);
        let Some(check) = self.check(next, writing) else {
            return;
        };
        if check.decision == RoomDecision::Continue {
            return;
        }
        let start = {
            let mut state = self.lock();
            let start = state.begin_hold(next);
            if start == HoldStart::Begun {
                self.hold.store(true, Ordering::Relaxed);
                // Only renders of takes on that drive free its room: they go
                // first.
                self.app
                    .state::<RenderManager>()
                    .set_room_volume(Some(self.blocks[next].volume.clone()));
            }
            start
        };
        match start {
            HoldStart::Begun => {}
            HoldStart::Overtaken { next_start } => {
                // Block `next` started while this check walked the drive: its
                // own check covers the boundary after it.
                log_markdown(&slip_line(&self.blocks, next, next_start, Some(&check)));
                return;
            }
            HoldStart::Over => return,
        }
        let folder = &self.blocks[next].folder;
        log_markdown(&crate::messages::capture::room_holding_after_clip(
            next + 1,
            format_gb(check.needed_bytes),
            format_gb(check.free_bytes),
            check.decision,
        ));
        log_markdown(&crate::messages::capture::room_renders_first(&drive_label(
            folder,
        )));
        self.emit_status(HoldState::Holding, None);
        let room = Arc::clone(self);
        std::thread::spawn(move || watch::run_watch(&*room));
    }

    /// `STOP_RECORD` naming `tick`: hand the take over once it settles.
    pub(crate) fn clip_recorded(self: &Arc<Self>, tick: Option<i64>) {
        let (index, block) = {
            let mut state = self.lock();
            let index = resolve_block(&self.blocks, state.next_stop, tick, |b| b.stop_tick);
            state.next_stop = index + 1;
            let Some(block) = self.blocks.get(index).cloned() else {
                return;
            };
            state.settling += 1;
            (index, block)
        };
        let room = Arc::clone(self);
        std::thread::spawn(move || {
            let settled = settle(&block.folder, &room.cancel);
            // A take that stopped writing early (#1105) is partial: never
            // rendered (and so never deleted) from here, nor learned from.
            // Take verification after the batch calls it out.
            let short = settled.and_then(|_| {
                native::hlcr::take_length::short_take(&block.folder, room.capture_fps)
            });
            let started_late = room.lock().started_late.contains(&block.folder);
            room.lock().take_settled(
                index,
                block.planned_bytes,
                settled,
                short.is_some() || started_late,
            );
            let Some(bytes) = settled else {
                // Nothing there, still changing, or the batch was cancelled:
                // the finish step after the batch sees it, as without this
                // setting. A take still being written is never rendered (and
                // so never deleted) from here.
                log_markdown(&crate::messages::capture::room_clip_did_not_settle(
                    index + 1,
                    block.folder.display(),
                ));
                return;
            };
            if started_late {
                log_markdown(&crate::messages::capture::room_clip_started_late(
                    index + 1,
                    block.folder.display(),
                ));
                return;
            }
            if let Some(short) = short {
                log_markdown(&crate::messages::capture::room_clip_stopped_early(
                    index + 1,
                    block.folder.display(),
                    short.video_secs,
                    short.audio_secs,
                ));
                return;
            }
            log_markdown(&crate::messages::capture::room_clip_recorded(
                index + 1,
                format_gb(bytes),
            ));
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
        self.lock().started_late.push(folder.to_path_buf());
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

    /// [`partial_note`] for the partial takes on block `next`'s drive.
    fn partial_on_drive(&self, next: usize) -> String {
        let state = self.lock();
        let on_drive: Vec<u64> = state
            .partial
            .iter()
            .filter(|&&(i, _)| self.same_drive(i, next))
            .map(|&(_, bytes)| bytes)
            .collect();
        partial_note(on_drive.iter().sum(), on_drive.len())
    }

    /// Learns clip bytes per take byte from this batch's finished renders.
    /// The Render tab's list is read with the state unlocked (#1614).
    fn learn_ratio(&self) {
        let render = self.app.state::<RenderManager>();
        let recorded = self.lock().recorded.clone();
        let learned: Vec<(u64, u64)> = recorded
            .into_iter()
            .filter_map(|(index, raw)| {
                let block = self.blocks.get(index)?;
                let renders = render.renders_under(&block.folder.to_string_lossy());
                (!renders.is_empty() && renders.iter().all(|r| r.status == "Finished")).then(|| {
                    (
                        raw,
                        renders.iter().filter_map(|r| r.output_size_bytes).sum(),
                    )
                })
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

    /// Says what the clip that started did it with, so a full drive later in
    /// the batch can be traced back to it (#1613), even when it is the last
    /// clip; then, with a clip left to hold for, puts the renders of takes
    /// on block `next`'s drive first.
    fn send_moved(&self, from: usize, next: usize, last: Option<&Check>) {
        log_markdown(&slip_line(&self.blocks, from, next, last));
        // Past the last block nothing is left to hold for: the next look
        // finds no clip and lets the batch go.
        let Some(block) = self.blocks.get(next) else {
            return;
        };
        log_markdown(&crate::messages::capture::room_hold_moved_on(next + 1));
        self.app
            .state::<RenderManager>()
            .set_room_volume(Some(block.volume.clone()));
        log_markdown(&crate::messages::capture::room_renders_first(&drive_label(
            &block.folder,
        )));
    }

    fn send_boundary(&self, next: usize, check: &Check) {
        let Some(block) = self.blocks.get(next) else {
            return;
        };
        log_markdown(&crate::messages::capture::room_hold_boundary(
            next + 1,
            room_look(check, &block.folder),
        ));
    }

    fn look(&self, next: usize) -> Look {
        self.learn_ratio();
        // `settling` is read before the check copies `recorded`: a take that
        // settles in between is either still settling here or already among
        // the takes the check counts, so no look gives up without it.
        let (held, settling, recording) = {
            let state = self.lock();
            let recording = match state.recording {
                Some(i) if !state.held && self.same_drive(i, next) => {
                    Some((i, self.writes_to_drive_of(&state, i, next)))
                }
                _ => None,
            };
            (state.held, state.settling > 0, recording)
        };
        // What the clip recording has written so far is measured with the
        // state unlocked (#1614).
        let writing = recording.map_or(0, |(i, estimate)| {
            estimate.saturating_sub(folder_bytes(&self.blocks[i].folder))
        });
        Look {
            held,
            settling,
            check: self.check(next, writing),
        }
    }

    /// `take_cleanup_manager::make_room` itself does nothing unless take
    /// cleanup waits for need to delete.
    fn make_room(&self, next: usize, check: &Check) {
        crate::take_cleanup_manager::make_room(
            &self.app,
            crate::take_cleanup_manager::RoomFor::Capture,
            native::hlcr::take_cleanup::SpaceNeed {
                targets: vec![existing_ancestor(&self.blocks[next].folder).to_path_buf()],
                // One target drive, so one piece: the block being written
                // and the next one both land on it.
                pieces: vec![check.writing_bytes.saturating_add(check.next_clip_bytes)],
                fallback_pieces: None,
                headroom_bytes: native::sys::disk::MIN_DRIVE_HEADROOM_BYTES,
            },
            Some(&self.cancel),
            |_, _, _| {},
        );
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

    fn send_released_unmeasured(&self, next: usize, waited: Duration) {
        let waited_secs = waited.as_secs_f64();
        log_markdown(&match self.blocks.get(next) {
            Some(block) => crate::messages::capture::room_hold_unreadable(
                next + 1,
                &drive_label(&block.folder),
                waited_secs,
            ),
            None => {
                crate::messages::capture::room_hold_nothing_left(self.blocks.len(), waited_secs)
            }
        });
    }

    fn stop_batch(&self, next: usize, why: Stuck) {
        let drive = drive_label(&self.blocks[next].folder);
        let why = stuck_reason(next + 1, &drive, why)
            + crate::messages::capture::ROOM_REPLAN_HINT
            + &self.partial_on_drive(next)
            + &windows_drive_note(&self.blocks[next].folder);
        log_markdown(&crate::messages::capture::room_stopping_batch(
            next + 1,
            &why,
        ));
        let _ = self.app.emit(
            "capture_room_stopped",
            serde_json::json!({ "clip": next + 1, "reason": why }),
        );
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn send_status(&self, state: HoldState, short_bytes: u64, eta_secs: Option<f64>) {
        self.emit_status(state, Some((short_bytes, eta_secs)));
    }

    fn end_unreleased(&self) {
        let mut state = self.lock();
        state.watching = None;
        self.app.state::<RenderManager>().set_room_volume(None);
    }

    /// Under the state lock: a hold that `clip_started` begins after this
    /// watch ended either set `watching` first (and this clears nothing,
    /// leaving its "holding" line) or sends its line after this clear.
    fn send_cleared(&self) {
        let state = self.lock();
        if state.watching.is_some() {
            return;
        }
        let _ = self
            .app
            .emit("capture_room_status", serde_json::Value::Null);
    }
}

/// Waits for a take to stop changing (HLAE's FFmpeg closes the video a
/// moment after the stop) and returns what it holds. `None` when it holds
/// nothing, was still changing at [`SETTLE_LIMIT`], or the batch was
/// cancelled: a take that may still be written is never handed over.
fn settle(folder: &Path, cancel: &AtomicBool) -> Option<u64> {
    let started = Instant::now();
    let mut last = None;
    let mut steady = 0;
    while started.elapsed() < SETTLE_LIMIT && !cancel.load(Ordering::Relaxed) {
        let bytes = folder_bytes(folder);
        if bytes > 0 && Some(bytes) == last {
            steady += 1;
            // Two looks a second apart with nothing written, and a take the
            // Render tab would admit.
            if steady >= 2 && take_renderable(folder) {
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
/// which setting held it; empty otherwise. The batch's blocks were routed when
/// it was planned, so a clip can't move to another drive mid-batch.
fn windows_drive_note(folder: &Path) -> String {
    let headroom = native::sys::disk::MIN_DRIVE_HEADROOM_BYTES;
    if block_headroom(folder) > headroom {
        native::messages::windows_drive::kept_free_note(
            native::sys::windows_drive::keep_free_bytes(),
        )
    } else {
        String::new()
    }
}

/// The drive a block records to, as the player knows it (`F:`), for a
/// stopped batch's reason; the whole path when it has no drive letter.
fn drive_label(folder: &Path) -> String {
    match folder.components().next() {
        Some(std::path::Component::Prefix(prefix)) => {
            prefix.as_os_str().to_string_lossy().into_owned()
        }
        _ => folder.display().to_string(),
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
