//! One batch's worth of OBS driving.
//!
//! Owns the connection, turns console-log markers into `StartRecord` /
//! `StopRecord`, and folds each finished file into the take-folder layout the
//! rest of the pipeline already understands.
//!
//! **Why the output is moved rather than left where OBS put it.** Render
//! Studio's scanner, the shared `is_renderable_take` predicate, `take_key`
//! matching between the capture and render views, and the export-pool routing
//! all key off `<take_folder>/take0000/<stream>/`. Writing into that shape
//! means none of them need a second artefact layout taught to them — the same
//! trick `docs/direct_to_video_capture.md` used for `mirv_movie_ffmpeg`.
//!
//! The move is a rename, not a copy: `SetRecordDirectory` points OBS at the
//! destination folder *before* recording, so the file is already on the right
//! drive and only its name changes. That is also what preserves the per-block
//! export-pool routing across drives.

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::log_markdown;
use crate::patch::ObsConfig;

use super::borrowed::Loan;
use super::client::{ObsClient, ObsError, ObsPreflight, RecordStarted, SETTLE_WAIT_WORTH_LOGGING};
use super::log_tail::{Marker, MarkerKind};
use super::provision;
use super::reconnect::{RECONNECT_WITHIN, connect_again};
use super::stop_retry::{StoppedClip, stop_again};
use super::take_folders::TakeFolders;
use super::take_state::{self, ObsTakeState};
use super::{STOP_MARKER, TRIGGER_MARKER};

/// Stream folder a single-stream OBS take lands in.
///
/// `all` is HLAE's name for the composited stream, and the scanner, the
/// renderer's `clip.img_folder` and `ClipData` all already expect it. Separate
/// HUD is out of scope on this path, so there is only ever this one.
pub(super) const STREAM_FOLDER: &str = "all";

/// Take folder HLAE would have auto-numbered. Reproduced rather than invented:
/// `shared::paths::take_key` matches across this level, and the scanner skips a
/// trailing `take*` component, so writing anywhere else would break both.
pub(super) const TAKE_FOLDER: &str = "take0000";

/// What happened to one block.
#[derive(Debug, Clone)]
pub struct RecordedBlock {
    pub take_folder: PathBuf,
    /// Where the video ended up, once folded into the take folder.
    pub video: PathBuf,
    /// Wall-clock seconds between starting and stopping the recording.
    ///
    /// Close enough to the file's own duration on a clean stop — measured
    /// 4.3s against a 4.28s file — but **not** for a salvaged block, where the
    /// recording was cut off part way and the file is shorter than this by
    /// however long the failure took to notice. Measured: 11.0s reported
    /// against a 4.2s file. Check `salvaged` before trusting it as a duration.
    pub seconds: f64,
    /// Recovered from disk after the connection died, rather than handed over
    /// by a clean `StopRecord`. The file is playable but truncated, and its
    /// tail is damaged where the muxer was interrupted.
    pub salvaged: bool,
}

/// What ended a block's recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockEnd {
    /// The clip's own stop, or the batch's end.
    Stop,
    /// The demo stopped before the clip's `STOP_RECORD`: what OBS recorded
    /// isn't the whole clip.
    DemoStopped,
}

/// A clip OBS started recording after the clip's first frame (#1109): its take
/// is missing the clip's opening, by `late`.
#[derive(Debug, Clone, PartialEq)]
pub struct LateStart {
    pub take_folder: PathBuf,
    pub late: std::time::Duration,
}

/// How late OBS started against the clip's `START_RECORD` marker, if it did.
/// Both are when Studio read them, each a few ms after it happened (the
/// marker 5-40 ms, `docs/obs_alternate_capture.md`), so a few ms either way
/// is noise; with the game waiting for the recording, OBS starts a whole
/// lead-in ahead and this never comes close.
pub(crate) fn started_late(
    obs_started: std::time::Instant,
    clip_started: std::time::Instant,
) -> Option<std::time::Duration> {
    obs_started
        .checked_duration_since(clip_started)
        .filter(|d| !d.is_zero())
}

