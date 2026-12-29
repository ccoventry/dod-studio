//! Watch in Game (#2113): a highlight's capture batch turned into one that
//! only plays it, with the game in front and its sound on, so a look can be
//! seen without a capture and a render.
//!
//! The batch is planned exactly as a capture's (`build_batch_queue`, the same
//! Initial and Scheduled Commands, the same seek and pre-roll), then its file
//! (`runtime_batch`) loses every line that records or that only a capture
//! needs ([`watch_file`]):
//!
//! - `sys_record_start`, `sys_record_stop` and each clip's take route alias
//!   (`<demo>_route_<N>`, which names the take folder; in AGR mode it also
//!   sets `host_framerate`, which a watch must not);
//! - the `START_RECORD`, `STOP_RECORD` and `BATCH_COMPLETE` echoes: nothing
//!   records, and the hook quits a game whose `BATCH_COMPLETE` no Studio
//!   reads (goldsrc-hooks `batch_end.rs`), which would close the game while
//!   the clip is being watched;
//! - the `end sys_capture_done_path` line, the capture's done signal;
//! - OBS mode's wait for OBS to record each clip (#1109), which no OBS
//!   answers in a watch;
//! - the stay-behind and run-in-background init lines, so the game stays in
//!   front.
//!
//! What is left plays the clip from its pre-roll with every look line of a
//! capture, recording-only ones (`mirv_movie_*`, `mirv_matte_*`) included:
//! they change nothing on screen, only in a recording, which the button's
//! hint says ([`recording_only`]).
//!
//! At the clip's end the demo pauses ([`pause_at_clip_end`]): the batch ends
//! where the capture's last recording would stop, and its `end` lines are the
//! stock `dem_pause 1` (DemoPlayer.dll, both builds) and a [`PAUSED_MARKER`]
//! echo for Studio's activity log. Ending the batch there, rather than
//! pausing inside it, leaves no batch running while the demo sits paused, so
//! nothing that waits on a batch (`dem_forcehltv`, a review, Load Demo) is
//! held up by it, and the demo bar's play button, or `dem_pause 0`, plays on
//! as from any pause. The lines a capture runs after the clip (its Scheduled
//! Commands' "after" lines, the next clip's fast-forward) are left out with
//! it: run at the pause they would change the paused frame.
//!
//! The progress Studio shows from the click to the pre-roll is read off the
//! same markers a capture echoes ([`stage_of`]).

use crate::obs::log_tail::{Marker, MarkerKind};
use crate::patch::builder::{RUN_IN_BACKGROUND, STAY_BEHIND};
use crate::patch::runtime_batch::RuntimeBatch;

/// The batch file Watch in Game writes, beside a capture's in AppData: its
/// own, so a capture's file is never overwritten by a watch.
pub const FILE_NAME: &str = "dodstudio_watch.txt";

/// Commands that only show in a recording, not on screen (#2096's finding).
pub const RECORDING_ONLY_PREFIXES: &[&str] = &["mirv_movie_", "mirv_matte_"];

/// The batch's markers a watch leaves out: nothing records, and
/// `BATCH_COMPLETE` would make the hook close a game no Studio reads.
const DROPPED_MARKERS: &[&str] = &["START_RECORD", "STOP_RECORD", "BATCH_COMPLETE"];

/// The helper cfg aliases that record (`builder/helper_cfg.rs`).
const RECORD_ALIASES: &[&str] = &["sys_record_start", "sys_record_stop"];

/// Whether `command` is a clip's take route alias, `<demo>_route_<N>`.
fn is_route_alias(command: &str) -> bool {
    command.rsplit_once("_route_").is_some_and(|(demo, n)| {
        !demo.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
    }) && !command.contains(char::is_whitespace)
}

/// Whether `command` echoes one of [`DROPPED_MARKERS`].
fn is_dropped_marker(command: &str) -> bool {
    command.starts_with("echo")
        && command
            .split_once("[dod-studio]")
            .is_some_and(|(_, label)| {
                let head = label
                    .trim()
                    .trim_matches('"')
                    .split([' ', '-', '"'])
                    .next()
                    .unwrap_or("");
                DROPPED_MARKERS.contains(&head)
            })
}

