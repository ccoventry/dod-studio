//! A blocking obs-websocket v5 client, scoped to what the capture path needs.
//!
//! Blocking rather than async on purpose. `CaptureCleanupGuard::drop` must be
//! able to send a `StopRecord` on every path out of a batch — a cancel, a
//! crashed game, a finished run — and a `Drop` has no async runtime under it.
//! A recording OBS left running after a cancelled batch fills the user's drive
//! silently, so that guarantee is worth more here than concurrency is.
//!
//! It does not extend to a panic: release builds abort rather than unwind, so
//! no destructor runs. `obs::recover` covers that on the next start.
//!
//! Verified against **OBS 32.2.2 / obs-websocket 5.7.4**: every request below
//! is present, `StopRecord` reports the output path, and `SetRecordDirectory`
//! steers the standard recording output (though *not* Custom Output (FFmpeg),
//! which keeps its own path — see `docs/archive/obs_alternate_capture_design.md`).

use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::messages::obs_setup;

/// How long a single request waits for its reply.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// How long to wait for recording to actually begin after `StartRecord`.
///
/// Measured at 59-85 ms across five runs; this is a generous ceiling for a
/// machine under capture load, not an expectation.
const RECORD_START_TIMEOUT: Duration = Duration::from_secs(15);

/// How long the first `StartRecord` gets before it is sent again (see
/// `ObsClient::start_record`): ample against the measured 59-85 ms, short
/// enough that a retried start still lands inside the 1 s lead.
const RECORD_START_FIRST_WAIT: Duration = Duration::from_millis(750);

/// How soon after `StartRecord` OBS's word that it records comes at the
/// latest, normally: the measured 59-112 ms, rounded up. One read later says
/// little about when the recording began (`RecordStarted::earliest`).
pub(crate) const RECORD_START_PROMPT: Duration = Duration::from_millis(150);

/// How long to wait for the output file to be finalised after `StopRecord`.
///
/// Measured at ~1.06 s consistently. Worth noting that number is longer than
/// HLAE's `MIN_TAKE_SEPARATION_SECONDS` (0.5 s), which is why this path has
/// its own, `OBS_TAKE_SEPARATION_SECONDS`.
const RECORD_STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a start waits for OBS's last recording to finish stopping (see
/// `ObsClient::start_record`). A stop is measured at ~1.06 s and took 4.5 s
/// with OBS's encoder far behind (#2027). This wait plus a first-try start
/// (`RECORD_START_FIRST_WAIT`) stays under the game's own 20 s wait for the
/// recording (`goldsrc-hooks` `RECORDING_WAIT_MAX`); a start that is sent
/// again can take up to `RECORD_START_TIMEOUT` more and pass it, and then the
/// late-start check (`ObsSession::check_start`) catches the clip.
const RECORD_SETTLE_TIMEOUT: Duration = Duration::from_secs(10);

/// The game's own wait for Studio's word that OBS is recording
/// (`goldsrc-hooks` `RECORDING_WAIT_MAX`), mirrored for the test that keeps
/// `RECORD_SETTLE_TIMEOUT` under it.
#[cfg(test)]
const GAME_RECORDING_WAIT_MAX: Duration = Duration::from_secs(20);

/// How long a batch's start gives a recording OBS is still finishing before
/// it refuses the batch as "already recording" (`ObsClient::refuse_if_busy`):
/// the last batch's final clip can still be stopping when the next batch
/// connects (#2027). A recording the user started is still refused, this
/// much later.
const BUSY_SETTLE_TIMEOUT: Duration = Duration::from_secs(3);

/// A wait for the last recording shorter than this is not logged: on a
/// machine keeping up, every clip waits one poll (~50 ms).
pub const SETTLE_WAIT_WORTH_LOGGING: Duration = Duration::from_millis(250);

/// How often that wait asks OBS again: each ask is a request round trip, and
/// the clip is waiting on it.
const RECORD_SETTLE_POLL: Duration = Duration::from_millis(50);

/// What a start that had to wait reports (see `ObsClient::start_record`).
#[derive(Debug, Clone, Copy)]
pub struct RecordStarted {
    /// When the start was read, as `start_record` describes.
    pub at: Instant,
    /// The earliest OBS can have started (`earliest_start`).
    pub earliest: Instant,
    /// How long the start waited for OBS's last recording to finish
    /// stopping, when it was still finishing.
    pub waited_for_previous: Option<Duration>,
}

/// The earliest a recording asked for at `asked` and read as running at `at`
/// can have begun: `at` when that came within [`RECORD_START_PROMPT`], else
/// the ask. OBS was slow to start or slow to say so, and nothing tells the
/// two apart: the length it says it has recorded runs behind by its sound
/// buffer.
fn earliest_start(asked: Instant, at: Instant) -> Instant {
    if at.duration_since(asked) <= RECORD_START_PROMPT {
        at
    } else {
        asked
    }
}

/// How a wait for OBS to stop recording ended (`ObsClient::wait_until_not_recording`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settled {
    /// OBS says it is not recording; `waited` is how long that took when the
    /// first ask still said "recording".
    NotRecording { waited: Option<Duration> },
    /// Still recording when the wait ran out.
    StillRecording,
}

/// The start refused because OBS's last recording never finished stopping
/// (`ObsClient::start_record`). A refused `StartRecord`, so the session
/// ends the batch with it (`ObsSession::note_failure`).
pub(super) fn still_stopping(waited: Duration) -> ObsError {
    ObsError::Request {
        request: "StartRecord".into(),
        detail: crate::messages::obs_still_stopping(waited.as_secs()),
    }
}

/// What a refused start says (see `ObsClient::start_record`).
pub const START_REFUSED: &str = "OBS did not start recording. OBS's own window says why \
     (often the recording encoder or folder); fix it in OBS and run the batch again";

/// How long opening the connection may take: OBS on another PC that has gone
/// away answers nothing, and Windows' own limit is about 21 s.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// How long the websocket upgrade handshake may wait for OBS's answer.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// obs-websocket's `NotReady` status.
const NOT_READY_CODE: i64 = 207;

/// OBS's status codes for an input it can't mute because there is none by
/// that name (600), or it "does not support audio" (604).
const NO_SOUND_CODES: [i64; 2] = [600, 604];

/// How a refusal's `detail` ends.
fn code_text(code: impl std::fmt::Display) -> String {
    format!("(code {code})")
}

/// Socket read timeout. Nothing waits on a single read; the timeout only makes
/// the read loop interruptible so an overall deadline can be enforced.
const SOCKET_READ_TIMEOUT: Duration = Duration::from_millis(200);

/// Re-exported so callers holding an `ObsClient` do not have to reach into the
/// patcher for it. Defined in `patch::types` because the patcher reads it
/// without depending on this module.
pub use crate::patch::types::OBS_TAKE_SEPARATION_SECONDS;

#[derive(Debug)]
pub enum ObsError {
    /// Could not reach OBS at all.
    Connect(String),
    /// Reached it, but the handshake failed.
    ///
    /// Carries whether OBS said the password was wrong (close code 4009) as
    /// opposed to anything else, because those want completely different
    /// advice: one is "check the password", the other is "this is a bug".
    Auth {
        wrong_password: bool,
        detail: String,
    },
    /// A request was refused by OBS, with its own message.
    Request { request: String, detail: String },
    /// The connection dropped or a reply never came.
    Transport(String),
    /// The batch was cancelled while a request waited on OBS.
    Cancelled,
    /// Another use of this OBS hasn't ended (`borrowed::Loan`).
    InUse,
    /// Setting OBS up failed, and it couldn't be put back either: the text
    /// says both (`borrowed::Loan::give_back_after`).
    NotGivenBack(String),
}

impl std::fmt::Display for ObsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(d) => write!(
                f,
                "could not reach OBS ({d}). Is OBS running, with Tools -> WebSocket Server \
                 Settings enabled?"
            ),
            Self::Auth {
                wrong_password: true,
                ..
            } => write!(
                f,
                "OBS rejected the password. Copy it from Tools -> WebSocket Server Settings -> \
                 Show Connect Info rather than retyping it."
            ),
            Self::Auth { detail, .. } => write!(f, "OBS refused the connection: {detail}"),
            Self::Request { request, detail } => write!(f, "OBS refused {request}: {detail}"),
            Self::Transport(d) => write!(f, "lost contact with OBS: {d}"),
            Self::Cancelled => f.write_str(crate::messages::OBS_START_CANCELLED),
            Self::InUse => f.write_str(obs_setup::IN_USE),
            Self::NotGivenBack(d) => f.write_str(d),
        }
    }
}