pub struct ObsSession {
    /// Shared with the cleanup guard so a cancel or crash can still stop a
    /// recording. `None` once the session has been shut down.
    client: Arc<Mutex<Option<ObsClient>>>,
    /// Kept for reconnection. OBS being closed or crashing mid-batch is a
    /// recoverable event — it comes back with the same address and password.
    cfg: ObsConfig,
    /// The width, height and frame rate OBS is set up for.
    size: (i32, i32, i32),
    /// The connection dropped since OBS was last set up, so OBS may have
    /// closed and come back with another scene: it is set up again before it
    /// records on (`make_sure_of_set_up`).
    set_up_due: bool,
    /// How long a dropped connection is tried again.
    pub(super) reconnect_within: Duration,
    /// The batch's Cancel, for a start waiting on OBS's last recording to
    /// finish (`ObsClient::start_record`), and for a reconnect.
    cancel: Arc<AtomicBool>,
    /// Set once the connection is gone and could not be re-established. The
    /// batch aborts on this rather than running to completion recording
    /// nothing, which is what it did before: every later block would fail its
    /// `SetRecordDirectory`, add a line to `skipped`, and the run would end
    /// looking successful with an empty take for every block.
    dead: bool,
    /// The clip whose stop found OBS gone may still be recording there.
    left_recording: bool,
    /// Why OBS refused to record, when it did (`client::START_REFUSED`), or
    /// couldn't be set up again. Ends the batch like `dead`, with this as the
    /// reason: every later block would be refused the same way, each with
    /// another error box in OBS, or record the wrong scene.
    refused: Option<String>,
    /// Where each clip records, and how far the batch has got in it.
    take_folders: TakeFolders,
    /// Destination folder of the recording in progress, if any.
    active: Option<PathBuf>,
    active_since: Option<std::time::Instant>,
    /// When OBS said the recording in progress started, until the clip's
    /// `START_RECORD` marker is held against it.
    obs_started: Option<RecordStarted>,
    /// How late OBS started the recording in progress, once its
    /// `START_RECORD` said so: kept in the take's state file at the stop.
    active_late_ms: Option<u64>,
    /// The recording in progress's lead-in when it is an odd one
    /// (`take_state::odd_lead_ms`), kept in the state file the same way.
    active_lead_ms: Option<u64>,
    /// Whether OBS's word that it records came promptly, so
    /// `active_lead_ms` counts from it (`ObsTakeState::lead_prompt`).
    active_lead_prompt: bool,
    /// The batch's use of the user's OBS: ending it puts their profile, scene
    /// and sound back, however the session goes away.
    loan: Option<Loan>,
    /// `(outputTotalFrames, outputSkippedFrames)` snapshotted at the moment
    /// the current block's recording started — `None` while no block is
    /// active, or if the snapshot itself failed (best-effort, see
    /// `ObsClient::output_frame_stats`). Diffed against a fresh read at
    /// `end_block` to report this specific block's dropped-frame rate,
    /// since the counters themselves are cumulative across the whole OBS
    /// process, not scoped to one recording.
    frame_stats_baseline: Option<(i64, i64)>,
    pub recorded: Vec<RecordedBlock>,
    pub skipped: Vec<String>,
    /// Take folders whose stop failed and that were salvaged (#2066), not
    /// yet handed over by `take_salvaged`.
    salvaged: Vec<PathBuf>,
    /// Take folders of the blocks whose start did not happen (#2271), not
    /// yet handed over by `take_unrecorded`.
    unrecorded: Vec<PathBuf>,
}

impl ObsSession {
    /// Connects, refuses if OBS is busy with something else, provisions (and
    /// switches into) dod-studio' own profile and scene, then checks the
    /// install.
    ///
    /// Fails loudly rather than degrading: every failure here otherwise
    /// produces a batch that runs to completion and captures nothing, which is
    /// the single worst outcome this path can have.
    pub fn start(
        cfg: &ObsConfig,
        take_folders: TakeFolders,
        game_width: i32,
        game_height: i32,
        capture_fps: i32,
        cancel: Arc<AtomicBool>,
    ) -> Result<(Self, ObsPreflight), ObsError> {
        let mut client = ObsClient::connect(&cfg.address(), &cfg.password)?;

        // Before anything below switches profile/scene — see
        // ObsClient::refuse_if_busy's own doc comment for why the ordering
        // matters.
        provision::refuse_if_busy(&mut client, &cfg.address(), &cancel)?;

        // From here every way out ends the loan, a failed start's included,
        // and OBS gets the user's setup back.
        let size = (game_width, game_height, capture_fps);
        let (loan, preflight) = provision::set_up(
            &mut client,
            (&cfg.address(), &cfg.password),
            size,
            cfg.recording_quality,
        )?;

        if !preflight.missing_requests.is_empty() {
            return Err(loan.give_back_after(ObsError::Request {
                request: preflight.missing_requests.join(", "),
                detail: format!(
                    "this OBS ({}) does not expose the requests the capture needs",
                    preflight.obs_version
                ),
            }));
        }

        // The window's own warning is logged with its toast.
        let shown = preflight.own_sound_heard.as_ref();
        for warning in preflight.warnings.iter().filter(|w| Some(*w) != shown) {
            log_markdown(&crate::messages::obs_preflight_warning(warning));
        }

        Ok((
            Self {
                client: Arc::new(Mutex::new(Some(client))),
                cfg: cfg.clone(),
                size,
                set_up_due: false,
                reconnect_within: RECONNECT_WITHIN,
                cancel,
                dead: false,
                left_recording: false,
                refused: None,
                take_folders,
                active: None,
                active_since: None,
                obs_started: None,
                active_late_ms: None,
                active_lead_ms: None,
                active_lead_prompt: false,
                loan: Some(loan),
                frame_stats_baseline: None,
                recorded: Vec::new(),
                skipped: Vec::new(),
                salvaged: Vec::new(),
                unrecorded: Vec::new(),
            },
            preflight,
        ))
    }

