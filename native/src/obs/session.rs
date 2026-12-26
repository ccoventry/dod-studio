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

use crate::log_markdown;
use crate::patch::ObsConfig;

use super::client::{ObsClient, ObsError, ObsPreflight, RecordStarted, SETTLE_WAIT_WORTH_LOGGING};
use super::log_tail::{Marker, MarkerKind};
use super::provision;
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
    /// The batch's Cancel, for a start waiting on OBS's last recording to
    /// finish (`ObsClient::start_record`).
    cancel: Arc<AtomicBool>,
    /// Set once the connection is gone and could not be re-established. The
    /// batch aborts on this rather than running to completion recording
    /// nothing, which is what it did before: every later block would fail its
    /// `SetRecordDirectory`, add a line to `skipped`, and the run would end
    /// looking successful with an empty take for every block.
    dead: bool,
    /// Why OBS refused to record, when it did (`client::START_REFUSED`). Ends
    /// the batch like `dead`, with this as the reason: every later block
    /// would be refused the same way, each with another error box in OBS.
    refused: Option<String>,
    /// Block take folders in the order the batch will record them — the same
    /// flattened order the capture manifest uses.
    take_folders: Vec<PathBuf>,
    next_block: usize,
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
    /// Scene that was active before the batch switched away, to restore.
    previous_scene: Option<String>,
    /// Profile that was active before the batch switched away, to restore.
    previous_profile: Option<String>,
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
        take_folders: Vec<PathBuf>,
        game_width: i32,
        game_height: i32,
        capture_fps: i32,
        cancel: Arc<AtomicBool>,
    ) -> Result<(Self, ObsPreflight), ObsError> {
        let mut client = ObsClient::connect(&cfg.address(), &cfg.password)?;

        // Before anything below switches profile/scene — see
        // ObsClient::refuse_if_busy's own doc comment for why the ordering
        // matters.
        if let Some(waited) = client
            .refuse_if_busy(&cancel)?
            .filter(|w| *w >= SETTLE_WAIT_WORTH_LOGGING)
        {
            log_markdown(&crate::messages::obs_waited_before_batch(
                waited.as_millis(),
            ));
        }

        // Provisioning switches profile before checking the rest of the
        // install, deliberately: a profile bundles Video settings (canvas/
        // output resolution, FPS), so switching it changes exactly what
        // preflight is about to validate. It also hands back whatever was
        // active before the switch, captured at the one moment that's
        // knowable — after this call, "current" already reads back as
        // dod-studio' own profile/scene.
        let provision::ProvisionResult {
            previous_profile,
            previous_scene,
        } = provision::ensure_dod_studio_setup(
            &mut client,
            game_width,
            game_height,
            capture_fps,
            1,
            cfg.recording_quality,
        )?;

        let preflight = client.preflight(game_width, game_height)?;

        if !preflight.missing_requests.is_empty() {
            return Err(ObsError::Request {
                request: preflight.missing_requests.join(", "),
                detail: format!(
                    "this OBS ({}) does not expose the requests the capture needs",
                    preflight.obs_version
                ),
            });
        }

        for warning in &preflight.warnings {
            log_markdown(&crate::messages::obs_preflight_warning(warning));
        }

        Ok((
            Self {
                client: Arc::new(Mutex::new(Some(client))),
                cfg: cfg.clone(),
                cancel,
                dead: false,
                refused: None,
                take_folders,
                next_block: 0,
                active: None,
                active_since: None,
                obs_started: None,
                active_late_ms: None,
                active_lead_ms: None,
                active_lead_prompt: false,
                previous_scene,
                previous_profile,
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
        match marker.kind {
            k if k == TRIGGER_MARKER => self.begin_block(),
            k if k == STOP_MARKER => self.end_block(),
            MarkerKind::BatchComplete => self.end_block(),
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
                started_late_ms: Some(late_ms),
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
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
            // A second trigger with a recording already running means a
            // STOP_RECORD was missed. Closing the current one first is the only
            // way the next block gets its own file rather than being appended
            // to its predecessor.
            log_markdown(crate::messages::OBS_BLOCK_STARTED_WHILE_RECORDING);
            self.end_block();
        }
        let Some(take_folder) = self.take_folders.get(self.next_block).cloned() else {
            self.skipped.push(format!(
                "block {} has no planned take folder",
                self.next_block
            ));
            return;
        };
        self.next_block += 1;

        let dest = take_folder.join(TAKE_FOLDER).join(STREAM_FOLDER);
        if let Err(e) = std::fs::create_dir_all(&dest) {
            self.skipped
                .push(format!("could not create {}: {e}", dest.display()));
            self.note_unrecorded(take_folder);
            return;
        }

        // One reconnect and one retry before giving up: OBS being closed or
        // crashing between blocks is survivable, and a batch has minutes of
        // fast-forward in it during which it can plausibly come back.
        let begun = match self.try_begin(&dest) {
            // A retry cancelled is reported as the cancel; any other failed
            // retry by what went wrong first.
            Err(e) if e.is_transport() && self.reconnect() => {
                self.try_begin(&dest).map_err(|retry| match retry {
                    ObsError::Cancelled => retry,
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
                started_late_ms: None,
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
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
    fn try_begin(&self, dest: &Path) -> Result<RecordStarted, ObsError> {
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

    fn end_block(&mut self) {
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
            started_late_ms: self.active_late_ms.take(),
            salvaged: false,
            not_recorded: false,
            cut_by_batch_end: false,
            lead_ms: self.active_lead_ms.take(),
            lead_prompt: std::mem::take(&mut self.active_lead_prompt),
        };
        let seconds = self
            .active_since
            .take()
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);

        let path = match self.try_stop() {
            Ok(p) => {
                // Studio has seen this recording end: only a late start or an
                // odd lead-in is left to say.
                take_state::save(&take_folder_of(&dest), stopped);
                p
            }
            Err(e) => {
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
                if e.is_transport() {
                    self.dead = true;
                }
                return;
            }
        };

        self.warn_if_frames_dropped();

        match fold_into_take(Path::new(&path), &dest) {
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
            cancel: Arc::new(AtomicBool::new(false)),
            dead: true,
            refused: None,
            take_folders: Vec::new(),
            next_block: 0,
            active: None,
            active_since: None,
            obs_started: None,
            active_late_ms: None,
            active_lead_ms: None,
            active_lead_prompt: false,
            previous_scene: None,
            previous_profile: None,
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
        if matches!(e, ObsError::Request { request, .. } if request == "StartRecord") {
            self.refused = Some(e.to_string());
        }
        self.skipped.push(message);
        if e.is_transport() {
            self.dead = true;
        }
    }

    fn reconnect(&mut self) -> bool {
        let fresh = ObsClient::connect(&self.cfg.address(), &self.cfg.password);
        let ok = {
            let mut guard = lock_or_recover(&self.client);
            match fresh {
                Ok(client) => {
                    *guard = Some(client);
                    true
                }
                Err(_) => {
                    // Drop the dead socket so the cleanup guard does not try to
                    // send `StopRecord` down it on the way out.
                    *guard = None;
                    false
                }
            }
        };
        if ok {
            log_markdown(crate::messages::OBS_RECONNECTED);
        } else {
            self.dead = true;
        }
        ok
    }

    /// Stops anything still recording and restores the previous scene/profile.
    pub fn finish(&mut self) {
        self.end_block();
        let mut guard = lock_or_recover(&self.client);
        if let Some(client) = guard.as_mut() {
            if let Some(scene) = self.previous_scene.take()
                && !scene.is_empty()
            {
                let _ = client.set_scene(&scene);
            }
            if let Some(profile) = self.previous_profile.take()
                && !profile.is_empty()
            {
                let _ = client.set_profile(&profile);
            }
        }
        *guard = None;
    }
}

#[cfg(test)]
impl ObsSession {
    /// A session about to record `take_folders` in order, with no OBS
    /// connection and nothing recording.
    pub(crate) fn planned_for_test(take_folders: Vec<PathBuf>) -> Self {
        ObsSession {
            take_folders,
            next_block: 0,
            active: None,
            active_since: None,
            obs_started: None,
            ..Self::recording_for_test(Path::new("unused"), std::time::Instant::now())
        }
    }

    /// A session recording into `dest` since `obs_started`, with no OBS
    /// connection: its stop fails, as it does once OBS's recording ended.
    pub(crate) fn recording_for_test(dest: &Path, obs_started: std::time::Instant) -> Self {
        ObsSession {
            client: Arc::new(Mutex::new(None)),
            cfg: ObsConfig::default(),
            cancel: Arc::new(AtomicBool::new(false)),
            dead: false,
            refused: None,
            take_folders: Vec::new(),
            next_block: 1,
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
            previous_scene: None,
            previous_profile: None,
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
    let entries = std::fs::read_dir(dest).ok()?;
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        if !ORPHAN_VIDEO_EXTENSIONS.contains(&ext.as_str()) {
            continue;
        }
        if path.file_stem().is_some_and(|s| s == "video") {
            // Already folded — a previous block's output, or a retry.
            continue;
        }
        let modified = entry.metadata().ok()?.modified().ok()?;
        if newest.as_ref().is_none_or(|(t, _)| modified > *t) {
            newest = Some((modified, path));
        }
    }
    let (_, path) = newest?;
    fold_into_take(&path, dest).ok()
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
mod tests {
    use super::super::fake_obs::{FakeObs, Reply};
    use super::*;
    use crate::test_support::Scratch;

    fn scratch(name: &str) -> Scratch {
        Scratch::new(format_args!("obs_{name}"))
    }

    /// The layout is load-bearing: the scanner, `take_key` and the renderer all
    /// key off `<take>/take0000/<stream>/video.*`.
    #[test]
    fn folds_a_recording_into_the_stream_folder() {
        let root = scratch("fold");
        let dest = root
            .join("dodstudio_chain_01_b0")
            .join(TAKE_FOLDER)
            .join(STREAM_FOLDER);
        std::fs::create_dir_all(&dest).unwrap();
        let recorded = dest.join("2026-08-28 03-26-01.mp4");
        std::fs::write(&recorded, b"x").unwrap();

        let out = fold_into_take(&recorded, &dest).unwrap();
        assert_eq!(out.file_name().unwrap(), "video.mp4");
        assert!(out.is_file());
        assert!(!recorded.exists(), "the original name should be gone");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The container is the user's setting. Renaming an MKV to `.avi` would
    /// make it lie to every tool that reads it afterwards.
    #[test]
    fn keeps_the_container_extension_obs_actually_wrote() {
        let root = scratch("ext");
        let dest = root.join("b0").join(TAKE_FOLDER).join(STREAM_FOLDER);
        std::fs::create_dir_all(&dest).unwrap();
        for (name, want) in [("a.mkv", "video.mkv"), ("b.AVI", "video.avi")] {
            let rec = dest.join(name);
            std::fs::write(&rec, b"x").unwrap();
            let out = fold_into_take(&rec, &dest).unwrap();
            assert_eq!(out.file_name().unwrap(), want);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    fn session_recording(dest: &Path, obs_started: std::time::Instant) -> ObsSession {
        ObsSession::recording_for_test(dest, obs_started)
    }

    /// A start whose wait for OBS's last recording ran out ends the batch,
    /// with why (#2027): the session ends it only on a refused
    /// `StartRecord`, so this pins the wait's error to that.
    #[test]
    fn a_start_that_waited_out_the_last_recording_ends_the_batch() {
        let mut session = session_recording(Path::new("unused"), std::time::Instant::now());
        session.note_start_failure(&super::super::client::still_stopping(
            std::time::Duration::from_secs(10),
        ));
        let refused = session.refused().expect("the batch is told to end");
        assert!(refused.contains("still recording 10 s"), "got: {refused}");
        assert_eq!(session.skipped.len(), 1);
    }

    /// Cancel while a start waits on OBS's last recording ends the start
    /// quietly: a cancel is not an OBS failure, so nothing goes on the
    /// batch's list of OBS problems and the batch is not refused.
    #[test]
    fn a_start_cancelled_while_waiting_is_not_an_obs_failure() {
        use super::super::fake_obs::{Reply, serve};

        let root = scratch("cancel_wait");
        let obs = serve(|kind, _| match kind {
            "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": true })),
            _ => Reply::ok(serde_json::json!({})),
        });
        let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let mut session = session_recording(Path::new("unused"), std::time::Instant::now());
        session.active = None;
        session.next_block = 0;
        session.take_folders = vec![root.join("chain_01_b0")];
        session.client = Arc::new(Mutex::new(Some(client)));
        session.cancel = Arc::new(AtomicBool::new(true));

        session.begin_block();

        assert!(session.skipped.is_empty(), "got: {:?}", session.skipped);
        assert_eq!(session.refused(), None);
        assert!(!session.is_dead());
        assert!(session.active.is_none(), "nothing is recording");
        assert_eq!(obs.sent("StartRecord"), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A session whose next block starts against a fake OBS answering with
    /// `reply`, its current block already stopped.
    fn session_starting_against(
        root: &Path,
        reply: impl FnMut(&str, &serde_json::Value) -> Reply + Send + 'static,
    ) -> (ObsSession, FakeObs) {
        let obs = super::super::fake_obs::serve(reply);
        let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let mut session = ObsSession::planned_for_test(vec![root.join("chain_01_b0")]);
        session.client = Arc::new(Mutex::new(Some(client)));
        (session, obs)
    }

    const WAITED: std::time::Duration = std::time::Duration::from_millis(9);

    #[test]
    fn a_go_ahead_while_obs_records_logs_recording() {
        let session = session_recording(Path::new("unused"), std::time::Instant::now());

        assert!(session.has_active_block());
        assert_eq!(
            session.go_ahead_line(WAITED),
            crate::messages::obs_recording_game_waited(9)
        );
    }

    /// A block whose start OBS refused records nothing, so the go-ahead's
    /// log line must not say the clip is recording (#2071). The refusal is
    /// `SetRecordDirectory`'s, which leaves the batch going, so the line says
    /// the game plays on.
    #[test]
    fn a_block_whose_start_obs_refused_is_not_recording() {
        let root = scratch("refused_start");
        let (mut session, obs) = session_starting_against(&root, |kind, _| match kind {
            "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": false })),
            "SetRecordDirectory" => Reply::err("refused"),
            _ => Reply::ok(serde_json::json!({})),
        });

        session.begin_block();

        assert_eq!(session.skipped.len(), 1, "got: {:?}", session.skipped);
        assert!(!session.has_active_block());
        assert_eq!(obs.sent("StartRecord"), 0);
        assert_eq!(
            session.go_ahead_line(WAITED),
            crate::messages::obs_not_recording_game_plays_on(9)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// #2271's case: a block whose take folder can't be made records
    /// nothing, so its clip is handed over as unrecorded, once.
    #[test]
    fn a_block_whose_take_folder_cannot_be_made_is_reported_unrecorded() {
        let root = scratch("unmakeable_take");
        let block = root.join("chain_01_b0");
        std::fs::create_dir_all(&block).unwrap();
        // A file where the stream folder's parent goes.
        std::fs::write(block.join(TAKE_FOLDER), b"x").unwrap();
        let mut session = ObsSession::planned_for_test(vec![block.clone()]);

        session.begin_block();

        assert!(!session.has_active_block());
        assert_eq!(session.take_unrecorded(), std::slice::from_ref(&block));
        assert!(session.take_unrecorded().is_empty());
        // Said on disk too, for a catch-up after Studio closed mid-batch.
        assert_eq!(take_state::read(&block), Some(not_recorded()));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn not_recorded() -> ObsTakeState {
        ObsTakeState {
            not_recorded: true,
            ..ObsTakeState::default()
        }
    }

    /// #2271: a block whose start OBS refused is handed over as unrecorded
    /// too.
    #[test]
    fn a_block_whose_start_failed_is_reported_unrecorded() {
        let root = scratch("unrecorded_start");
        let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
            "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": false })),
            "SetRecordDirectory" => Reply::err("refused"),
            _ => Reply::ok(serde_json::json!({})),
        });

        session.begin_block();

        assert_eq!(session.take_unrecorded(), [root.join("chain_01_b0")]);
        assert_eq!(
            take_state::read(&root.join("chain_01_b0")),
            Some(not_recorded())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Review of #2271: a Cancel during the start's wait is the user's, so
    /// the clip is not handed over as one OBS did not record: it reads as
    /// not reached, as before.
    #[test]
    fn a_cancelled_start_is_not_reported_unrecorded() {
        let root = scratch("cancelled_start_unrecorded");
        let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
            "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": true })),
            _ => Reply::ok(serde_json::json!({})),
        });
        session.cancel = Arc::new(AtomicBool::new(true));

        session.begin_block();

        assert!(!session.has_active_block());
        assert!(session.take_unrecorded().is_empty());
        assert_eq!(take_state::read(&root.join("chain_01_b0")), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A refused `StartRecord` ends the batch in the same pass
    /// (`ObsSession::refused`), so the go-ahead's line must not say the game
    /// plays on (#2071).
    #[test]
    fn a_go_ahead_after_a_refused_start_record_says_the_batch_ends() {
        let root = scratch("refused_start_record");
        let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
            "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": false })),
            "StartRecord" => Reply::err("refused"),
            _ => Reply::ok(serde_json::json!({})),
        });

        session.begin_block();

        assert!(session.is_dead(), "got: {:?}", session.skipped);
        let line = session.go_ahead_line(WAITED);
        assert_eq!(line, crate::messages::obs_not_recording_batch_ends(9));
        assert!(!line.contains("plays on"), "{line}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A Cancel during the start's wait is the user's, not a failure, and
    /// ends the batch in the same pass (#2071).
    #[test]
    fn a_go_ahead_after_a_cancelled_start_has_no_failed_wording() {
        let root = scratch("cancelled_start_line");
        let (mut session, _obs) = session_starting_against(&root, |kind, _| match kind {
            "GetRecordStatus" => Reply::ok(serde_json::json!({ "outputActive": true })),
            _ => Reply::ok(serde_json::json!({})),
        });
        session.cancel = Arc::new(AtomicBool::new(true));

        session.begin_block();

        let line = session.go_ahead_line(WAITED);
        assert_eq!(line, crate::messages::obs_not_recording_batch_ends(9));
        assert!(!line.contains("fail"), "{line}");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn start_record_at(at: std::time::Instant) -> Marker {
        Marker {
            at,
            ..super::super::log_tail::parse_marker("[dod-studio] START_RECORD - Tick 900").unwrap()
        }
    }

    /// Connects `session` to a fake OBS whose `StopRecord` succeeds, naming a
    /// recording it leaves in `dest`: a clean stop, which a session with no
    /// client never has (#2066).
    fn stops_cleanly(session: &mut ObsSession, dest: &Path) -> super::super::fake_obs::FakeObs {
        use super::super::fake_obs::{Reply, serve};
        let recorded = dest.join("2026-12-17 05-00-00.mp4");
        std::fs::write(&recorded, b"x").unwrap();
        let path = recorded.to_string_lossy().into_owned();
        let obs = serve(move |kind, _| match kind {
            "StopRecord" => Reply::ok(serde_json::json!({ "outputPath": path }))
                .then_record_state("OBS_WEBSOCKET_OUTPUT_STOPPED"),
            _ => Reply::ok(serde_json::json!({})),
        });
        let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        session.client = Arc::new(Mutex::new(Some(client)));
        obs
    }

    /// The safety net (#1109): a recording OBS started after the clip's
    /// first frame is reported once, with the take it belongs to.
    #[test]
    fn a_recording_that_started_after_the_clip_is_reported_late_once() {
        let root = scratch("late");
        let block = root.join("chain_01_b0");
        let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
        std::fs::create_dir_all(&dest).unwrap();
        let clip = std::time::Instant::now();
        let obs = clip + std::time::Duration::from_millis(120);
        let mut session = session_recording(&dest, obs);
        assert_eq!(
            session.on_marker(&start_record_at(clip)),
            Some(LateStart {
                take_folder: block.clone(),
                late: std::time::Duration::from_millis(120),
            })
        );
        assert_eq!(session.on_marker(&start_record_at(clip)), None, "once");
        // Kept beside the take for a catch-up after a restart (#20).
        assert_eq!(
            take_state::read(&block),
            Some(ObsTakeState {
                recording: true,
                started_late_ms: Some(120),
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
            })
        );
        // The stop ends the recording and keeps the late start.
        let _obs = stops_cleanly(&mut session, &dest);
        session.finish();
        assert_eq!(
            take_state::read(&block),
            Some(ObsTakeState {
                recording: false,
                started_late_ms: Some(120),
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
            })
        );

        // OBS started inside the lead-in: in time, but its lead is kept for
        // the kill times (#2067), and that OBS's word came promptly, so the
        // lead counts from it (#1674).
        let mut session = session_recording(&dest, clip);
        let first_frame = clip + std::time::Duration::from_millis(400);
        assert_eq!(session.on_marker(&start_record_at(first_frame)), None);
        let _obs = stops_cleanly(&mut session, &dest);
        session.finish();
        assert_eq!(
            take_state::read(&block),
            Some(ObsTakeState {
                lead_ms: Some(400),
                lead_prompt: true,
                ..ObsTakeState::default()
            })
        );

        // OBS's word came late (a retried start): the lead counts from the
        // ask, so it is kept as not prompt.
        let mut session = session_recording(&dest, clip);
        session.obs_started = Some(RecordStarted {
            at: clip + std::time::Duration::from_millis(800),
            earliest: clip,
            waited_for_previous: None,
        });
        let first_frame = clip + std::time::Duration::from_millis(1600);
        assert_eq!(session.on_marker(&start_record_at(first_frame)), None);
        let _obs = stops_cleanly(&mut session, &dest);
        session.finish();
        assert_eq!(
            take_state::read(&block),
            Some(ObsTakeState {
                lead_ms: Some(1600),
                ..ObsTakeState::default()
            })
        );

        // OBS ahead of the clip, as the lead-in (and the game's wait) leaves it.
        let mut session = session_recording(&dest, clip);
        let first_frame = clip + std::time::Duration::from_millis(900);
        assert_eq!(session.on_marker(&start_record_at(first_frame)), None);
        // A recording stopped in time leaves no state file.
        take_state::save(
            &block,
            ObsTakeState {
                recording: true,
                started_late_ms: None,
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
            },
        );
        let _obs = stops_cleanly(&mut session, &dest);
        session.finish();
        assert_eq!(take_state::read(&block), None);
        assert_eq!(
            started_late(clip, clip),
            None,
            "at the same moment: in time"
        );
    }

    /// A stop that fails (#2066): the take is salvaged from what OBS left in
    /// the stream folder, and its state says so for the take check and
    /// Render While Capturing, keeping a late start.
    #[test]
    fn a_take_salvaged_after_a_failed_stop_is_marked_salvaged() {
        let root = scratch("salvaged");
        let block = root.join("chain_01_b0");
        let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("2026-12-17 05-00-00.mp4"), b"x").unwrap();
        // No client: the stop fails, as it does once OBS's recording ended.
        let mut session = session_recording(&dest, std::time::Instant::now());
        session.active_late_ms = Some(80);
        session.finish();
        assert_eq!(session.take_salvaged(), vec![block.clone()]);
        assert!(session.take_salvaged().is_empty(), "handed over once");
        assert_eq!(session.recorded.len(), 1);
        assert!(session.recorded[0].salvaged);
        assert!(dest.join("video.mp4").is_file());
        assert_eq!(
            take_state::read(&block),
            Some(ObsTakeState {
                recording: false,
                started_late_ms: Some(80),
                salvaged: true,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
            })
        );

        // Nothing to salvage: the take is still not whole, and says so.
        let empty = root.join("chain_01_b1");
        let dest = empty.join(TAKE_FOLDER).join(STREAM_FOLDER);
        std::fs::create_dir_all(&dest).unwrap();
        let mut session = session_recording(&dest, std::time::Instant::now());
        session.finish();
        assert!(session.recorded.is_empty());
        assert!(take_state::is_salvaged(&empty));
        assert_eq!(session.take_salvaged(), vec![empty.clone()]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Review of #2109: the fault that fails the stop (a full or vanished
    /// capture drive) can fail the state file's write too. The batch still
    /// hears of the salvage, in memory.
    #[test]
    fn a_salvage_whose_state_file_cannot_be_written_is_still_reported() {
        let root = scratch("salvaged_unwritable");
        let block = root.join("chain_01_b0");
        let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("2026-12-17 05-00-00.mp4"), b"x").unwrap();
        // A folder where the state file goes: every write of it fails.
        std::fs::create_dir_all(block.join(take_state::FILE)).unwrap();
        let mut session = session_recording(&dest, std::time::Instant::now());
        session.finish();
        assert!(!take_state::is_salvaged(&block), "nothing on disk says so");
        assert_eq!(session.take_salvaged(), vec![block.clone()]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Review of #2109: the state on disk says `recording` until the stop
    /// has answered, so a Studio that closes while a failing stop waits
    /// leaves a take the catch-up names partial, never one that reads whole.
    #[test]
    fn the_state_says_recording_until_the_stop_answers() {
        use super::super::fake_obs::{Reply, serve};
        let root = scratch("state_during_stop");
        let block = root.join("chain_01_b0");
        let dest = block.join(TAKE_FOLDER).join(STREAM_FOLDER);
        std::fs::create_dir_all(&dest).unwrap();
        take_state::save(
            &block,
            ObsTakeState {
                recording: true,
                started_late_ms: None,
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
            },
        );
        let seen = Arc::new(Mutex::new(None));
        let seen_by_obs = Arc::clone(&seen);
        let block_for_obs = block.clone();
        let obs = serve(move |kind, _| {
            if kind == "StopRecord" {
                *seen_by_obs.lock().unwrap() = take_state::read(&block_for_obs);
                return Reply::err("output not running");
            }
            Reply::ok(serde_json::json!({}))
        });
        let client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let mut session = session_recording(&dest, std::time::Instant::now());
        session.client = Arc::new(Mutex::new(Some(client)));
        session.finish();
        assert_eq!(
            seen.lock().unwrap().map(|s| s.recording),
            Some(true),
            "while the stop waits"
        );
        assert_eq!(
            take_state::read(&block),
            Some(ObsTakeState {
                recording: false,
                started_late_ms: None,
                salvaged: true,
                not_recorded: false,
                cut_by_batch_end: false,
                lead_ms: None,
                lead_prompt: false,
            }),
            "once it failed"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// OBS reporting a path that is not there is exactly the "capture ran and
    /// produced nothing" case this path has to fail loudly on.
    #[test]
    fn a_missing_recording_is_an_error_not_a_silent_pass() {
        let root = scratch("missing");
        let err = fold_into_take(&root.join("nope.mp4"), &root).unwrap_err();
        assert!(err.contains("no file is there"), "got: {err}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