impl std::error::Error for ObsError {}

impl ObsError {
    /// Whether this is the connection failing rather than OBS answering.
    ///
    /// The distinction decides whether a reconnect is worth attempting: a
    /// refused request means OBS is alive and said no, and retrying it down a
    /// fresh socket would just be refused again.
    pub fn is_transport(&self) -> bool {
        matches!(self, Self::Transport(_) | Self::Connect(_))
    }

    /// Whether OBS put the request off rather than refusing it.
    pub(super) fn is_not_ready(&self) -> bool {
        matches!(self, Self::Request { detail, .. } if detail == obs_setup::NOT_READY)
    }

    /// Whether OBS refused because the input it was asked about is gone, or
    /// makes no sound: a microphone of a kind this PC doesn't have.
    pub(super) fn is_no_sound(&self) -> bool {
        matches!(self, Self::Request { detail, .. }
            if NO_SOUND_CODES.iter().any(|code| detail.ends_with(&code_text(code))))
    }
}

/// What a preflight found, for reporting to the user before a batch starts.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ObsPreflight {
    pub obs_version: String,
    pub websocket_version: String,
    /// Requests this design needs that the install does *not* have. Empty is
    /// the expected case; anything here means the batch cannot run.
    pub missing_requests: Vec<String>,
    pub recording: bool,
    pub streaming: bool,
    pub record_directory: String,
    pub canvas_width: i64,
    pub canvas_height: i64,
    pub output_width: i64,
    pub output_height: i64,
    pub fps: f64,
    pub current_scene: String,
    pub current_profile: String,
    pub scene_collection: String,
    /// Non-fatal problems worth showing the user — a canvas that does not match
    /// the game, a low frame rate, no audio source in the scene.
    pub warnings: Vec<String>,
    /// The one of `warnings` that a batch shows in the window too: some of
    /// the user's own sound isn't muted (`obs::own_sound`).
    pub own_sound_heard: Option<String>,
}

/// Requests the capture path issues. Checked up front so a batch fails before
/// it spawns the game rather than half way through.
pub(crate) const REQUIRED_REQUESTS: &[&str] = &[
    "StartRecord",
    "StopRecord",
    "GetRecordStatus",
    "GetRecordDirectory",
    "GetVideoSettings",
    "GetSceneList",
    // Added for the dod-studio-owned profile/scene auto-provisioning
    // (see obs::provision) — every one of these is load-bearing for it now,
    // not just advisory the way GetProfileParameter is below.
    "GetProfileList",
    "CreateProfile",
    "SetCurrentProfile",
    "SetVideoSettings",
    "CreateScene",
    "GetInputList",
    "GetInputSettings",
    "SetInputSettings",
    "CreateInput",
    "CreateSceneItem",
    "GetSceneItemId",
    "SetSceneItemTransform",
    "SetInputMute",
];

pub struct ObsClient {
    ws: tungstenite::WebSocket<TcpStream>,
    next_id: u64,
    last_close: Option<String>,
    /// When every wait of this connection ends, whatever its own limit.
    give_up_at: Option<Instant>,
}

impl ObsClient {
    /// Connects and completes the v5 handshake.
    ///
    /// `password` may be empty when OBS has authentication switched off; it is
    /// only used if the server's Hello asks for it.
    pub fn connect(url: &str, password: &str) -> Result<Self, ObsError> {
        Self::connect_until(url, password, None)
    }

    /// [`Self::connect`] for a caller that can't wait on OBS past
    /// `give_up_at`: neither the connecting nor any later request does.
    pub(super) fn connect_until(
        url: &str,
        password: &str,
        give_up_at: Option<Instant>,
    ) -> Result<Self, ObsError> {
        let host = url.trim_start_matches("ws://");
        let stream =
            open_socket(host, give_up_at).map_err(|e| ObsError::Connect(format!("{host}: {e}")))?;
        // The upgrade handshake is one blocking read: the short polling
        // timeout would fail it whenever OBS (or a loaded machine) takes
        // longer than that to answer.
        stream
            .set_read_timeout(Some(until(give_up_at, HANDSHAKE_TIMEOUT)))
            .map_err(|e| ObsError::Connect(e.to_string()))?;
        let uri = url
            .parse::<tungstenite::http::Uri>()
            .map_err(|e| ObsError::Connect(e.to_string()))?;
        let (ws, _) = tungstenite::client(uri, stream)
            .map_err(|e| ObsError::Connect(format!("websocket handshake: {e}")))?;
        ws.get_ref()
            .set_read_timeout(Some(SOCKET_READ_TIMEOUT))
            .map_err(|e| ObsError::Connect(e.to_string()))?;

        let mut client = Self {
            ws,
            next_id: 0,
            last_close: None,
            give_up_at,
        };

        let hello = client
            .read_op(0, Duration::from_secs(10))
            .ok_or_else(|| ObsError::Transport("no Hello (op 0) from OBS".into()))?;

        let mut identify = json!({ "rpcVersion": 1 });
        if let Some(auth) = hello["authentication"].as_object() {
            if password.is_empty() {
                return Err(ObsError::Auth {
                    wrong_password: true,
                    detail: "OBS requires a password but none is configured".into(),
                });
            }
            let challenge = auth["challenge"].as_str().unwrap_or_default();
            let salt = auth["salt"].as_str().unwrap_or_default();
            identify["authentication"] = Value::String(auth_string(password, salt, challenge));
        }
        client.send(json!({ "op": 1, "d": identify }))?;

        if client.read_op(2, Duration::from_secs(10)).is_none() {
            let detail = client
                .last_close
                .clone()
                .unwrap_or_else(|| "no reply".into());
            // 4009 is obs-websocket's own "authentication failed". Anything
            // else is not a password problem and should not be reported as one.
            return Err(ObsError::Auth {
                wrong_password: detail.contains("4009"),
                detail,
            });
        }
        Ok(client)
    }