    /// Handle shared with `CaptureCleanupGuard` so a cancel, a crashed game or
    /// a finished batch can stop a recording.
    ///
    /// Not a panic, despite what a `Drop` normally buys: release builds set
    /// `panic = "abort"`, so nothing unwinds and no destructor runs. That gap,
    /// together with a hard kill and a power cut, is what `obs::recover`
    /// exists to clean up on the next start.
    pub fn stop_handle(&self) -> Arc<Mutex<Option<ObsClient>>> {
        Arc::clone(&self.client)
    }

    /// The take folders whose stop failed since the last call, each salvaged
    /// as a partial take (#2066). Asked after every `on_marker` and after
    /// `finish`, so the batch hears of a clip's salvage before the clip's
    /// `STOP_RECORD` reaches anything else.
    pub fn take_salvaged(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.salvaged)
    }

    /// The take folders of the blocks whose start did not happen since the
    /// last call (#2271): nothing was recorded for their clips, which play
    /// on unrecorded or end the batch, so whatever their folders hold is not
    /// their recording. Asked after every `on_marker`, like `take_salvaged`.
    pub fn take_unrecorded(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.unrecorded)
    }

    /// Feeds one console-log marker in.
    ///
    /// Markers that are not stage boundaries are ignored, so breadcrumbs and
    /// custom-command echoes cost nothing. Returns the clip OBS started
    /// recording late, at that clip's `START_RECORD`.
    pub fn on_marker(&mut self, marker: &Marker) -> Option<LateStart> {
        self.take_folders.on_marker(marker);
        match marker.kind {
            k if k == TRIGGER_MARKER => self.begin_block(),
            k if k == STOP_MARKER => self.end_block(BlockEnd::Stop),
            MarkerKind::BatchComplete => self.end_block(BlockEnd::Stop),
            // The demo stopped mid-clip, so no `STOP_RECORD` comes: without
            // this OBS records the menu and the next demo's load until the
            // next clip's trigger.
            MarkerKind::Other if self.take_folders.says_demo_skipped(marker) => {
                self.end_block(BlockEnd::DemoStopped);
            }
            MarkerKind::StartRecord => return self.check_start(marker.at),
            _ => {}
        }
        None
    }

    /// The clip's first frame came at `clip_started`: did OBS start after it?
    /// The safety net under the game's wait for the recording (#1109), for a
    /// hook DLL without the wait, a patched batch, or a wait that timed out.
    fn check_start(&mut self, clip_started: std::time::Instant) -> Option<LateStart> {
        let obs_started = self.obs_started.take()?;
        let Some(late) = started_late(obs_started.at, clip_started) else {
            self.active_lead_ms = take_state::odd_lead_ms(obs_started.earliest, clip_started);
            self.active_lead_prompt =
                self.active_lead_ms.is_some() && obs_started.earliest == obs_started.at;
            return None;
        };
        let take_folder = take_folder_of(self.active.as_ref()?);
        let late_ms = late.as_millis() as u64;
        self.active_late_ms = Some(late_ms);
        take_state::save(
            &take_folder,
            ObsTakeState {
                recording: true,
                frozen_ms: None,
                started_late_ms: Some(late_ms),
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                cut_by_demo_end: false,
                lead_ms: None,
                lead_prompt: false,
                ran_on_ms: None,
            },
        );
        log_markdown(&crate::messages::obs_started_late(
            late.as_millis(),
            take_folder.display(),
        ));
        Some(LateStart { take_folder, late })
    }

    fn begin_block(&mut self) {
        if self.active.is_some() {
            // A second trigger with a recording already running means the last
            // clip's STOP_RECORD never came: its demo stopped mid-clip, and no
            // word of that came either (a patched batch has none). Closing the
            // current one first is the only way the next block gets its own
            // file rather than being appended to its predecessor.
            log_markdown(crate::messages::OBS_BLOCK_STARTED_WHILE_RECORDING);
            self.end_block(BlockEnd::DemoStopped);
        }
        // The batch is ending: the game may be gone already, and the clip
        // reads as not reached.
        if self.is_dead() {
            return;
        }
        let take_folder = match self.take_folders.take_next() {
            Ok(folder) => folder,
            Err(place) => {
                self.skipped
                    .push(format!("block {place} has no planned take folder"));
                return;
            }
        };

        let dest = take_folder.join(TAKE_FOLDER).join(STREAM_FOLDER);
        if let Err(e) = std::fs::create_dir_all(&dest) {
            self.skipped
                .push(format!("could not create {}: {e}", dest.display()));
            self.note_unrecorded(take_folder);
            return;
        }

        // One reconnect (`connect_again`, which gives OBS some seconds to be
        // back) and one retry before giving up: OBS being closed or
        // crashing between blocks is survivable, and a batch has minutes of
        // fast-forward in it during which it can plausibly come back.
        let begun = match self.try_begin(&dest) {
            // A retry cancelled, or with an OBS that can't be set up again, is
            // reported as that; any other failed retry by what went wrong
            // first.
            Err(e) if e.is_transport() && self.reconnect() => {
                self.try_begin(&dest).map_err(|retry| match retry {
                    ObsError::Cancelled | ObsError::NotSetUpAgain(_) => retry,
                    _ => e,
                })
            }
            first => first,
        };
        let started = match begun {
            Ok(started) => started,
            Err(e) => {
                self.note_start_failure(&e);
                // A Cancel during the start is the user's: the clip reads as
                // not reached, as before #2271, not as one OBS didn't record.
                if !matches!(e, ObsError::Cancelled) {
                    self.note_unrecorded(take_folder);
                }
                return;
            }
        };

        if let Some(waited) = started
            .waited_for_previous
            .filter(|w| *w >= SETTLE_WAIT_WORTH_LOGGING)
        {
            log_markdown(&crate::messages::obs_waited_for_previous_stop(
                waited.as_millis(),
            ));
        }
        self.obs_started = Some(started);
        self.active_late_ms = None;
        self.active_lead_ms = None;
        self.active_lead_prompt = false;
        // Until the stop: a catch-up after Studio closed mid-clip finds it
        // and knows nobody stopped this recording (#20).
        take_state::save(
            &take_folder,
            ObsTakeState {
                recording: true,
                frozen_ms: None,
                started_late_ms: None,
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                cut_by_demo_end: false,
                lead_ms: None,
                lead_prompt: false,
                ran_on_ms: None,
            },
        );
        self.active = Some(dest);
        self.active_since = Some(std::time::Instant::now());
        // Best-effort, and deliberately after start_record rather than
        // before: a slow/failed stats fetch must never delay or block the
        // actual recording starting.
        self.frame_stats_baseline = {
            let mut guard = lock_or_recover(&self.client);
            guard.as_mut().and_then(|c| c.output_frame_stats())
        };
    }

    /// Hands `take_folder`'s clip over as unrecorded (#2271) and says so in
    /// its block folder, best-effort, for a catch-up after Studio closed
    /// mid-batch, which has only the disk (`take_state`).
    fn note_unrecorded(&mut self, take_folder: PathBuf) {
        take_state::save(
            &take_folder,
            ObsTakeState {
                not_recorded: true,
                ..ObsTakeState::default()
            },
        );
        self.unrecorded.push(take_folder);
    }

    // Split out so `begin_block` can run it twice around a reconnect without
    // holding the client lock across the retry.
    fn try_begin(&mut self, dest: &Path) -> Result<RecordStarted, ObsError> {
        self.make_sure_of_set_up()?;
        let mut guard = lock_or_recover(&self.client);
        let client = guard
            .as_mut()
            .ok_or_else(|| ObsError::Transport(crate::messages::NOT_CONNECTED_TO_OBS.into()))?;
        // Pointing OBS at the destination before recording (`start_record`
        // does, once OBS's last recording has finished) is what makes the
        // later move a rename rather than a cross-drive copy, and it is what
        // keeps blocks routed across the export pool.
        client.start_record(&dest.to_string_lossy(), &self.cancel)
    }

    /// Sets OBS up again when the connection has dropped since it was last
    /// done, at a clip's start or end alike. Not at the reconnect itself: a
    /// clip may still be recording then, and after the last one there is
    /// nothing left to set OBS up for.
    fn make_sure_of_set_up(&mut self) -> Result<(), ObsError> {
        let Some(loan) = self.loan.as_mut().filter(|_| self.set_up_due) else {
            return Ok(());
        };
        let mut guard = lock_or_recover(&self.client);
        let client = guard
            .as_mut()
            .ok_or_else(|| ObsError::Transport(crate::messages::NOT_CONNECTED_TO_OBS.into()))?;
        let quality = self.cfg.recording_quality;
        let sound_heard = provision::set_up_again(client, loan, self.size, quality, &self.cancel)
            .map_err(|e| {
            if e.is_transport() || matches!(e, ObsError::Cancelled) {
                return e;
            }
            ObsError::NotSetUpAgain(e.to_string())
        })?;
        self.set_up_due = false;
        log_markdown(&crate::messages::obs_setup::set_up_again(
            sound_heard.as_deref(),
        ));
        Ok(())
    }

    fn end_block(&mut self, end: BlockEnd) {
        let Some(dest) = self.active.take() else {
            return;
        };
        self.obs_started = None;
        // Written once the stop below has answered, not before: until then
        // the state on disk still says `recording`, so a Studio that closes
        // while a failing stop waits out its timeout leaves a take the
        // catch-up names partial ("still recording when DoD Studio closed"),
        // never one that reads whole (#2066). A close during a stop that
        // would have succeeded is named partial too: a recapture, never a
        // cut-off clip counted whole.
        let stopped = ObsTakeState {
            recording: false,
            frozen_ms: None,
            started_late_ms: self.active_late_ms.take(),
            salvaged: false,
            not_recorded: false,
            cut_by_batch_end: false,
            cut_by_demo_end: end == BlockEnd::DemoStopped,
            lead_ms: self.active_lead_ms.take(),
            lead_prompt: std::mem::take(&mut self.active_lead_prompt),
            ran_on_ms: None,
        };
        if stopped.cut_by_demo_end {
            log_markdown(&crate::messages::obs_clip_cut_by_demo_end(
                take_folder_of(&dest).display(),
            ));
        }
        let seconds = self
            .active_since
            .take()
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);

        let path = match self.stop_with_retry(&dest) {
            Ok(StoppedClip { file, ran_on }) => {
                // Studio has seen this recording end: only a late start, an
                // odd lead-in or a late stop is left to say.
                let take_folder = take_folder_of(&dest);
                take_state::save(
                    &take_folder,
                    ObsTakeState {
                        ran_on_ms: ran_on.map(|late| late.as_millis() as u64),
                        ..stopped
                    },
                );
                if let Some(late) = ran_on {
                    log_markdown(&crate::messages::obs_clip_runs_on(
                        take_folder.display(),
                        late.as_secs_f64(),
                    ));
                }
                file
            }
            Err(e) => {
                self.left_recording = self.dead;
                // Whatever is on disk ends where OBS's recording did, not at
                // the clip's end: a partial take (#2066). Said before the
                // salvage, so a file the fold leaves under OBS's own name
                // counts as partial too; in memory for the batch watching
                // (`take_salvaged`), since the fault that failed the stop
                // (a full or vanished capture drive) can fail this write
                // too, and in the take's state file for a catch-up.
                self.salvaged.push(take_folder_of(&dest));
                take_state::save(
                    &take_folder_of(&dest),
                    ObsTakeState {
                        salvaged: true,
                        ..stopped
                    },
                );
                // The recording is gone but its bytes may not be: OBS writes
                // into `dest` from the moment it starts, so whatever is in
                // there is this block's. Salvaging it beats leaving a file the
                // scanner cannot see, which is what the timestamped name means
                // — `stream_video_path` matches `video.<ext>` and nothing else.
                match salvage_orphan(&dest) {
                    Some(video) => {
                        // Measured against a real killed-mid-recording MP4:
                        // the file plays, decodes to the point OBS died, and
                        // reports "partial file" with a broken audio frame at
                        // the very end. Truncated, not destroyed — so the
                        // wording promises recovery, not integrity.
                        log_markdown(&crate::messages::obs_stop_failed_salvaged(
                            &e,
                            video.display(),
                        ));
                        let take_folder = take_folder_of(&dest);
                        self.recorded.push(RecordedBlock {
                            take_folder,
                            video,
                            seconds,
                            salvaged: true,
                        });
                    }
                    None => self
                        .skipped
                        .push(format!("OBS failed to stop recording: {e}")),
                }
                return;
            }
        };

        self.warn_if_frames_dropped();

        match fold_into_take(&path, &dest) {
            Ok(video) => {
                let take_folder = take_folder_of(&dest);
                self.recorded.push(RecordedBlock {
                    take_folder,
                    video,
                    seconds,
                    salvaged: false,
                });
            }
            Err(e) => self.skipped.push(e),
        }
    }

    /// Fraction of a block's own output frames OBS had to skip before this
    /// is worth interrupting the user over — occasional single-frame drops
    /// are normal on real hardware and not what this is for. The confirmed
    /// real case (2560x1440 @ 300fps against an encoder that could sustain
    /// neither) was 98.5%; 5% is a conservative floor well below "quality
    /// nobody would notice" and well above "the recording ran the machine
    /// out of the encoding headroom it needed."
    const FRAME_DROP_WARNING_THRESHOLD: f64 = 0.05;

    /// Diffs `frame_stats_baseline` against a fresh read to report how many
    /// of *this block's* output frames OBS had to skip due to encoding lag
    /// — the counters `ObsClient::output_frame_stats` reads are cumulative
    /// for the whole OBS process, not scoped to one recording, which is why
    /// this needs a before/after pair rather than a single read.
    ///
    /// Best-effort like the baseline snapshot: a missing baseline (the
    /// snapshot at `begin_block` failed) or a failed fresh read here just
    /// skips the check silently rather than blocking anything — this is
    /// advisory, not a correctness gate.
    fn warn_if_frames_dropped(&mut self) {
        let Some((base_total, base_skipped)) = self.frame_stats_baseline.take() else {
            return;
        };
        let current = {
            let mut guard = lock_or_recover(&self.client);
            guard.as_mut().and_then(|c| c.output_frame_stats())
        };
        let Some((total, skipped)) = current else {
            return;
        };

        let total_delta = total - base_total;
        let skipped_delta = skipped - base_skipped;
        if total_delta <= 0 || skipped_delta <= 0 {
            return;
        }
        let rate = skipped_delta as f64 / total_delta as f64;
        if rate < Self::FRAME_DROP_WARNING_THRESHOLD {
            return;
        }
        // Scaled to the rate (#172): 10% is a visible stutter, not a clip
        // "missing most of its motion".
        let effect = if rate >= 0.5 {
            "the recorded clip is missing most of its motion"
        } else if rate >= 0.2 {
            "the recorded clip is visibly choppy"
        } else {
            "the recorded clip stutters"
        };
        log_markdown(&crate::messages::obs_frames_dropped(
            skipped_delta,
            total_delta,
            rate * 100.0,
            effect,
        ));
    }

    /// Stops the recording into `dest` and gives its file. A dropped
    /// connection gets one reconnect and one more try (`stop_again`), as at
    /// a clip's start; the session is dead when that finds no OBS either.
    /// A failed retry is reported by what went wrong first.
    fn stop_with_retry(&mut self, dest: &Path) -> Result<StoppedClip, ObsError> {
        let asked = std::time::Instant::now();
        let first = match self.try_stop() {
            Err(e) if e.is_transport() => e,
            answered => {
                return answered.map(|file| StoppedClip {
                    file: PathBuf::from(file),
                    ran_on: None,
                });
            }
        };
        if !self.reconnect() {
            return Err(first);
        }
        let again = match lock_or_recover(&self.client).as_mut() {
            Some(client) => stop_again(client, dest, asked),
            None => return Err(first),
        };
        if again.as_ref().is_err_and(ObsError::is_transport) {
            self.dead = true;
        }
        again.ok().flatten().ok_or(first)
    }

    fn try_stop(&self) -> Result<String, ObsError> {
        let mut guard = lock_or_recover(&self.client);
        let client = guard
            .as_mut()
            .ok_or_else(|| ObsError::Transport(crate::messages::NOT_CONNECTED_TO_OBS.into()))?;
        client.stop_record()
    }

    /// True once the connection is gone and could not be re-established.
    ///
    /// The engine polls this and aborts the batch. Continuing would mean
    /// playing the demo to the end capturing nothing, then reporting success.
    pub fn is_dead(&self) -> bool {
        self.dead || self.refused.is_some()
    }

    /// The batch's last word when OBS is gone for good. Gone with a clip's
    /// recording running, its stop never answered, OBS may record on.
    pub fn lost_reason(&self) -> &'static str {
        if self.left_recording {
            crate::messages::OBS_LOST_WHILE_RECORDING_REASON
        } else {
            crate::messages::OBS_LOST_REASON
        }
    }

    /// Whether a block's recording is running. False after a block whose
    /// start failed, which records nothing (#2071). Not
    /// `ObsClient::is_recording`, which asks OBS.
    fn has_active_block(&self) -> bool {
        self.active.is_some()
    }

    /// The activity-log line for the go-ahead the game got after waiting
    /// `waited` for this clip's start. Read in the pass that ran the start, so
    /// it describes that clip. The line says "Recording" only while a block
    /// records; after a start that did not happen it says whether the game
    /// plays on unrecorded or the batch ends there (a Cancel, or OBS lost or
    /// refusing), without blaming OBS, since the start can fail on Studio's
    /// side too (#2071).
    pub fn go_ahead_line(&self, waited: std::time::Duration) -> String {
        let waited_ms = waited.as_millis();
        if self.has_active_block() {
            crate::messages::obs_recording_game_waited(waited_ms)
        } else if self.is_dead() || self.cancel.load(Ordering::Relaxed) {
            crate::messages::obs_not_recording_batch_ends(waited_ms)
        } else {
            crate::messages::obs_not_recording_game_plays_on(waited_ms)
        }
    }

    /// A session whose OBS went away and couldn't be reached again, for the
    /// capture engine's tests of how a batch ends on that.
    #[cfg(test)]
    pub(crate) fn lost_for_tests() -> Self {
        Self {
            client: Arc::new(Mutex::new(None)),
            cfg: ObsConfig::default(),
            size: (1280, 720, 120),
            set_up_due: false,
            reconnect_within: Duration::ZERO,
            cancel: Arc::new(AtomicBool::new(false)),
            dead: true,
            left_recording: false,
            refused: None,
            take_folders: TakeFolders::default(),
            active: None,
            active_since: None,
            obs_started: None,
            active_late_ms: None,
            active_lead_ms: None,
            active_lead_prompt: false,
            loan: None,
            frame_stats_baseline: None,
            recorded: Vec::new(),
            skipped: Vec::new(),
            salvaged: Vec::new(),
            unrecorded: Vec::new(),
        }
    }

    /// Why OBS refused to start recording, when that is what ended the batch.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// A start that failed. A cancel is the user's, not OBS failing, so it
    /// is logged and goes on no list of OBS problems.
    fn note_start_failure(&mut self, e: &ObsError) {
        if matches!(e, ObsError::Cancelled) {
            log_markdown(crate::messages::OBS_START_CANCELLED_LOG);
            return;
        }
        self.note_failure(format!("OBS failed to start recording: {e}"), e);
    }

    fn note_failure(&mut self, message: String, e: &ObsError) {
        let refused_start =
            matches!(e, ObsError::Request { request, .. } if request == "StartRecord");
        if refused_start || matches!(e, ObsError::NotSetUpAgain(_)) {
            self.refused = Some(e.to_string());
        }
        self.skipped.push(message);
        if e.is_transport() {
            self.dead = true;
        }
    }

    fn reconnect(&mut self) -> bool {
        // Closed first: OBS's server can't come back before that, and the
        // cleanup guard must not send `StopRecord` down a dead socket.
        *lock_or_recover(&self.client) = None;
        let tried = std::time::Instant::now();
        let fresh = connect_again(&self.cfg, self.reconnect_within, &self.cancel);
        let Ok(client) = fresh else {
            self.dead = true;
            return false;
        };
        *lock_or_recover(&self.client) = Some(client);
        self.set_up_due = true;
        log_markdown(&crate::messages::obs_setup::reconnected(tried.elapsed()));
        true
    }

    /// Stops anything still recording and gives the user their own OBS setup
    /// back ([`Loan`]). Gives the warning for the user when that has to wait.
    pub fn finish(&mut self) -> Option<String> {
        self.end_block(BlockEnd::Stop);
        *lock_or_recover(&self.client) = None;
        self.loan.take()?.give_back()
    }
}