/// Whether a timed or init command is one a watch leaves out.
fn dropped_command(command: &str) -> bool {
    let command = command.trim();
    let first = command.split_whitespace().next().unwrap_or("");
    RECORD_ALIASES.contains(&command)
        || is_route_alias(command)
        || is_dropped_marker(command)
        || command == crate::patch::runtime_batch::WAIT_FOR_RECORDING
        || first == RUN_IN_BACKGROUND
        || first == STAY_BEHIND
}

/// The watch's batch file from a capture's (`runtime_batch::batch_file_playing`):
/// the same file without the lines the module doc lists, ending in a pause
/// at the clip's end ([`pause_at_clip_end`]).
pub fn watch_file(capture_file: &str) -> String {
    let pause = clip_end(capture_file);
    let kept: Vec<&str> = capture_file
        .lines()
        .filter(|line| {
            let mut fields = line.split('\t');
            match fields.next() {
                Some("init") => !fields.next().is_some_and(dropped_command),
                Some("at") => !fields.nth(1).is_some_and(dropped_command),
                Some("end") => false,
                _ => true,
            }
        })
        .collect();
    let mut out = match &pause {
        Some(end) => pause_at_clip_end(&kept, end),
        None => kept.iter().map(|l| l.to_string()).collect(),
    }
    .join("\n");
    out.push('\n');
    out
}

/// The command that pauses the demo at the clip's end: the stock one
/// (DemoPlayer.dll, both builds, `docs/goldsrc_viewdemo.md`).
pub const PAUSE: &str = "dem_pause 1";

/// The marker a watch echoes as the demo pauses, followed by the clip's end
/// on the demo player's clock as the batch file wrote it.
pub const PAUSED_MARKER: &str = "WATCH_PAUSED";

/// Where the clip ends, as the batch file writes the time: the last
/// `sys_record_stop`, the capture's last recorded frame.
struct ClipEnd {
    /// The time's text, as written (`132.000`).
    text: String,
    seconds: f64,
}

/// The capture file's [`ClipEnd`], `None` when it records nothing or its
/// last stop's time does not parse (never an earlier clip's stop).
fn clip_end(capture_file: &str) -> Option<ClipEnd> {
    let at = capture_file.lines().rev().find_map(|line| {
        let mut fields = line.split('\t');
        if fields.next() != Some("at") {
            return None;
        }
        let at = fields.next()?;
        (fields.next()?.trim() == "sys_record_stop").then_some(at)
    })?;
    Some(ClipEnd {
        text: at.to_string(),
        seconds: at.parse().ok()?,
    })
}

/// The time an `at`, `seek` or `next` line runs at, `None` for any other.
fn line_time(line: &str) -> Option<f64> {
    let mut fields = line.split('\t');
    match fields.next()? {
        "at" | "seek" | "next" => fields.next()?.parse().ok(),
        _ => None,
    }
}

/// `lines` (one demo's batch, its capture lines gone) ending at `end`: in the
/// last pass (after the last `back`, #1085) every line timed after the
/// clip's end is left out and the demo's `next` moves to it, so the batch is
/// done on the frame the capture would stop recording; the `end` lines then
/// pause the demo and echo [`PAUSED_MARKER`].
fn pause_at_clip_end(lines: &[&str], end: &ClipEnd) -> Vec<String> {
    let last_pass = lines
        .iter()
        .rposition(|l| l.starts_with("back\t") || l.starts_with("demo\t"))
        .map_or(0, |i| i + 1);
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 2);
    for (i, line) in lines.iter().enumerate() {
        if i >= last_pass && line.starts_with("next\t") {
            out.push(format!("next\t{}", end.text));
        } else if i >= last_pass && line_time(line).is_some_and(|t| t > end.seconds) {
            continue;
        } else {
            out.push(line.to_string());
        }
    }
    out.push(format!("end\t{PAUSE}"));
    out.push(format!(
        "end\techo \"[dod-studio] {PAUSED_MARKER} {}\"",
        end.text
    ));
    out
}