    /// Checks the install can do what the capture path needs, and gathers what
    /// is worth telling the user before a batch runs.
    ///
    /// `game_width`/`game_height` are the pipeline's own capture resolution,
    /// used to catch the misconfiguration that silently costs the most quality:
    /// a canvas larger than the game means the source is scaled up onto it and
    /// the whole canvas scaled back down, discarding most of the pixels before
    /// the encoder sees them.
    pub fn preflight(
        &mut self,
        game_width: i32,
        game_height: i32,
    ) -> Result<ObsPreflight, ObsError> {
        let version = self.request("GetVersion", json!({}))?;
        let available: Vec<String> = version["availableRequests"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let missing_requests = REQUIRED_REQUESTS
            .iter()
            .filter(|r| !available.iter().any(|a| a == *r))
            .map(|r| r.to_string())
            .collect();

        let status = self.request("GetRecordStatus", json!({}))?;
        let stream = self
            .request("GetStreamStatus", json!({}))
            .unwrap_or(json!({}));
        let dir = self.request("GetRecordDirectory", json!({}))?;
        let video = self.request("GetVideoSettings", json!({}))?;
        let scene = self
            .request("GetCurrentProgramScene", json!({}))
            .unwrap_or(json!({}));
        let (_, scene_collection) = self.scene_collections().unwrap_or_default();
        let current_profile = self
            .profile_list()
            .map(|(_, current)| current)
            .unwrap_or_default();

        let fps_num = video["fpsNumerator"].as_f64().unwrap_or(0.0);
        let fps_den = video["fpsDenominator"].as_f64().unwrap_or(1.0);
        let fps = if fps_den > 0.0 {
            fps_num / fps_den
        } else {
            0.0
        };

        let canvas_width = video["baseWidth"].as_i64().unwrap_or(0);
        let canvas_height = video["baseHeight"].as_i64().unwrap_or(0);
        let output_width = video["outputWidth"].as_i64().unwrap_or(0);
        let output_height = video["outputHeight"].as_i64().unwrap_or(0);

        let mut warnings = Vec::new();
        if canvas_width != game_width as i64 || canvas_height != game_height as i64 {
            warnings.push(crate::messages::obs_preflight::canvas_not_the_games_size(
                (canvas_width, canvas_height),
                (game_width, game_height),
            ));
        }
        if output_width != canvas_width || output_height != canvas_height {
            warnings.push(crate::messages::obs_preflight::output_not_the_canvas_size(
                (output_width, output_height),
                (canvas_width, canvas_height),
            ));
        }
        if fps > 0.0 && fps < 60.0 {
            warnings.push(crate::messages::obs_preflight::low_frame_rate(fps));
        }
        if stream["outputActive"].as_bool().unwrap_or(false) {
            warnings.push(crate::messages::obs_preflight::STREAMING.to_string());
        }
        warnings.extend(self.output_settings_warnings());

        Ok(ObsPreflight {
            obs_version: version["obsVersion"].as_str().unwrap_or("?").to_string(),
            websocket_version: version["obsWebSocketVersion"]
                .as_str()
                .unwrap_or("?")
                .to_string(),
            missing_requests,
            recording: status["outputActive"].as_bool().unwrap_or(false),
            streaming: stream["outputActive"].as_bool().unwrap_or(false),
            record_directory: dir["recordDirectory"].as_str().unwrap_or("").to_string(),
            canvas_width,
            canvas_height,
            output_width,
            output_height,
            fps,
            current_scene: scene["currentProgramSceneName"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            current_profile,
            scene_collection,
            warnings,
            own_sound_heard: None,
        })
    }

    /// Whether OBS is recording right now.
    pub fn is_recording(&mut self) -> Result<bool, ObsError> {
        Ok(self.request("GetRecordStatus", json!({}))?["outputActive"]
            .as_bool()
            .unwrap_or(false))
    }

    /// Whether OBS is streaming right now.
    pub fn is_streaming(&mut self) -> Result<bool, ObsError> {
        Ok(self.request("GetStreamStatus", json!({}))?["outputActive"]
            .as_bool()
            .unwrap_or(false))
    }

    /// Refuses if OBS is already recording or streaming, checked against
    /// whatever is currently active — before anything below this call in the
    /// connect path switches profile or scene.
    ///
    /// The ordering is the point: `obs::provision::ensure_dod_studio_setup`
    /// mutates the user's live OBS (profile switch, scene switch, source
    /// creation/repair), and that must never happen out from under a stream
    /// that has nothing to do with dod-studio, or a recording already running
    /// under whatever profile the user was on. Call this first.
    ///
    /// A recording is given `BUSY_SETTLE_TIMEOUT` to finish first: the last
    /// batch's final clip can still be stopping, and `GetRecordStatus` says
    /// "recording" until it has (#2027, `start_record`).
    ///
    /// Returns how long it waited for a recording to finish, when the first
    /// ask found one, for the caller's log.
    pub fn refuse_if_busy(&mut self, cancel: &AtomicBool) -> Result<Option<Duration>, ObsError> {
        self.refuse_if_busy_within(cancel, BUSY_SETTLE_TIMEOUT)
    }

    fn refuse_if_busy_within(
        &mut self,
        cancel: &AtomicBool,
        settle: Duration,
    ) -> Result<Option<Duration>, ObsError> {
        let Settled::NotRecording { waited } = self.wait_until_not_recording(cancel, settle)?
        else {
            return Err(ObsError::Request {
                request: "StartRecord".into(),
                detail: "OBS is already recording. Stop it before starting a batch.".into(),
            });
        };
        if self.is_streaming()? {
            return Err(ObsError::Request {
                request: "StartRecord".into(),
                detail: "OBS is streaming. dod-studio will not drive its recorder during a live \
                         stream."
                    .into(),
            });
        }
        Ok(waited)
    }

    /// Where OBS is currently set to write recordings.
    pub fn record_directory(&mut self) -> Result<String, ObsError> {
        Ok(
            self.request("GetRecordDirectory", json!({}))?["recordDirectory"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }

    /// `(outputTotalFrames, outputSkippedFrames)` from `GetStats` — system-
    /// wide output-thread counters, not scoped to one recording. Callers
    /// snapshot this at the start of a block and diff against the end to get
    /// a per-block figure, the same way OBS's own "skipped frames due to
    /// encoding lag" log line is derived internally.
    ///
    /// Like `GetProfileParameter` below, deliberately not in
    /// `REQUIRED_REQUESTS`: this only produces advice (a warning about
    /// dropped frames), and an OBS too old to answer it should still be able
    /// to capture. `None` on any failure, for the same reason.
    pub fn output_frame_stats(&mut self) -> Option<(i64, i64)> {
        let stats = self.request("GetStats", json!({})).ok()?;
        Some((
            stats["outputTotalFrames"].as_i64()?,
            stats["outputSkippedFrames"].as_i64()?,
        ))
    }

    /// All four of `GetStats`'s frame counters: frames OBS skipped because the
    /// encoder lagged, and frames it missed because rendering lagged, each with
    /// its total. Cumulative for the OBS process, like `output_frame_stats`.
    /// `None` on any failure: the live drop rate (#172) is advice only.
    pub fn frame_counters(&mut self) -> Option<super::drop_rate::FrameCounters> {
        let stats = self.request("GetStats", json!({})).ok()?;
        Some(super::drop_rate::FrameCounters {
            output_total: stats["outputTotalFrames"].as_i64()?,
            output_skipped: stats["outputSkippedFrames"].as_i64()?,
            render_total: stats["renderTotalFrames"].as_i64()?,
            render_skipped: stats["renderSkippedFrames"].as_i64()?,
        })
    }

    /// `(outputActive, outputDuration in ms)` from `GetRecordStatus`, `None`
    /// on any failure. The duration going back down while still active is a
    /// new recording that started before a poll saw the last one stop.
    pub fn record_status(&mut self) -> Option<(bool, i64)> {
        let status = self.request("GetRecordStatus", json!({})).ok()?;
        Some((
            status["outputActive"].as_bool()?,
            status["outputDuration"].as_i64().unwrap_or(0),
        ))
    }

    /// A profile setting, read-only.
    ///
    /// `GetProfileParameter` is deliberately not in `REQUIRED_REQUESTS`: these
    /// lookups only produce advice, and an OBS too old to answer them should
    /// still be able to capture. Every failure here is silent for that reason.
    fn profile_param(&mut self, category: &str, name: &str) -> Option<String> {
        let v = self
            .request(
                "GetProfileParameter",
                json!({ "parameterCategory": category, "parameterName": name }),
            )
            .ok()?;
        let value = v["parameterValue"]
            .as_str()
            .or_else(|| v["defaultParameterValue"].as_str())?;
        (!value.is_empty()).then(|| value.to_string())
    }

    /// Warnings about how the recording output is configured.
    ///
    /// Reads only. The profile is the user's file and the same discipline
    /// applies to it as to their game `.cfg`s: detect and warn, never write.
    fn output_settings_warnings(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        let advanced = self
            .profile_param("Output", "Mode")
            .is_some_and(|m| m.eq_ignore_ascii_case("Advanced"));
        let category = if advanced { "AdvOut" } else { "SimpleOutput" };

        if advanced
            && self
                .profile_param("AdvOut", "RecType")
                .is_some_and(|t| t == "FFmpegOutput")
        {
            warnings.push(crate::messages::obs_preflight::CUSTOM_FFMPEG_OUTPUT.to_string());
        }

        if let Some(container) = self.profile_param(category, "RecFormat2") {
            // Measured on OBS 32.2.2 rather than assumed, because the received
            // wisdom here is worse than the reality: an MP4 from an OBS killed
            // mid-recording still played, decoded up to the moment it died, and
            // reported only "partial file" with a damaged audio frame at the
            // end. Truncated, not destroyed. MKV and the fragmented/hybrid MP4
            // variants lose nothing at all, which is still worth having, but
            // this is a preference and not the disaster it is usually called.
            if matches!(container.as_str(), "mp4" | "mov") {
                warnings.push(crate::messages::obs_preflight::plain_container(container));
            }
        }

        // Splitting turns one block into several files and `StopRecord` reports
        // only the last, so the rest of the clip would be stranded under names
        // nothing downstream resolves.
        if self
            .profile_param(category, "RecSplitFile")
            .is_some_and(|v| v == "true")
        {
            warnings.push(crate::messages::obs_preflight::FILE_SPLITTING.to_string());
        }

        warnings
    }

    /// Scene names in the active collection, for the settings picker.
    pub fn scene_names(&mut self) -> Result<Vec<String>, ObsError> {
        let list = self.request("GetSceneList", json!({}))?;
        Ok(list["scenes"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter_map(|s| s["sceneName"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn current_scene(&mut self) -> Result<String, ObsError> {
        Ok(
            self.request("GetCurrentProgramScene", json!({}))?["currentProgramSceneName"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }

    /// Profile names and the currently active one, for the settings picker.
    /// One request carries both, unlike scenes (`scene_names`/`current_scene`
    /// are separate calls) — `GetProfileList` already returns
    /// `currentProfileName` alongside the list.
    pub fn profile_list(&mut self) -> Result<(Vec<String>, String), ObsError> {
        let list = self.request("GetProfileList", json!({}))?;
        let profiles = list["profiles"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let current = list["currentProfileName"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        Ok((profiles, current))
    }

    /// Scene collection names and the currently active one. Scenes and inputs
    /// belong to a collection, so the same name in another one is not the
    /// same scene or input.
    pub fn scene_collections(&mut self) -> Result<(Vec<String>, String), ObsError> {
        let list = self.request("GetSceneCollectionList", json!({}))?;
        let names = list["sceneCollections"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let current = list["currentSceneCollectionName"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        Ok((names, current))
    }

    /// Switches the active scene.
    ///
    /// A live-state change rather than a settings edit: reversible, destroys
    /// nothing, and exactly what a user picking a scene is asking for. The
    /// caller is expected to restore the previous scene when the batch ends.
    pub fn set_scene(&mut self, scene: &str) -> Result<(), ObsError> {
        self.request("SetCurrentProgramScene", json!({ "sceneName": scene }))?;
        Ok(())
    }

    /// Switches the active profile. Heavier than `set_scene`: a profile
    /// bundles Video settings (canvas/output resolution, FPS) alongside
    /// Output/Audio/Advanced, so this can change what `preflight` needs to
    /// validate — callers must switch before preflighting, not after. The
    /// caller is expected to restore the previous profile when the batch ends.
    pub fn set_profile(&mut self, profile: &str) -> Result<(), ObsError> {
        self.request("SetCurrentProfile", json!({ "profileName": profile }))?;
        Ok(())
    }

    /// Points OBS's recording output at `dir`.
    ///
    /// Only steers the **standard** recording output. Custom Output (FFmpeg)
    /// keeps its own path in `AdvOut/FFFilePath` and ignores this — measured,
    /// and the reason the OBS path ships on Standard mode first.
    pub fn set_record_directory(&mut self, dir: &str) -> Result<(), ObsError> {
        self.request("SetRecordDirectory", json!({ "recordDirectory": dir }))?;
        Ok(())
    }

    // ── dod-studio-owned profile/scene provisioning (obs::provision) ──────────
    //
    // Everything below writes to OBS, unlike `profile_param`/
    // `output_settings_warnings` above, which are deliberately read-only —
    // "the profile is the user's file, detect and warn, never write" — the
    // same discipline CLAUDE.md holds the game's own .cfg files to. That still
    // holds for the user's *own* profiles/scenes. What's below only ever
    // touches the profile/scene/inputs dod-studio creates and names itself
    // (obs::provision::PROFILE_NAME/SCENE_NAME) — never anything the user
    // already had, which is the entire reason that profile/scene exists as
    // its own dedicated thing instead of switching into whatever the user
    // picked.

    /// Delays (positive) or advances (negative) an audio source against the
    /// picture, in milliseconds.
    pub fn set_input_audio_sync_offset(&mut self, name: &str, ms: i64) -> Result<(), ObsError> {
        self.request(
            "SetInputAudioSyncOffset",
            json!({ "inputName": name, "inputAudioSyncOffset": ms }),
        )?;
        Ok(())
    }

    /// An audio source's current sync offset, in milliseconds.
    pub fn input_audio_sync_offset(&mut self, name: &str) -> Result<i64, ObsError> {
        let reply = self.request("GetInputAudioSyncOffset", json!({ "inputName": name }))?;
        Ok(reply["inputAudioSyncOffset"].as_i64().unwrap_or_default())
    }

    /// OBS's own version, e.g. `32.2.2`.
    pub fn obs_version(&mut self) -> Result<String, ObsError> {
        Ok(self.request("GetVersion", json!({}))?["obsVersion"]
            .as_str()
            .unwrap_or_default()
            .to_string())
    }

    /// `GetStats`'s whole answer, for the capture test (#646). `None` on any
    /// failure: like `output_frame_stats`, it only produces advice.
    pub fn stats(&mut self) -> Option<Value> {
        self.request("GetStats", json!({})).ok()
    }

    /// `GetRecordStatus`'s `outputActive`, `None` on any failure.
    pub fn record_active(&mut self) -> Option<bool> {
        self.request("GetRecordStatus", json!({})).ok()?["outputActive"].as_bool()
    }

    /// A setting of the current profile: `(value, OBS's default for it)`.
    /// Either is empty when unset. The default is worth having: for the
    /// encoder it is the one OBS itself picked for this PC's hardware.
    pub fn profile_parameter(
        &mut self,
        category: &str,
        name: &str,
    ) -> Result<(String, String), ObsError> {
        let v = self.request(
            "GetProfileParameter",
            json!({ "parameterCategory": category, "parameterName": name }),
        )?;
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_string();
        Ok((text("parameterValue"), text("defaultParameterValue")))
    }

    /// Writes a setting of the current profile. OBS's outputs read most of
    /// these only when they are rebuilt (see `provision::ensure_recording_settings`).
    pub fn set_profile_parameter(
        &mut self,
        category: &str,
        name: &str,
        value: &str,
    ) -> Result<(), ObsError> {
        self.request(
            "SetProfileParameter",
            json!({
                "parameterCategory": category,
                "parameterName": name,
                "parameterValue": value,
            }),
        )?;
        Ok(())
    }

    /// Creates a profile. Fails if one by this name already exists —
    /// callers check `profile_list()` first.
    pub fn create_profile(&mut self, name: &str) -> Result<(), ObsError> {
        self.request("CreateProfile", json!({ "profileName": name }))?;
        Ok(())
    }

    /// Creates an empty scene. Fails if one by this name already exists in
    /// the current scene collection — callers check `scene_names()` first.
    pub fn create_scene(&mut self, name: &str) -> Result<(), ObsError> {
        self.request("CreateScene", json!({ "sceneName": name }))?;
        Ok(())
    }

    /// Every input's name, across the whole OBS instance — inputs are global
    /// objects in obs-websocket's model, not scoped to one scene, so this is
    /// not the same question as "what's in scene X."
    pub fn input_names(&mut self) -> Result<Vec<String>, ObsError> {
        let list = self.request("GetInputList", json!({}))?;
        Ok(list["inputs"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter_map(|s| s["inputName"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Creates a new input of `kind` inside `scene`, with `settings` applied
    /// immediately. Fails if an input by this name already exists anywhere in
    /// OBS (names are global) — callers check `input_names()` first and call
    /// `set_input_settings` instead to repair an existing one.
    pub fn create_input(
        &mut self,
        scene: &str,
        name: &str,
        kind: &str,
        settings: Value,
    ) -> Result<(), ObsError> {
        self.request(
            "CreateInput",
            json!({
                "sceneName": scene,
                "inputName": name,
                "inputKind": kind,
                "inputSettings": settings,
            }),
        )?;
        Ok(())
    }

    /// Adds an *existing* input (by name) as a scene item in `scene` — the
    /// input itself is untouched, only its placement in this particular
    /// scene changes. Needed alongside `create_input`: inputs are global in
    /// obs-websocket's model, so an input that already existed somewhere
    /// else (a prior manual setup, an earlier dod-studio run against a scene
    /// that has since been renamed) never goes through `create_input` at
    /// all — `provision::ensure_game_capture_source`/`ensure_game_audio_source`
    /// call this when `scene_item_id` comes back empty for exactly that case.
    pub fn create_scene_item(&mut self, scene: &str, source: &str) -> Result<(), ObsError> {
        self.request(
            "CreateSceneItem",
            json!({ "sceneName": scene, "sourceName": source }),
        )?;
        Ok(())
    }

    /// Overwrites an existing input's settings. `overlay: false` — a full
    /// replace, not a merge, so a setting this call omits reverts to that
    /// kind's default rather than surviving from whatever was there before.
    /// That's the repair behaviour provisioning wants: a drifted or
    /// hand-edited setting on the dod-studio-owned input gets put back
    /// exactly, not partially.
    pub fn set_input_settings(&mut self, name: &str, settings: Value) -> Result<(), ObsError> {
        self.request(
            "SetInputSettings",
            json!({ "inputName": name, "inputSettings": settings, "overlay": false }),
        )?;
        Ok(())
    }

    /// Whether an input is muted. Refused when there is no such input.
    pub fn input_muted(&mut self, name: &str) -> Result<bool, ObsError> {
        let reply = self.request("GetInputMute", json!({ "inputName": name }))?;
        Ok(reply["inputMuted"].as_bool().unwrap_or(false))
    }

    /// Mutes or unmutes an input by name. Refused when there is no such input.
    pub fn set_input_mute(&mut self, name: &str, muted: bool) -> Result<(), ObsError> {
        self.request(
            "SetInputMute",
            json!({ "inputName": name, "inputMuted": muted }),
        )?;
        Ok(())
    }

    /// The scene item id of `source` inside `scene` — needed for
    /// `SetSceneItemTransform`, which addresses items by id rather than name.
    pub fn scene_item_id(&mut self, scene: &str, source: &str) -> Result<i64, ObsError> {
        Ok(self.request(
            "GetSceneItemId",
            json!({ "sceneName": scene, "sourceName": source }),
        )?["sceneItemId"]
            .as_i64()
            .unwrap_or(0))
    }

    /// Sets a scene item's bounding box to scale-inner-fit within
    /// `width`x`height` — matches a manually-configured working setup
    /// (`OBS_BOUNDS_SCALE_INNER`, `bounds_type: 2` in OBS's own scene JSON).
    /// A no-op in practice once the canvas already matches the game's own
    /// resolution (`set_video_settings` below), but kept explicit rather than
    /// assumed so the scene item is still correct if that ever changes.
    pub fn set_scene_item_bounds(
        &mut self,
        scene: &str,
        item_id: i64,
        width: f64,
        height: f64,
    ) -> Result<(), ObsError> {
        self.request(
            "SetSceneItemTransform",
            json!({
                "sceneName": scene,
                "sceneItemId": item_id,
                "sceneItemTransform": {
                    "boundsType": "OBS_BOUNDS_SCALE_INNER",
                    "boundsWidth": width,
                    "boundsHeight": height,
                }
            }),
        )?;
        Ok(())
    }

    /// Sets canvas (base) and output resolution to the same `width`x`height`,
    /// and the output frame rate to `fps_num`/`fps_den`. Canvas == output is
    /// deliberate: a mismatch means every frame is scaled twice for nothing
    /// (see `preflight`'s own warning for this), and dod-studio owns this
    /// profile specifically so it can just set both correctly instead of
    /// warning about it.
    pub fn set_video_settings(
        &mut self,
        width: i32,
        height: i32,
        fps_num: i32,
        fps_den: i32,
    ) -> Result<(), ObsError> {
        self.request(
            "SetVideoSettings",
            json!({
                "baseWidth": width,
                "baseHeight": height,
                "outputWidth": width,
                "outputHeight": height,
                "fpsNumerator": fps_num,
                "fpsDenominator": fps_den,
            }),
        )?;
        Ok(())
    }

    /// Starts recording and waits until frames are actually being written.
    ///
    /// The wait is the point. `StartRecord` returns almost immediately, but
    /// recording begins at `RecordStateChanged: OBS_WEBSOCKET_OUTPUT_STARTED` —
    /// measured 59-85 ms later. Returning before that would put the clip's
    /// first frames outside the file.
    ///
    /// OBS accepts `StartRecord` even when the recording then fails to start.
    /// Measured on OBS 32.2.2, twice:
    /// - an encoder setting changed without rebuilding the outputs: the
    ///   request succeeded, OBS opened a "Failed to start recording" box and
    ///   nothing was recorded;
    /// - a `StartRecord` sent the moment the previous file was finalised (a
    ///   block whose `STOP_RECORD` was missed, so stop and start came back to
    ///   back): accepted and ignored, no box.
    ///
    /// So a start that doesn't happen is sent once more, and when OBS still
    /// answers "not recording", that is OBS refusing, not the connection
    /// failing: no reconnect, and the batch is told why.
    ///
    /// The second case is OBS's last recording still finishing (#2027).
    /// obs-websocket's `StartRecord` checks the frontend's flag, which drops
    /// at the `STOPPED` event, but OBS's own start button then returns
    /// silently while the output itself is still active, and it stays active
    /// until the encoder has caught up: 2 s after `STOPPED` with OBS behind
    /// on encoding. `GetRecordStatus` reads that output, so in that gap it
    /// answers "recording" about the last clip, and a start trusting it was
    /// counted as recording when nothing was. So the start first waits, up
    /// to `RECORD_SETTLE_TIMEOUT` and checking `cancel`, until OBS says it
    /// is not recording; after that, "recording" can only be this start.
    ///
    /// Only then is OBS pointed at `dir` (`set_record_directory`): OBS
    /// refuses a new folder while a recording runs, so a recording the batch
    /// never stopped (started in OBS by hand, or a stop OBS lost) refused the
    /// folder and skipped the clip with the batch playing on; it now runs the
    /// wait out and ends the batch with `obs_still_stopping`'s reason.
    ///
    /// Returns when the start was read: the `OUTPUT_STARTED` event's arrival,
    /// or, when only a status check found it running, that check's answer,
    /// which is as late as the start can have been. The capture holds it
    /// against the clip's `START_RECORD` marker (#1109).
    pub fn start_record(
        &mut self,
        dir: &str,
        cancel: &AtomicBool,
    ) -> Result<RecordStarted, ObsError> {
        self.start_record_within(dir, cancel, RECORD_SETTLE_TIMEOUT)
    }

    /// `start_record` with the wait for the last recording given `settle`.
    fn start_record_within(
        &mut self,
        dir: &str,
        cancel: &AtomicBool,
        settle: Duration,
    ) -> Result<RecordStarted, ObsError> {
        let waited_for_previous = self.wait_for_previous_stop(cancel, settle)?;
        self.set_record_directory(dir)?;
        let asked = Instant::now();
        let started = || {
            let at = Instant::now();
            RecordStarted {
                at,
                earliest: earliest_start(asked, at),
                waited_for_previous,
            }
        };
        for (attempt, wait) in [RECORD_START_FIRST_WAIT, RECORD_START_TIMEOUT]
            .into_iter()
            .enumerate()
        {
            if let Err(e) = self.request("StartRecord", json!({})) {
                // A slow first start that began after all is "output running".
                if attempt == 0 || e.is_transport() || !self.is_recording().unwrap_or(false) {
                    return Err(e);
                }
                return Ok(started());
            }
            if self
                .wait_for_record_state("OBS_WEBSOCKET_OUTPUT_STARTED", wait)
                .is_some()
            {
                return Ok(started());
            }
            match self.is_recording() {
                Ok(true) => return Ok(started()),
                Ok(false) => {}
                Err(_) => {
                    return Err(ObsError::Transport(
                        "OBS never reported that recording started".into(),
                    ));
                }
            }
        }
        Err(ObsError::Request {
            request: "StartRecord".into(),
            detail: START_REFUSED.into(),
        })
    }

    /// Waits until OBS says it is not recording, for `start_record`.
    /// `None` when it wasn't recording at the first ask, else how long the
    /// last recording took to finish. A recording still running after
    /// `timeout` is a refused start, like `START_REFUSED`: OBS would ignore
    /// the start, and every later clip would wait the same way.
    ///
    /// When OBS refuses the very first status request (rather than the
    /// connection failing), the wait can't tell, so the start goes ahead: a
    /// `SetRecordDirectory` OBS refuses then skips the clip, as before this
    /// wait. A refused request after OBS has answered "recording" counts as
    /// still recording (`wait_until_not_recording`), so the wait runs on to
    /// its timeout and ends the batch rather than starting into a recording.
    fn wait_for_previous_stop(
        &mut self,
        cancel: &AtomicBool,
        timeout: Duration,
    ) -> Result<Option<Duration>, ObsError> {
        match self.wait_until_not_recording(cancel, timeout) {
            Ok(Settled::NotRecording { waited }) => Ok(waited),
            Ok(Settled::StillRecording) => Err(still_stopping(timeout)),
            Err(e @ ObsError::Request { .. }) => {
                crate::log_markdown(&crate::messages::obs_record_status_refused(&e));
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Asks OBS every `RECORD_SETTLE_POLL` whether it is recording until it
    /// says not, or `timeout` has passed. Cancel is checked before every
    /// ask, the first included, so a cancelled batch sends nothing more.
    /// Once an ask has said "recording", a refused ask counts as still
    /// recording: OBS was recording a moment ago.
    fn wait_until_not_recording(
        &mut self,
        cancel: &AtomicBool,
        timeout: Duration,
    ) -> Result<Settled, ObsError> {
        let since = Instant::now();
        let mut waited = false;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(ObsError::Cancelled);
            }
            let recording = match self.is_recording() {
                Ok(recording) => recording,
                Err(ObsError::Request { .. }) if waited => true,
                Err(e) => return Err(e),
            };
            if !recording {
                return Ok(Settled::NotRecording {
                    waited: waited.then(|| since.elapsed()),
                });
            }
            if since.elapsed() >= timeout {
                return Ok(Settled::StillRecording);
            }
            waited = true;
            std::thread::sleep(RECORD_SETTLE_POLL);
        }
    }

    /// Stops recording and returns the finished file's path.
    ///
    /// Prefers the path from the `STOPPED` event over the one in the request's
    /// own reply: the event fires when the file is finalised, and by then the
    /// file exists. Falls back to the reply's path when the event does not
    /// arrive, since a path that is probably right beats none at all.
    pub fn stop_record(&mut self) -> Result<String, ObsError> {
        let reply = self.request("StopRecord", json!({}))?;
        let reply_path = reply["outputPath"].as_str().unwrap_or_default().to_string();
        let event_path = self
            .wait_for_record_state("OBS_WEBSOCKET_OUTPUT_STOPPED", RECORD_STOP_TIMEOUT)
            .and_then(|e| e["outputPath"].as_str().map(str::to_string))
            .filter(|p| !p.is_empty());
        match event_path.or(if reply_path.is_empty() {
            None
        } else {
            Some(reply_path)
        }) {
            Some(p) => Ok(p),
            None => Err(ObsError::Transport(
                "OBS stopped recording but reported no output path".into(),
            )),
        }
    }

    /// Best-effort stop for cleanup paths.
    ///
    /// Never fails and never blocks long: used from `Drop`, where the only
    /// thing that matters is that OBS is not left recording, and where there is
    /// nobody left to report an error to.
    pub fn stop_record_quietly(&mut self) {
        let _ = self.request("StopRecord", json!({}));
    }

    // ── protocol ─────────────────────────────────────────────────────────────

    fn send(&mut self, v: Value) -> Result<(), ObsError> {
        self.ws
            .send(tungstenite::Message::Text(v.to_string().into()))
            .map_err(|e| ObsError::Transport(format!("send: {e}")))
    }

    fn read_op(&mut self, op: u64, timeout: Duration) -> Option<Value> {
        self.read_until(timeout, |m| {
            (m["op"].as_u64() == Some(op)).then(|| m["d"].clone())
        })
    }

    fn read_until<T>(
        &mut self,
        timeout: Duration,
        mut f: impl FnMut(&Value) -> Option<T>,
    ) -> Option<T> {
        let deadline = Instant::now() + until(self.give_up_at, timeout);
        while Instant::now() < deadline {
            let msg = match self.ws.read() {
                Ok(m) => m,
                // A read timeout is "nothing yet", not a failure — that is what
                // makes the overall deadline enforceable.
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(_) => return None,
            };
            let text = match msg {
                tungstenite::Message::Text(t) => t.to_string(),
                tungstenite::Message::Close(frame) => {
                    self.last_close = Some(match frame {
                        Some(fr) => format!("code {} — {}", u16::from(fr.code), fr.reason),
                        None => "closed with no detail".to_string(),
                    });
                    return None;
                }
                _ => continue,
            };
            let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if let Some(found) = f(&parsed) {
                return Some(found);
            }
        }
        None
    }

    pub(super) fn request(&mut self, request_type: &str, data: Value) -> Result<Value, ObsError> {
        self.next_id += 1;
        let id = format!("dodstudio-{}", self.next_id);
        self.send(json!({
            "op": 6,
            "d": { "requestType": request_type, "requestId": id, "requestData": data }
        }))?;

        let give_up_at = Instant::now() + until(self.give_up_at, REQUEST_TIMEOUT);
        let response = self
            .read_until(REQUEST_TIMEOUT, |m| {
                if m["op"].as_u64() != Some(7) {
                    return None;
                }
                if m["d"]["requestId"].as_str() != Some(id.as_str()) {
                    return None;
                }
                Some(m["d"].clone())
            })
            .ok_or_else(|| {
                // Earlier than that, the connection went.
                let still_there = Instant::now() >= give_up_at;
                ObsError::Transport(obs_setup::no_answer(request_type, still_there))
            })?;

        let status = &response["requestStatus"];
        if status["result"].as_bool() == Some(true) {
            return Ok(response["responseData"].clone());
        }
        let detail = match status["code"].as_i64() {
            Some(NOT_READY_CODE) => obs_setup::NOT_READY.to_string(),
            _ => format!(
                "{} {}",
                status["comment"].as_str().unwrap_or("refused"),
                code_text(&status["code"])
            ),
        };
        Err(ObsError::Request {
            request: request_type.to_string(),
            detail,
        })
    }

    fn wait_for_record_state(&mut self, state: &str, timeout: Duration) -> Option<Value> {
        let want = state.to_string();
        self.read_until(timeout, |m| {
            if m["op"].as_u64() != Some(5) {
                return None;
            }
            if m["d"]["eventType"].as_str() != Some("RecordStateChanged") {
                return None;
            }
            let d = &m["d"]["eventData"];
            (d["outputState"].as_str() == Some(want.as_str())).then(|| d.clone())
        })
    }
}

/// `wait`, cut short to end at `give_up_at`. Never zero, which a socket
/// refuses as a timeout.
fn until(give_up_at: Option<Instant>, wait: Duration) -> Duration {
    let left = give_up_at.map_or(wait, |at| at.saturating_duration_since(Instant::now()));
    wait.min(left).max(Duration::from_millis(1))
}

/// Opens `host` (`name:port`), trying each of its addresses.
fn open_socket(host: &str, give_up_at: Option<Instant>) -> std::io::Result<TcpStream> {
    let mut failed = std::io::ErrorKind::AddrNotAvailable.into();
    for address in host.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, until(give_up_at, CONNECT_TIMEOUT)) {
            Ok(stream) => return Ok(stream),
            Err(e) => failed = e,
        }
    }
    Err(failed)
}

/// obs-websocket v5 authentication.
///
/// ```text
/// secret = base64(sha256(password + salt))
/// auth   = base64(sha256(secret + challenge))
/// ```
///
/// Getting this wrong does not look like a bug: OBS simply never sends
/// `Identified`, and it reads as a wrong password no matter what is actually
/// wrong. Hence the test below, pinned against an independent implementation.
fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};

    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = b64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    b64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the fakes are told to record; they never write there.
    const DIR: &str = "C:/fake/take0000/all";

    /// Pins the handshake against OpenSSL rather than a published vector.
    ///
    /// The four algorithm steps are quoted from obs-websocket's
    /// `docs/generated/protocol.md`; the value below is this input run through
    /// OpenSSL, which agrees with `auth_string` to the character:
    ///
    /// ```text
    /// SECRET=$(printf '%s' "supersecretpassword${SALT}" \
    ///   | openssl dgst -sha256 -binary | openssl base64 -A)
    /// printf '%s' "${SECRET}${CHAL}" \
    ///   | openssl dgst -sha256 -binary | openssl base64 -A
    /// ```
    ///
    /// Said plainly so nobody later "fixes" this against a mismatched example:
    /// two independent implementations of the quoted steps agree, and that is
    /// what is being asserted.
    #[test]
    fn auth_string_matches_an_independent_implementation() {
        assert_eq!(
            auth_string(
                "supersecretpassword",
                "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
                "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="
            ),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    /// The intermediate secret is base64 of the *binary* digest, not of its hex
    /// rendering — the easiest way to get this wrong, and it fails silently as
    /// an auth rejection.
    #[test]
    fn secret_is_base64_of_the_binary_digest() {
        use base64::Engine as _;
        use sha2::{Digest, Sha256};
        let secret = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(
            b"supersecretpasswordlM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
        ));
        assert_eq!(secret, "H1IfVz1pSREUQzbFTVnX/Tyb+gMhMik5x7yUBCY0PTs=");
    }

    /// A wrong password and a broken handshake produce the same silence from
    /// OBS, so the distinction has to survive into the error type or the user
    /// gets told to check a password that is already correct.
    #[test]
    fn auth_errors_distinguish_a_wrong_password_from_everything_else() {
        let wrong = ObsError::Auth {
            wrong_password: true,
            detail: "code 4009 — Authentication failed.".into(),
        };
        assert!(wrong.to_string().contains("rejected the password"));

        let other = ObsError::Auth {
            wrong_password: false,
            detail: "code 4008 — unsupported rpc version".into(),
        };
        assert!(!other.to_string().contains("rejected the password"));
        assert!(other.to_string().contains("4008"));
    }

    /// A `StartRecord` OBS accepts but never starts gets exactly one more,
    /// and one that starts first time is never sent twice.
    #[test]
    fn a_start_obs_ignored_is_sent_once_more_and_never_twice_when_it_started() {
        use super::super::fake_obs::{Reply, serve};

        let mut starts = 0;
        let mut recording = false;
        let obs = serve(move |kind, _| match kind {
            "StartRecord" => {
                starts += 1;
                if starts == 1 {
                    return Reply::ok(json!({}));
                }
                recording = true;
                Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED")
            }
            "GetRecordStatus" => Reply::ok(json!({ "outputActive": recording })),
            _ => Reply::ok(json!({})),
        });
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        client
            .start_record(DIR, &AtomicBool::new(false))
            .expect("the second start records");
        assert_eq!(obs.sent("StartRecord"), 2);

        let obs = serve(|kind, _| match kind {
            "StartRecord" => Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED"),
            _ => Reply::ok(json!({})),
        });
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        client
            .start_record(DIR, &AtomicBool::new(false))
            .expect("starts");
        assert_eq!(obs.sent("StartRecord"), 1);
    }

    /// A first start that was only slow is running by the retry, which OBS
    /// answers "output running": that is a recording, not a failure.
    #[test]
    fn a_slow_first_start_counts_when_the_retry_finds_it_running() {
        use super::super::fake_obs::{Reply, serve};

        let mut starts = 0;
        let obs = serve(move |kind, _| match kind {
            "StartRecord" => {
                starts += 1;
                if starts == 1 {
                    Reply::ok(json!({}))
                } else {
                    Reply::err("The output is already running.")
                }
            }
            // Not yet at the first check, running by the second.
            "GetRecordStatus" => Reply::ok(json!({ "outputActive": starts > 1 })),
            _ => Reply::ok(json!({})),
        });
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let started = client
            .start_record(DIR, &AtomicBool::new(false))
            .expect("the slow start counts");
        assert!(started.at - started.earliest >= RECORD_START_FIRST_WAIT);
        assert_eq!(obs.sent("StartRecord"), 2);
    }

    #[test]
    fn a_prompt_start_is_taken_at_its_word() {
        let asked = Instant::now();
        for (ms, prompt) in [(60, true), (150, true), (200, false), (900, false)] {
            let at = asked + Duration::from_millis(ms);
            let expected = if prompt { at } else { asked };
            assert_eq!(earliest_start(asked, at), expected, "{ms} ms");
        }
    }

    /// OBS's word that comes late, and one that never comes: the recording
    /// may be as old as the ask.
    #[test]
    fn a_start_read_late_may_be_as_old_as_the_ask() {
        use super::super::fake_obs::{Reply, serve};

        let earlier_by = |says_so: bool| {
            let mut recording = false;
            let obs = serve(move |kind, _| match kind {
                "StartRecord" => {
                    recording = true;
                    if !says_so {
                        return Reply::ok(json!({}));
                    }
                    std::thread::sleep(Duration::from_millis(200));
                    Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED")
                }
                "GetRecordStatus" => Reply::ok(json!({ "outputActive": recording })),
                _ => Reply::ok(json!({})),
            });
            let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
            let started = client
                .start_record(DIR, &AtomicBool::new(false))
                .expect("starts");
            assert_eq!(obs.sent("StartRecord"), 1);
            started.at - started.earliest
        };
        assert!(earlier_by(true) >= Duration::from_millis(200), "late word");
        assert!(earlier_by(false) >= RECORD_START_FIRST_WAIT, "no word");
    }

    /// A fake OBS whose last recording is still finishing until `stops_in`
    /// has passed (#2027): until then `GetRecordStatus` says "recording" and
    /// a `StartRecord` is accepted and ignored, as OBS's own start button
    /// does while the output is active. Its `bool` is whether a start took.
    fn obs_still_stopping(
        stops_in: Duration,
    ) -> (super::super::fake_obs::FakeObs, std::sync::Arc<AtomicBool>) {
        use super::super::fake_obs::{Reply, serve};

        let stopped_at = Instant::now() + stops_in;
        let recording = std::sync::Arc::new(AtomicBool::new(false));
        let started = std::sync::Arc::clone(&recording);
        let obs = serve(move |kind, _| {
            let finishing = Instant::now() < stopped_at;
            match kind {
                "StartRecord" if finishing => Reply::ok(json!({})),
                "StartRecord" => {
                    started.store(true, Ordering::Relaxed);
                    Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED")
                }
                "GetRecordStatus" => Reply::ok(json!({
                    "outputActive": finishing || started.load(Ordering::Relaxed)
                })),
                _ => Reply::ok(json!({})),
            }
        });
        (obs, recording)
    }

    /// The lost clip of #2027: OBS's last recording still finishing past
    /// the first start's 750 ms wait. The "recording" OBS answers then is
    /// the last clip's, so the start waits it out and only then starts.
    #[test]
    fn a_start_waits_for_the_last_recording_to_finish_rather_than_trust_it() {
        let (obs, recording) = obs_still_stopping(Duration::from_millis(1500));
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let started = client
            .start_record(DIR, &AtomicBool::new(false))
            .expect("starts once the last recording has finished");
        assert!(
            recording.load(Ordering::Relaxed),
            "start_record said recording, but OBS never started"
        );
        assert_eq!(obs.sent("StartRecord"), 1, "sent once it would take");
        assert!(
            started
                .waited_for_previous
                .is_some_and(|w| w >= Duration::from_millis(1400)),
            "says how long it waited: {:?}",
            started.waited_for_previous
        );
    }

    /// A start with nothing to wait for says it waited for nothing.
    #[test]
    fn a_start_after_a_finished_recording_does_not_wait() {
        let (obs, _) = obs_still_stopping(Duration::ZERO);
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let started = client
            .start_record(DIR, &AtomicBool::new(false))
            .expect("starts");
        assert_eq!(started.waited_for_previous, None);
        assert_eq!(obs.sent("StartRecord"), 1);
    }

    /// A last recording that never finishes is a refused start, with why,
    /// and no `StartRecord` OBS would ignore.
    #[test]
    fn a_last_recording_that_never_finishes_refuses_the_start() {
        let (obs, _) = obs_still_stopping(Duration::from_secs(3600));
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let err = client
            .wait_for_previous_stop(&AtomicBool::new(false), Duration::from_millis(300))
            .expect_err("never finished");
        assert!(
            matches!(&err, ObsError::Request { request, detail }
                if request == "StartRecord"
                    && detail.contains("still recording")
                    && detail.contains("not stop")),
            "names both causes: {err}"
        );
        assert_eq!(obs.sent("StartRecord"), 0);
    }

    /// Cancel pressed while the wait runs ends it within a poll or two,
    /// without a start.
    #[test]
    fn cancel_ends_the_wait_for_the_last_recording() {
        let (obs, _) = obs_still_stopping(Duration::from_secs(3600));
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let press = std::sync::Arc::clone(&cancel);
        let presser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            press.store(true, Ordering::Relaxed);
        });
        let at = Instant::now();
        let err = client.start_record(DIR, &cancel).expect_err("cancelled");
        presser.join().unwrap();
        assert!(matches!(err, ObsError::Cancelled), "got: {err}");
        assert!(at.elapsed() < Duration::from_secs(1));
        assert_eq!(obs.sent("StartRecord"), 0);
    }

    /// A batch already cancelled sends no start, even with OBS idle: the
    /// start would otherwise wait up to 15 s for `OUTPUT_STARTED`.
    #[test]
    fn a_cancelled_batch_sends_no_start_even_with_obs_idle() {
        let (obs, recording) = obs_still_stopping(Duration::ZERO);
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let err = client
            .start_record(DIR, &AtomicBool::new(true))
            .expect_err("cancelled");
        assert!(matches!(err, ObsError::Cancelled), "got: {err}");
        assert_eq!(obs.sent("StartRecord"), 0);
        assert_eq!(obs.sent("SetRecordDirectory"), 0);
        assert!(!recording.load(Ordering::Relaxed));
    }

    /// OBS refuses a new record folder while a recording runs, as real OBS
    /// does (code 500, seen live with a recording started in OBS by hand).
    /// The folder is set only once the wait has seen OBS stop, so a
    /// recording that ends inside the wait no longer skips the clip.
    #[test]
    fn the_record_folder_is_set_only_once_the_last_recording_has_finished() {
        use super::super::fake_obs::{Reply, serve};

        let stopped_at = Instant::now() + Duration::from_millis(500);
        let obs = serve(move |kind, _| {
            let running = Instant::now() < stopped_at;
            match kind {
                "GetRecordStatus" => Reply::ok(json!({ "outputActive": running })),
                "SetRecordDirectory" if running => Reply::err("recording is active"),
                "StartRecord" => {
                    Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED")
                }
                _ => Reply::ok(json!({})),
            }
        });
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let started = client
            .start_record(DIR, &AtomicBool::new(false))
            .expect("the folder is set after the wait, so it is taken");
        assert!(started.waited_for_previous.is_some());
        assert_eq!(obs.sent("SetRecordDirectory"), 1);
        assert_eq!(obs.sent("StartRecord"), 1);
    }

    /// A status OBS refuses during the wait can't say the last recording is
    /// still running, so the start goes ahead: its own refusal, if any, is
    /// what ends the batch with a reason.
    #[test]
    fn a_refused_status_during_the_wait_still_starts() {
        use super::super::fake_obs::{Reply, serve};

        let obs = serve(|kind, _| match kind {
            "GetRecordStatus" => Reply::err("not ready"),
            "StartRecord" => Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED"),
            _ => Reply::ok(json!({})),
        });
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let started = client
            .start_record(DIR, &AtomicBool::new(false))
            .expect("starts");
        assert_eq!(started.waited_for_previous, None);
        assert_eq!(obs.sent("StartRecord"), 1);
    }

    /// A batch connecting while the last batch's final clip is still
    /// stopping is not refused as "already recording" (#2027).
    #[test]
    fn a_batch_start_waits_out_a_recording_still_finishing() {
        let (obs, _) = obs_still_stopping(Duration::from_millis(300));
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let waited = client
            .refuse_if_busy(&AtomicBool::new(false))
            .expect("the last recording finished within the settle");
        assert!(
            waited.is_some_and(|w| w >= SETTLE_WAIT_WORTH_LOGGING),
            "says how long it waited, for the log: {waited:?}"
        );
    }

    /// A status OBS refuses after it has said "recording" counts as still
    /// recording: the wait runs to its timeout and ends the batch, rather
    /// than starting into the recording, where OBS refuses the folder and
    /// the clip would only be skipped.
    #[test]
    fn a_refused_status_after_recording_keeps_waiting_and_ends_the_batch() {
        use super::super::fake_obs::{Reply, serve};

        let refusing_from = Instant::now() + Duration::from_millis(200);
        let obs = serve(move |kind, _| match kind {
            "GetRecordStatus" if Instant::now() < refusing_from => {
                Reply::ok(json!({ "outputActive": true }))
            }
            "GetRecordStatus" => Reply::err("not ready"),
            "SetRecordDirectory" => Reply::err("recording is active"),
            _ => Reply::ok(json!({})),
        });
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let err = client
            .start_record_within(DIR, &AtomicBool::new(false), Duration::from_millis(600))
            .expect_err("still recording as far as the wait knows");
        assert!(
            matches!(&err, ObsError::Request { request, .. } if request == "StartRecord"),
            "ends the batch: {err}"
        );
        assert_eq!(obs.sent("SetRecordDirectory"), 0);
        assert_eq!(obs.sent("StartRecord"), 0);
    }

    /// A recording that keeps running (the user's own) is still refused.
    #[test]
    fn a_batch_start_still_refuses_a_recording_that_keeps_running() {
        let (obs, _) = obs_still_stopping(Duration::from_secs(3600));
        let mut client = ObsClient::connect(&obs.url, "").expect("connect to the fake");
        let err = client
            .refuse_if_busy_within(&AtomicBool::new(false), Duration::from_millis(300))
            .expect_err("still recording");
        assert!(err.to_string().contains("already recording"), "got: {err}");
    }

    /// OBS holds a request up while a question box of its own is open, which
    /// the user may not see. An OBS that went away asks nothing.
    #[test]
    fn a_request_nobody_answers_points_at_a_box_in_obs() {
        use super::super::fake_obs::{Reply, serve_all};

        for closed in [false, true] {
            let obs = serve_all(move |_, _| {
                if !closed {
                    std::thread::sleep(Duration::from_secs(5));
                }
                (!closed).then(|| Reply::ok(json!({})))
            });
            let give_up_at = Some(Instant::now() + Duration::from_secs(1));
            let mut client = ObsClient::connect_until(&obs.url, "", give_up_at).expect("connects");
            let err = client.set_profile("Mine").expect_err("no answer");
            assert!(err.is_transport());
            assert_eq!(
                !closed,
                err.to_string().contains("a box of its own"),
                "{err}"
            );
        }
    }

    /// The wait for the last recording plus a first-try start must leave
    /// the game's own wait for the go-ahead time to spare, or every clip
    /// that waited plays on unrecorded.
    #[test]
    fn the_settle_wait_stays_under_the_games_wait() {
        assert!(RECORD_SETTLE_TIMEOUT + RECORD_START_FIRST_WAIT < GAME_RECORDING_WAIT_MAX);
        assert!(BUSY_SETTLE_TIMEOUT < RECORD_SETTLE_TIMEOUT);
    }

    /// OBS needs ~1.06s to finalise a file; HLAE's merge guard is 0.5s. If
    /// this ever drops below the OBS finalise time, takes start disappearing.
    #[test]
    fn obs_take_separation_clears_the_measured_finalise_time() {
        assert!(
            OBS_TAKE_SEPARATION_SECONDS > 1.065,
            "OBS took ~1.065s to finalise a file; a shorter guard loses takes"
        );
        assert!(
            OBS_TAKE_SEPARATION_SECONDS > crate::patch::builder::MIN_TAKE_SEPARATION_SECONDS,
            "the OBS guard must be looser than the HLAE one, not tighter"
        );
    }
}