#[cfg(test)]
impl ObsSession {
    /// A session about to record `demos`, each one's take folders in order,
    /// with no OBS connection and nothing recording.
    pub(crate) fn planned_for_test(demos: Vec<Vec<PathBuf>>) -> Self {
        ObsSession {
            take_folders: TakeFolders::by_demo(demos),
            active: None,
            active_since: None,
            obs_started: None,
            ..Self::recording_for_test(Path::new("unused"), std::time::Instant::now())
        }
    }

    /// A session connected to the OBS of `cfg` and recording into `dest`
    /// since `obs_started`, with the clips of `next` still to come.
    pub(super) fn recording_over_for_test(
        cfg: ObsConfig,
        dest: &Path,
        obs_started: std::time::Instant,
        next: Vec<Vec<PathBuf>>,
    ) -> Self {
        let client = ObsClient::connect(&cfg.address(), &cfg.password).unwrap();
        ObsSession {
            client: Arc::new(Mutex::new(Some(client))),
            cfg,
            take_folders: TakeFolders::by_demo(next),
            ..Self::recording_for_test(dest, obs_started)
        }
    }

    /// A session recording into `dest` since `obs_started`, with no OBS
    /// connection and none to be had (nothing listens on port 1): its stop
    /// fails, as it does once OBS is gone.
    pub(crate) fn recording_for_test(dest: &Path, obs_started: std::time::Instant) -> Self {
        ObsSession {
            client: Arc::new(Mutex::new(None)),
            cfg: ObsConfig {
                port: 1,
                ..ObsConfig::default()
            },
            size: (1280, 720, 120),
            set_up_due: false,
            reconnect_within: Duration::ZERO,
            cancel: Arc::new(AtomicBool::new(false)),
            dead: false,
            left_recording: false,
            refused: None,
            take_folders: TakeFolders::default(),
            active: Some(dest.to_path_buf()),
            active_since: Some(obs_started),
            obs_started: Some(RecordStarted {
                at: obs_started,
                earliest: obs_started,
                waited_for_previous: None,
            }),
            active_late_ms: None,
            active_lead_ms: None,
            active_lead_prompt: false,
            loan: None,
            frame_stats_baseline: None,
            recorded: Vec::new(),
            skipped: Vec::new(),
            salvaged: Vec::new(),
            unrecorded: Vec::new(),
        }
    }
}