/// The window setting a watch sends: the game stays in front.
pub fn window_lines() -> Vec<String> {
    vec![format!("{STAY_BEHIND} 0")]
}

/// What is sent to the game for a watch, open or just started: stop what it
/// is doing and load the helper cfg (`batch_reuse::REUSE_LINES`, as a batch in
/// the open game does), stay in front, the Players' box (#428), then the
/// batch's start line.
pub fn watch_lines(
    batch: &RuntimeBatch,
    player_overrides: Option<bool>,
    hook_dll: bool,
) -> Vec<String> {
    let early: Vec<String> = crate::patch::batch_reuse::REUSE_LINES
        .iter()
        .map(|l| l.to_string())
        .chain(window_lines())
        .collect();
    let mut lines = crate::game_handoff::with_player_overrides(early, player_overrides, hook_dll);
    lines.extend(crate::patch::runtime_batch::start_lines(batch));
    lines
}

/// The user's Initial and Scheduled Commands that show only in a recording,
/// each once, in the order given: what the Watch in Game hint names.
pub fn recording_only<'a>(commands: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for command in commands {
        let command = command.trim();
        if RECORDING_ONLY_PREFIXES
            .iter()
            .any(|p| command.starts_with(p))
            && !found.iter().any(|f| f == command)
        {
            found.push(command.to_string());
        }
    }
    found
}

/// Where a watch stands, from the click to the pause at the clip's end.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchStage {
    /// The batch is with the game, which is loading the demo.
    Loading,
    /// The demo has loaded and the game is seeking to the clip.
    Seeking,
    /// The pre-roll plays at normal speed: the clip is on screen.
    AtPreRoll,
    /// The clip has ended and the demo paused there; the clip's end on the
    /// demo player's clock, as the batch file wrote it.
    Paused(String),
    /// The hook skipped the demo or could not read the batch, in its words.
    Problem(String),
}

/// The hook's batch problem marker (goldsrc-hooks `batch.rs`).
const BATCH_PROBLEM: &str = "BATCH_PROBLEM";

/// The stage `marker` moves a watch to, `None` when it moves nothing.
pub fn stage_of(marker: &Marker) -> Option<WatchStage> {
    match marker.kind {
        MarkerKind::DemoStart | MarkerKind::NextClip => Some(WatchStage::Seeking),
        MarkerKind::SpeedFlush => Some(WatchStage::AtPreRoll),
        MarkerKind::Other => {
            if let Some(at) = marker.label.strip_prefix(PAUSED_MARKER) {
                return (at.is_empty() || at.starts_with(' '))
                    .then(|| WatchStage::Paused(at.trim().to_string()));
            }
            let (head, why) = marker.label.split_once('\t').unwrap_or((&marker.label, ""));
            (head.trim() == BATCH_PROBLEM).then(|| {
                let why = why.trim();
                WatchStage::Problem(if why.is_empty() {
                    head.trim().to_string()
                } else {
                    why.to_string()
                })
            })
        }
        _ => None,
    }
}

/// Follows one watch's markers to its pre-roll, then to the pause at the
/// clip's end. Each counts only once the demo has loaded: an older batch's
/// marker still waiting on the pipe must not end the wait before the demo
/// is even read.
#[derive(Debug, Default)]
pub struct WatchProgress {
    seeking: bool,
}