/// The take folder two levels above a `<take>/take0000/all` stream folder.
fn take_folder_of(dest: &Path) -> PathBuf {
    dest.parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dest.to_path_buf())
}

/// How many times to retry folding a finished recording into place, and how
/// long to wait between attempts — six seconds in total.
///
/// Sized against the observed failure rather than a guess: a rename four
/// seconds after `StopRecord` returned was still refused. The cost of waiting
/// too long is a delay on a path that is already between clips; the cost of
/// giving up too early is a lost block.
const FOLD_RETRY_ATTEMPTS: u32 = 60;
const FOLD_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(100);

/// Containers OBS can be configured to write. Kept in step with the scanner's
/// `VIDEO_EXTENSIONS` — this list may be wider, never narrower, because a file
/// salvaged under a name the scanner cannot resolve helps nobody.
const ORPHAN_VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "mov", "avi"];

/// Folds whatever video OBS left in a block's own folder into `video.<ext>`.
///
/// Only ever called against a folder `SetRecordDirectory` pointed at for this
/// block, so anything video-shaped inside it is this block's output — there is
/// no ambiguity to resolve. Used when the connection dies before `StopRecord`
/// can report the filename.
fn salvage_orphan(dest: &Path) -> Option<PathBuf> {
    let modified = |path: &PathBuf| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let newest = orphan_videos(dest).into_iter().max_by_key(modified)?;
    fold_into_take(&newest, dest).ok()
}

/// The videos in a block's own folder that still have the name OBS gave them.
pub(super) fn orphan_videos(dest: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dest) else {
        return Vec::new();
    };
    let is_orphan = |path: &PathBuf| {
        let is_video = path.extension().is_some_and(|ext| {
            let ext = ext.to_string_lossy().to_lowercase();
            ORPHAN_VIDEO_EXTENSIONS.contains(&ext.as_str())
        });
        // `video`: already folded — a previous block's output, or a retry.
        is_video && path.is_file() && path.file_stem().is_some_and(|s| s != "video")
    };
    let paths = entries.flatten().map(|entry| entry.path());
    paths.filter(is_orphan).collect()
}

/// Renames OBS's output into the stream folder as `video.<ext>`.
///
/// The extension is kept from whatever OBS wrote rather than forced: the
/// container is the user's setting, the scanner matches `video.*` by
/// extension, and renaming an MP4 to `.avi` would produce a file that lies
/// about itself to every tool downstream.
pub(super) fn fold_into_take(recorded: &Path, dest: &Path) -> Result<PathBuf, String> {
    if !recorded.is_file() {
        return Err(crate::messages::obs_reported_file_missing(
            recorded.display(),
        ));
    }
    let ext = recorded
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "mp4".to_string());
    let target = dest.join(format!("video.{ext}"));
    if target == recorded {
        return Ok(target);
    }
    let mut last = match std::fs::rename(recorded, &target) {
        Ok(()) => return Ok(target),
        Err(e) => e,
    };
    // OBS reporting the recording stopped is not the same event as its muxer
    // closing the file handle, and renaming into that gap fails with a sharing
    // violation (os error 32). Measured 2026-08-28: `StopRecord` returned, the
    // rename went in four seconds later, and Windows still refused it — which
    // lost the block, because a file left under OBS's timestamped name is
    // invisible to `stream_video_path`.
    //
    // Retried rather than pre-waited: the delay is not a constant to guess at,
    // and a fixed sleep would be both too long for the common case and too
    // short for a slow disk finishing a large file.
    for _ in 0..FOLD_RETRY_ATTEMPTS {
        std::thread::sleep(FOLD_RETRY_DELAY);
        match std::fs::rename(recorded, &target) {
            Ok(()) => return Ok(target),
            Err(e) => last = e,
        }
    }
    Err(crate::messages::could_not_move_after_retries(
        recorded.display(),
        target.display(),
        FOLD_RETRY_ATTEMPTS as f64 * FOLD_RETRY_DELAY.as_secs_f64(),
        last,
    ))
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