impl WatchProgress {
    /// The stage `seen` (from [`stage_of`]) moves this watch to, `None` when
    /// it moves nothing: each stage is reported once, in order.
    pub fn advance(&mut self, seen: Option<WatchStage>) -> Option<WatchStage> {
        match seen? {
            WatchStage::Seeking if !self.seeking => {
                self.seeking = true;
                Some(WatchStage::Seeking)
            }
            WatchStage::AtPreRoll if self.seeking => Some(WatchStage::AtPreRoll),
            WatchStage::Paused(at) if self.seeking => Some(WatchStage::Paused(at)),
            WatchStage::Problem(why) => Some(WatchStage::Problem(why)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obs::log_tail::parse_marker;

    /// The Watch hint's list on the page (`watch_in_game_logic.js`) is this one.
    #[test]
    fn the_pages_recording_only_prefixes_are_these() {
        let js = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../studio/src/watch_in_game_logic.js"),
        )
        .unwrap();
        let line = js
            .lines()
            .find(|l| l.starts_with("const RECORDING_ONLY_PREFIXES = "))
            .expect("RECORDING_ONLY_PREFIXES in watch_in_game_logic.js");
        let quoted: Vec<String> = RECORDING_ONLY_PREFIXES
            .iter()
            .map(|p| format!("'{p}'"))
            .collect();
        assert_eq!(
            line,
            format!("const RECORDING_ONLY_PREFIXES = [{}];", quoted.join(", "))
        );
    }

    /// The golden direct-to-video batch file (`builder/golden`), a real
    /// capture's as `build_batch_queue` plans it.
    fn golden_batch() -> String {
        let text = include_str!("builder/golden/direct_to_video.txt");
        let start = text.find("== batch file\n").unwrap() + "== batch file\n".len();
        let end = text.find("== helper cfg").unwrap();
        text[start..end].to_string()
    }

    #[test]
    fn a_watch_records_nothing_and_never_ends_the_game() {
        let watch = watch_file(&golden_batch());
        for gone in [
            "sys_record_start",
            "sys_record_stop",
            "_route_",
            "START_RECORD",
            "STOP_RECORD",
            "BATCH_COMPLETE",
            "sys_capture_done_path",
            "ds_capture_run_in_background",
            "ds_capture_stay_behind",
        ] {
            assert!(!watch.contains(gone), "{gone} left in:\n{watch}");
        }
        // The only `end` lines are the pause's.
        let ends: Vec<&str> = watch.lines().filter(|l| l.starts_with("end")).collect();
        assert_eq!(
            ends,
            [
                "end\tdem_pause 1",
                "end\techo \"[dod-studio] WATCH_PAUSED 214.000\""
            ]
        );
    }

    #[test]
    fn a_watch_ends_and_pauses_on_the_clips_last_recorded_frame() {
        let watch = watch_file(&golden_batch());
        let last_demo = &watch[watch.rfind("demo\t").unwrap()..];
        // The capture's last `sys_record_stop` is at 214.000: the demo is
        // done there, and nothing timed later in it runs.
        assert!(last_demo.lines().any(|l| l == "next\t214.000"));
        assert!(!last_demo.contains("next\t215.010"));
        assert!(!last_demo.contains("r_drawviewmodel 1"));
        assert!(!last_demo.contains("CUSTOM_CMD2_AFTER"));
        assert!(last_demo.contains("at\t208.010\tr_drawviewmodel 0"));
        // Earlier demos keep their own ends.
        assert!(watch.lines().any(|l| l == "next\t133.000"));
        assert!(watch.lines().any(|l| l == "at\t132.010\tr_drawviewmodel 1"));
        assert!(watch.ends_with(
            "next\t214.000\nend\tdem_pause 1\nend\techo \"[dod-studio] WATCH_PAUSED 214.000\"\n"
        ));
    }

    #[test]
    fn a_watch_with_a_second_pass_pauses_at_the_last_pass_and_keeps_the_first() {
        let capture = "dodstudio-batch 1\n\
            demo\tD:/x.dem\n\
            seek\t0.000\t90.000\n\
            at\t100.000\tsys_record_start\n\
            at\t110.000\tsys_record_stop\n\
            at\t110.010\tr_drawviewmodel 1\n\
            back\t111.000\t95.000\n\
            at\t100.000\tsys_record_start\n\
            at\t108.000\tsys_record_stop\n\
            at\t108.010\tr_drawviewmodel 1\n\
            next\t109.000\n\
            end\tsys_capture_done_path\n";
        assert_eq!(
            watch_file(capture),
            "dodstudio-batch 1\n\
            demo\tD:/x.dem\n\
            seek\t0.000\t90.000\n\
            at\t110.010\tr_drawviewmodel 1\n\
            back\t111.000\t95.000\n\
            next\t108.000\n\
            end\tdem_pause 1\n\
            end\techo \"[dod-studio] WATCH_PAUSED 108.000\"\n"
        );
    }

    #[test]
    fn a_batch_that_records_nothing_plays_on() {
        let capture = "dodstudio-batch 1\ndemo\tD:/x.dem\nat\t5.000\tmirv_fov 90\nnext\t9.000\n";
        assert_eq!(watch_file(capture), capture);
    }

    #[test]
    fn a_watch_keeps_every_look_and_timing_line_of_the_capture() {
        let capture = golden_batch();
        let watch = watch_file(&capture);
        assert!(watch.starts_with("dodstudio-batch 1\n"));
        for kept in [
            "demo\tD:/demos/charlie_pov.dem",
            "init\tmirv_fov 90",
            "init\tcl_righthand 1",
            "init\tmirv_movie_fps 120",
            "init\tr_decals 256",
            "init\tds_spec_lock 1",
            "seek\t0.000\t94.000",
            "at\t94.000\tsys_fast_forward",
            "at\t124.000\tds_map_clear_decals",
            "at\t124.000\tsys_normal_speed",
            "at\t124.000\techo \"[dod-studio] SPEED_FLUSH - Tick 400\"",
            "at\t0.000\techo \"[dod-studio] DEMO_START 1 4 1\"",
            "at\t128.000\tsys_sound",
            "at\t128.010\tr_drawviewmodel 0",
            "at\t132.010\tr_drawviewmodel 1",
            "at\t322.000\tsys_ramp_on",
            "at\t204.000\tds_spec_target 6",
            "next\t133.000",
        ] {
            assert!(watch.lines().any(|l| l == kept), "{kept} missing:\n{watch}");
        }
        // Only lines are dropped, never changed, but for the clip's end.
        assert!(
            watch
                .lines()
                .filter(|l| !l.starts_with("end") && *l != "next\t214.000")
                .all(|l| capture.lines().any(|c| c == l))
        );
    }

    #[test]
    fn an_obs_batch_never_waits_for_obs_in_a_watch() {
        let text = include_str!("builder/golden/obs.txt");
        let start = text.find("== batch file\n").unwrap() + "== batch file\n".len();
        let end = text.find("== helper cfg").unwrap();
        let capture = &text[start..end];
        assert!(capture.contains("ds_capture_batch wait_for_recording"));
        assert!(!watch_file(capture).contains("wait_for_recording"));
    }

    #[test]
    fn a_route_alias_is_told_from_a_command_that_merely_says_route() {
        assert!(is_route_alias("dodstudio_chain_01_route_0"));
        assert!(is_route_alias("dodstudio_chain_12_route_13"));
        assert!(!is_route_alias("echo my_route_1 x"));
        assert!(!is_route_alias("_route_"));
        assert!(!is_route_alias("dodstudio_chain_01_route_x"));
        assert!(!dropped_command(
            "echo \"[dod-studio] SPEED_FLUSH - Tick 4\""
        ));
        assert!(dropped_command(
            "echo \"[dod-studio] START_RECORD - Tick 4\""
        ));
        assert!(dropped_command("echo \"[dod-studio] BATCH_COMPLETE\""));
        // A user's own Scheduled Command is never taken for a capture line.
        assert!(!dropped_command("mirv_recordmovie_start"));
        assert!(!dropped_command("echo recording"));
    }

    #[test]
    fn a_watch_stops_the_open_game_loads_the_helper_cfg_and_stays_in_front() {
        let batch = RuntimeBatch {
            file: std::path::PathBuf::from("C:/x/dodstudio_watch.txt"),
            reuse_game: Some(5),
            ..RuntimeBatch::default()
        };
        assert_eq!(
            watch_lines(&batch, Some(true), true),
            [
                "ds_demo_review stop",
                "ds_capture_batch stop",
                "disconnect",
                "exec dodstudio_helper.cfg",
                "ds_capture_stay_behind 0",
                "ds_player_overrides 1",
                "ds_capture_batch start \"C:/x/dodstudio_watch.txt\"",
            ]
        );
        assert!(
            !watch_lines(&batch, None, true)
                .iter()
                .any(|l| l.contains("away"))
        );
    }

    #[test]
    fn the_clip_end_is_the_last_stop_and_never_an_earlier_one() {
        let two = "at\t100.000\tsys_record_stop\nat\t132.500\tsys_record_stop\n";
        let end = clip_end(two).unwrap();
        assert_eq!(end.text, "132.500");
        assert_eq!(end.seconds, 132.5);
        // A last stop whose time does not parse: no pause, not the first clip's.
        let bad = "at\t100.000\tsys_record_stop\nat\tsoon\tsys_record_stop\n";
        assert!(clip_end(bad).is_none());
        assert!(clip_end("at\t5.000\tmirv_fov 90\n").is_none());
    }

    #[test]
    fn the_hint_names_each_recording_only_command_once() {
        assert_eq!(
            recording_only([
                "mirv_fov 100",
                " mirv_movie_splitstreams 3",
                "mirv_matte_entities add 10",
                "mirv_movie_splitstreams 3",
                "hud_deathnotice_time 12",
            ]),
            ["mirv_movie_splitstreams 3", "mirv_matte_entities add 10"]
        );
        assert!(recording_only(["mirv_fov 90"]).is_empty());
    }

    #[test]
    fn the_stages_follow_the_markers_to_the_pre_roll() {
        let stage = |line: &str| stage_of(&parse_marker(line).unwrap());
        assert_eq!(
            stage("[dod-studio] DEMO_START 1 1 1"),
            Some(WatchStage::Seeking)
        );
        assert_eq!(
            stage("[dod-studio] NEXT_CLIP 1 1 1 1"),
            Some(WatchStage::Seeking)
        );
        assert_eq!(
            stage("[dod-studio] SPEED_FLUSH - Tick 400"),
            Some(WatchStage::AtPreRoll)
        );
        assert_eq!(
            stage("[dod-studio] WATCH_PAUSED 214.000"),
            Some(WatchStage::Paused("214.000".to_string()))
        );
        assert_eq!(stage("[dod-studio] WATCH_PAUSEDX 1"), None);
        assert_eq!(stage("[dod-studio] AUDIO_SYNC - Tick 800"), None);
        assert_eq!(stage("[dod-studio] CUSTOM_CMD1_BEFORE - Tick 801"), None);
        assert_eq!(
            stage("[dod-studio] BATCH_PROBLEM\tdemo 1 of 1 skipped: it ended early"),
            Some(WatchStage::Problem(
                "demo 1 of 1 skipped: it ended early".to_string()
            ))
        );
    }

    #[test]
    fn a_pre_roll_counts_only_after_the_demo_loaded_and_each_stage_once() {
        let mut progress = WatchProgress::default();
        assert_eq!(progress.advance(None), None);
        assert_eq!(progress.advance(Some(WatchStage::AtPreRoll)), None);
        // An earlier watch's pause still on the pipe ends nothing either.
        assert_eq!(progress.advance(Some(WatchStage::Paused("9".into()))), None);
        assert_eq!(
            progress.advance(Some(WatchStage::Seeking)),
            Some(WatchStage::Seeking)
        );
        assert_eq!(progress.advance(Some(WatchStage::Seeking)), None);
        assert_eq!(
            progress.advance(Some(WatchStage::AtPreRoll)),
            Some(WatchStage::AtPreRoll)
        );
        assert_eq!(
            progress.advance(Some(WatchStage::Paused("214.000".into()))),
            Some(WatchStage::Paused("214.000".into()))
        );
        assert_eq!(
            WatchProgress::default().advance(Some(WatchStage::Problem("x".into()))),
            Some(WatchStage::Problem("x".into()))
        );
    }
}
