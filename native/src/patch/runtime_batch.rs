//! A capture batch the hook DLL runs on the original demos (`ds_capture_batch`,
//! goldsrc-hooks `batch.rs`), instead of patched copies (issue #434, step 3).
//!
//! `build_batch_queue` still plans the batch: the blocks, their take folders,
//! the helper cfg's aliases and every scheduled command with its tick. This
//! module turns that plan into the hook's batch file:
//!
//! - **Ticks become demo-player seconds.** The hook runs commands on the
//!   `viewdemo` clock, the server time each kill's `viewdemo_times` entry is in.
//!   A tick is placed by the nearest kill its clip records: that kill's
//!   `viewdemo` time, plus the playback time between the two frames
//!   (`viewdemo_clock.rs`, which the take plan reads its seconds from too).
//! - **Most of each fast-forward becomes a seek.** Each `sys_fast_forward`
//!   jumps to [`SETTLE_SECONDS`] before the next `sys_normal_speed` (the next
//!   clip's pre-roll) and fast-forwards the rest, as the patched demo does. The
//!   first one, before clip 1, jumps as soon as the demo has loaded; a clip 1
//!   in the recording's first seconds has none. A gap shorter than that is
//!   fast-forwarded whole.
//!
//!   The fast-forwarded stretch is there because a seek moves the demo's clock
//!   but not the engine's client clock (`cl.time`: +6.5 s across an 800 s
//!   seek, measured 2026-10-10). Everything the seek replays on its way --
//!   kill-feed lines, centre text, the clan-match countdown, dead bodies --
//!   lands with a fresh client-clock timestamp and would still be on screen at
//!   the clip. Fast-forward moves both clocks together, so those expire as
//!   they would in a demo played straight through. It is the helper cfg's
//!   `sys_fast_forward`, so it runs uncapped and undrawn here too
//!   (`builder/speed.rs`, #724); the seek's own stepped frames still draw.
//! - **`<demo>_next` becomes `next`.** The hook loads the next demo itself; the
//!   alias (`playdemo` of the next patched copy) would not exist.
//! - Studio adds each demo's file as it was checked (`patch::handed_demos`,
//!   #1978) as it writes the file, so the hook skips one replaced meanwhile.
//! - The 64-byte `build_safe_echos` splitting and the breadcrumbs stay out:
//!   only the markers Studio reads go in.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use crate::patch::builder::block_kill_frames;
use crate::patch::types::{CaptureBlock, CaptureStreak, PatchJob};
use crate::patch::viewdemo_clock::{Clock, clock_for};

/// A batch the hook runs: its file, the copies of demos on another drive it
/// plays from (`patch::source_copies`, for a hook DLL older than #779),
/// which go when it ends, and whether it plays a demo on another drive by
/// its full path (#779).
#[derive(Debug, Clone, Default)]
pub struct RuntimeBatch {
    pub file: PathBuf,
    pub source_copies: Vec<PathBuf>,
    pub other_drives_in_place: bool,
    /// The open game the batch runs in instead of launching one
    /// (`patch::batch_reuse`, #725), by PID.
    pub reuse_game: Option<u32>,
    /// How long each clip records ([`clip_lengths`]).
    pub clip_lengths: ClipLengths,
}

impl RuntimeBatch {
    /// The batch whose file, at `file`, holds `text`: its clip lengths are
    /// read from the very lines the hook runs.
    pub fn new(file: PathBuf, text: &str) -> Self {
        Self {
            file,
            clip_lengths: clip_lengths(text),
            ..Self::default()
        }
    }
}

/// How long each clip of a batch records, by the tick its `START_RECORD`
/// names.
pub type ClipLengths = HashMap<i64, Duration>;

/// The clip lengths a batch file's `text` plans: from each clip's
/// `START_RECORD` to its `STOP_RECORD`, in the demo's own seconds, which is
/// how long the clip takes in OBS mode, played in real time. Two demos' clips
/// can start on one tick; the longer one stands.
fn clip_lengths(text: &str) -> ClipLengths {
    use crate::obs::MarkerKind;
    let mut lengths = ClipLengths::new();
    let mut recording: Option<(i64, f64)> = None;
    for line in text.lines() {
        let mut fields = line.splitn(3, '\t');
        let (keyword, at, command) = (fields.next(), fields.next(), fields.next());
        if keyword == Some("demo") {
            recording = None;
        }
        let (Some("at"), Some(at), Some(command)) = (keyword, at, command) else {
            continue;
        };
        let (Ok(at), Some(marker)) = (
            at.parse::<f64>(),
            command
                .strip_prefix("echo")
                .and_then(crate::obs::log_tail::parse_marker),
        ) else {
            continue;
        };
        match marker.kind {
            MarkerKind::StartRecord => recording = marker.tick.map(|tick| (tick, at)),
            MarkerKind::StopRecord => {
                if let Some((tick, from)) = recording.take()
                    && let Ok(length) = Duration::try_from_secs_f64(at - from)
                {
                    let longest = lengths.entry(tick).or_default();
                    *longest = length.max(*longest);
                }
            }
            _ => {}
        }
    }
    lengths
}

/// The hook's batch file header (goldsrc-hooks `batch::HEADER`).
pub const HEADER: &str = "dodstudio-batch 1";

/// The hook DLL's decal clear (goldsrc-hooks `decals.rs`).
pub const CLEAR_DECALS: &str = "ds_map_clear_decals";

/// How much of the run-up to each clip is fast-forwarded rather than jumped
/// over (see the module doc): longer than the kill feed's longest usual hold
/// (`hud_deathnotice_time`, 12 s set by the user) and the game's text holds.
pub const SETTLE_SECONDS: f64 = 30.0;

/// The hook DLL's batch command.
pub const BATCH_COMMAND: &str = "ds_capture_batch";

/// The batch line that pauses a clip's lead-in until Studio says OBS is
/// recording (goldsrc-hooks `batch::WAIT_FOR_RECORDING_LINE`, #1109).
pub const WAIT_FOR_RECORDING: &str = "ds_capture_batch wait_for_recording";

/// Studio's go-ahead for a clip waiting at [`WAIT_FOR_RECORDING`].
pub const RECORDING_GO: &str = "ds_capture_batch recording";

/// The marker OBS mode starts the recording on (`obs::TRIGGER_MARKER`), as
/// the builder echoes it.
const AUDIO_SYNC_MARKER: &str = "[dod-studio] AUDIO_SYNC - ";

/// Whether `command` is a clip's `AUDIO_SYNC` echo. The wait goes with the
/// marker itself rather than the `sys_sound` beside it: a clip chained to the
/// one before (#1169) has no sound flush but still needs its recording.
fn is_audio_sync_echo(command: &str) -> bool {
    command.starts_with("echo") && command.contains(AUDIO_SYNC_MARKER)
}

fn clean(line: &str) -> String {
    line.replace(['\r', '\n', '\t'], " ")
}

/// A job's clips in play order, each as the last tick that is its own and
/// the clock its kills give. A tick between two clips goes with the nearer:
/// the split is halfway through the fast-forward between them, or from the
/// record stop to the next record start where they are chained.
fn clip_clocks<'a>(
    blocks: &[CaptureBlock],
    commands: &[&(i32, String)],
    streaks: &[CaptureStreak],
    demo: &Clock<'a>,
) -> Vec<(i32, Clock<'a>)> {
    let last_tick = |i: usize| {
        let Some(next) = blocks.get(i + 1) else {
            return i32::MAX;
        };
        let (stop, start) = (blocks[i].record_stop_tick, next.record_start_tick);
        let stage = |name: &str| {
            commands
                .iter()
                .find(|(tick, c)| c == name && (stop..=start).contains(tick))
                .map(|(tick, _)| *tick)
        };
        let ends = stage("sys_fast_forward").unwrap_or(stop);
        let begins = stage("sys_normal_speed").unwrap_or(start);
        ends + (begins - ends) / 2
    };
    let kill_frames = |block: &CaptureBlock| -> Vec<i32> {
        let highlights = block.source_streak_indices.iter();
        highlights
            .filter_map(|&i| streaks.get(i))
            .flat_map(block_kill_frames)
            .collect()
    };
    blocks
        .iter()
        .enumerate()
        .map(|(i, block)| (last_tick(i), demo.of_clip(&kill_frames(block))))
        .collect()
}

fn seconds_text(s: f64) -> String {
    format!("{s:.3}")
}

/// The batch file for `jobs` (from `build_batch_queue`, primer included or
/// not), with `streaks` the highlights the batch was planned from. With
/// `clear_decals` (the Flush Decals setting), every seek lands on
/// `ds_map_clear_decals`, and so does the pre-roll of a clip 1 too near the
/// demo's start to be seeked to: the original demo still holds the decals the
/// patched copy's flush strips. `Err` says why this batch can't run from the
/// hook and has to be patched.
pub fn batch_file(
    jobs: &[PatchJob],
    streaks: &[CaptureStreak],
    clear_decals: bool,
) -> Result<String, String> {
    batch_file_playing(jobs, streaks, clear_decals, &HashMap::new(), false)
}

/// [`batch_file`], with a demo in `play_as` played from that path instead
/// of its own: a demo on another drive than the game is copied into the
/// game's folder for the batch when the hook DLL is older than #779
/// (`patch::source_copies`). The highlights
/// still belong to the original, so the clock is the original's. With
/// `wait_for_recording` (OBS mode), each clip's lead-in pauses at its
/// `AUDIO_SYNC` until Studio says OBS is recording (#1109).
pub fn batch_file_playing(
    jobs: &[PatchJob],
    streaks: &[CaptureStreak],
    clear_decals: bool,
    play_as: &HashMap<String, PathBuf>,
    wait_for_recording: bool,
) -> Result<String, String> {
    let mut out = vec![HEADER.to_string()];
    let mut demos = 0;
    for job in jobs.iter().filter(|j| !j.blocks.is_empty()) {
        demos += 1;
        let clock = clock_for(&job.source_demo, streaks)?;
        let next_alias = job
            .output_demo
            .file_stem()
            .map(|s| format!("{}_next", s.to_string_lossy()));
        let plays = play_as
            .get(&job.source_demo)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| job.source_demo.clone());
        out.push(format!("demo\t{}", clean(&plays)));
        for line in &job.init_commands {
            out.push(format!("init\t{}", clean(line)));
        }
        let commands: Vec<&(i32, String)> = job
            .scheduled_commands
            .iter()
            .filter(|(_, c)| !c.contains("BREADCRUMB"))
            .collect();
        let clips = clip_clocks(&job.blocks, &commands, streaks, &clock);
        let seconds = |tick: i32| {
            let clip = clips.iter().find(|(last_tick, _)| tick <= *last_tick);
            clip.map_or(&clock, |(_, own)| own).seconds(tick)
        };
        // Everything up to the opening fast-forward runs as soon as the demo
        // has loaded: the patched demo only waited there for the game to
        // settle, which the hook has already waited for. A demo that opens on
        // clip 1's speed drop has none (`JobSchedule::start`), and every line
        // of it keeps its own time.
        let first_speed = commands
            .iter()
            .find(|(_, c)| c == "sys_fast_forward" || c == "sys_normal_speed");
        let first_fast = first_speed
            .filter(|(_, c)| c == "sys_fast_forward")
            .map(|(tick, _)| *tick);
        // No seek leads to such a clip 1, so its clear goes on its own.
        if clear_decals
            && first_fast.is_none()
            && let Some((tick, _)) = first_speed
        {
            let at = seconds_text(seconds(*tick));
            out.push(format!("at\t{at}\t{CLEAR_DECALS}"));
        }
        let pre_roll_after = |from: usize| -> Option<i32> {
            commands[from..]
                .iter()
                .find(|(_, c)| c == "sys_normal_speed")
                .map(|(t, _)| *t)
        };
        for (i, (tick, command)) in commands.iter().enumerate() {
            let at = match first_fast {
                Some(first) if *tick <= first => 0.0,
                _ => seconds(*tick),
            };
            if command == "sys_fast_forward" {
                // Nothing after it to seek to: the demo ends here.
                if let Some(to) = pre_roll_after(i) {
                    let to = seconds(to);
                    // Not below 0, which the hook refuses the whole file for:
                    // the server's clock starts at 0 with each map.
                    let settle_from = (to - SETTLE_SECONDS).max(0.0);
                    // Before clip 1 the clock starts wherever the demo does,
                    // so the first jump is always worth making.
                    if first_fast == Some(*tick) || settle_from > at + 1.0 {
                        out.push(format!(
                            "seek\t{}\t{}",
                            seconds_text(at),
                            seconds_text(settle_from)
                        ));
                        out.push(format!(
                            "at\t{}\t{command}",
                            seconds_text(settle_from.max(at))
                        ));
                    } else {
                        out.push(format!("at\t{}\t{command}", seconds_text(at)));
                    }
                    if clear_decals {
                        out.push(format!("at\t{}\t{CLEAR_DECALS}", seconds_text(to)));
                    }
                }
            } else if next_alias.as_deref() == Some(command.as_str()) {
                out.push(format!("next\t{}", seconds_text(at)));
            } else {
                out.push(format!("at\t{}\t{}", seconds_text(at), clean(command)));
                // OBS mode starts the recording on the AUDIO_SYNC echo, so the
                // clip waits right after it.
                if wait_for_recording && is_audio_sync_echo(command) {
                    out.push(format!("at\t{}\t{WAIT_FOR_RECORDING}", seconds_text(at)));
                }
            }
        }
    }
    if demos == 0 {
        return Err(crate::messages::runtime_batch::batch_has_no_clips());
    }
    out.push("end\tsys_capture_done_path".to_string());
    out.push(String::new());
    Ok(out.join("\n"))
}

/// The console lines sent the moment the game takes commands: full speed in
/// the background, the stay-behind setting, then the game stepping out of the
/// way (goldsrc-hooks `hlae_window.rs`). The batch's own init commands set
/// both settings too, but only once the first demo has loaded, and an
/// unfocused game loads a demo several times slower without the first (85 s
/// for a 21-minute HLTV demo, measured). Sent ahead of [`start_lines`],
/// which wait for the game (`game_handoff`), so the game holds the user's
/// screen and mouse for as short a time as it can. With `keep_game_behind`
/// off the game stays in front, and the setting goes to 0 in case a game left
/// from an earlier batch (#666) still has it on.
pub fn early_lines(keep_game_behind: bool) -> Vec<String> {
    use crate::patch::builder::{RUN_IN_BACKGROUND, STAY_BEHIND};
    let mut lines = vec![
        format!("{RUN_IN_BACKGROUND} 1"),
        format!("{STAY_BEHIND} {}", u8::from(keep_game_behind)),
    ];
    if keep_game_behind {
        lines.push(format!("{BATCH_COMMAND} away"));
    }
    lines
}

/// The console line that starts `batch`'s file: sent once a launched game has
/// settled, or once one that is already open has run the early lines (#2121).
/// A batch that plays a demo on another drive by its full path first turns
/// the hook's other-drive opens on, in case the player turned them off.
pub fn start_lines(batch: &RuntimeBatch) -> Vec<String> {
    let mut lines = Vec::new();
    if batch.other_drives_in_place {
        lines.push(crate::preview_in_place::OTHER_DRIVES_ON.to_string());
    }
    lines.push(format!(
        "{BATCH_COMMAND} start \"{}\"",
        batch.file.display()
    ));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn streak(demo: &str, kills: &[(i32, f32)], fps: f32) -> CaptureStreak {
        CaptureStreak {
            start_tick: kills[0].0,
            end_tick: kills[kills.len() - 1].0,
            source_demo: demo.to_string(),
            target_player: None,
            kill_count: kills.len(),
            timeline_string: String::new(),
            duration_string: String::new(),
            player_index: 0,
            kills: kills
                .iter()
                .map(|&(t, _)| (t, t as f32 / fps, "Weapon::Kar".to_string()))
                .collect(),
            start_index: 0,
            end_index: kills.len() - 1,
            total_demo_frames: 20_000,
            demo_fps: fps,
            viewdemo_times: kills.iter().map(|&(_, vd)| vd).collect(),
            frame_times: Arc::new((0..20_000).map(|i| i as f32 / fps).collect()),
            status: Default::default(),
            match_start_tick: None,
            source_key: None,
            spectated: false,
            steam_id: None,
            recorded_this_demo: false,
            headshots: Vec::new(),
        }
    }

    fn job(demo: &str, commands: &[(i32, &str)]) -> PatchJob {
        PatchJob {
            source_demo: demo.to_string(),
            output_demo: "C:/game/dod/dodstudio_chain_01.dem".into(),
            streaks: Vec::new(),
            target_player: None,
            init_commands: vec!["mirv_movie_fps 60".into()],
            scheduled_commands: commands.iter().map(|&(t, c)| (t, c.to_string())).collect(),
            director_events: Vec::new(),
            block_routes: Vec::new(),
            blocks: vec![crate::patch::types::CaptureBlock {
                demo_name: "dodstudio_chain_01".into(),
                block_index: 0,
                drive_index: 0,
                take_folder: "C:/takes/dodstudio_chain_01_b0".into(),
                take_key: String::new(),
                source_streak_indices: vec![0],
                start_tick: 0,
                end_tick: 0,
                record_start_tick: 0,
                record_stop_tick: 0,
                ramped_gaps: 0,
                plan: None,
                planned_bytes: None,
                route_link: None,
            }],
        }
    }

    /// Each clip's length is read off the very lines the hook runs, so a clip
    /// of six and a half minutes is known to record that long, and a batch
    /// file has nothing the game says in between.
    #[test]
    fn a_clips_length_is_read_from_its_record_markers() {
        let start = "echo \"[dod-studio] START_RECORD - Tick 2500\"";
        let stop = "echo \"[dod-studio] STOP_RECORD - Tick 41500\"";
        let breadcrumb = "echo \"[dod-studio] BREADCRUMB - Tick 20000\"";
        let mut long = streak("a.dem", &[(3000, 30.0), (41_000, 410.0)], 100.0);
        long.total_demo_frames = 60_000;
        long.frame_times = Arc::new((0..60_000).map(|i| i as f32 / 100.0).collect());
        let jobs = [job(
            "a.dem",
            &[(2500, start), (20_000, breadcrumb), (41_500, stop)],
        )];
        let text = batch_file(&jobs, &[long], false).unwrap();
        assert!(!text.contains("BREADCRUMB"), "{text}");
        assert_eq!(
            RuntimeBatch::new("batch.txt".into(), &text).clip_lengths,
            ClipLengths::from([(2500, Duration::from_secs(390))])
        );
    }

    /// Two demos with a clip on the same tick share the longer length, and a
    /// clip whose stop is missing lends none to the next demo's.
    #[test]
    fn clip_lengths_keep_the_longer_of_two_on_one_tick() {
        let text = "dodstudio-batch 1\n\
            demo\ta.dem\n\
            at\t10.000\techo \"[dod-studio] START_RECORD - Tick 900\"\n\
            at\t20.000\techo \"[dod-studio] STOP_RECORD - Tick 1900\"\n\
            at\t50.000\techo \"[dod-studio] START_RECORD - Tick 5000\"\n\
            demo\tb.dem\n\
            at\t5.000\techo \"[dod-studio] STOP_RECORD - Tick 100\"\n\
            at\t10.000\techo \"[dod-studio] START_RECORD - Tick 900\"\n\
            at\t14.500\techo \"[dod-studio] STOP_RECORD - Tick 1400\"\n\
            end\tsys_capture_done_path\n";
        assert_eq!(
            clip_lengths(text),
            ClipLengths::from([(900, Duration::from_secs(10))])
        );
    }

    #[test]
    fn ticks_land_on_the_viewdemo_clock_by_the_nearest_kill() {
        // 100 fps; kill at tick 3000 (30 s of playback) is at 330 s of server time.
        let streaks = [streak("a.dem", &[(3000, 330.0), (9000, 390.5)], 100.0)];
        let jobs = [job(
            "a.dem",
            &[
                (200, "sys_fast_forward"),
                (200, "echo [dod-studio] DEMO_START 1 1 2"),
                (200, "echo \"[dod-studio] BREADCRUMB - Tick 200\""),
                (2500, "sys_normal_speed"),
                (2900, "sys_record_start"),
                (3500, "sys_record_stop"),
                (3600, "sys_fast_forward"),
                (8500, "sys_normal_speed"),
                (9100, "sys_record_stop"),
                (9200, "sys_fast_forward"),
                (9200, "dodstudio_chain_01_next"),
            ],
        )];
        let text = batch_file(&jobs, &streaks, false).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            [
                HEADER,
                "demo\ta.dem",
                "init\tmirv_movie_fps 60",
                // The first fast-forward seeks at once to 30 s before clip 1's
                // pre-roll and fast-forwards the rest.
                "seek\t0.000\t295.000",
                "at\t295.000\tsys_fast_forward",
                "at\t0.000\techo [dod-studio] DEMO_START 1 1 2",
                "at\t325.000\tsys_normal_speed",
                "at\t329.000\tsys_record_start",
                "at\t335.000\tsys_record_stop",
                // Nearest kill is now the second one.
                "seek\t336.000\t355.500",
                "at\t355.500\tsys_fast_forward",
                "at\t385.500\tsys_normal_speed",
                "at\t391.500\tsys_record_stop",
                // The last fast-forward has nothing to seek to.
                "next\t392.500",
                "end\tsys_capture_done_path",
            ]
        );
    }

    #[test]
    fn a_line_between_two_clips_is_timed_from_the_nearer_ones_kill() {
        // 60 s of frames at the average rate, recorded over 70 s.
        let mut streaks = [
            streak("a.dem", &[(3000, 330.0)], 100.0),
            streak("a.dem", &[(9000, 400.0)], 100.0),
        ];
        streaks[0].frame_times = Arc::new(Vec::new());
        streaks[1].frame_times = Arc::new(Vec::new());
        let mut job = job(
            "a.dem",
            &[
                (200, "sys_fast_forward"),
                (3500, "sys_record_stop"),
                (3600, "sys_fast_forward"),
                (5800, "with_the_first"),
                (5801, "with_the_second"),
                (8000, "sys_normal_speed"),
                (8500, "sys_record_start"),
            ],
        );
        job.blocks[0].record_stop_tick = 3500;
        job.blocks.push(CaptureBlock {
            block_index: 1,
            source_streak_indices: vec![1],
            record_start_tick: 8500,
            ..job.blocks[0].clone()
        });
        let text = batch_file(&[job], &streaks, false).unwrap();
        assert!(text.contains("at\t358.000\twith_the_first"), "{text}");
        assert!(text.contains("at\t368.010\twith_the_second"), "{text}");
        assert!(text.contains("at\t395.000\tsys_record_start"), "{text}");
    }

    #[test]
    fn without_frame_times_ticks_go_by_the_demo_fps() {
        let mut s = streak("a.dem", &[(3000, 330.0)], 100.0);
        s.frame_times = Arc::new(Vec::new());
        let jobs = [job("a.dem", &[(2900, "sys_record_start")])];
        let text = batch_file(&jobs, &[s], false).unwrap();
        assert!(text.contains("at\t329.000\tsys_record_start"), "{text}");
    }

    /// A demo recorded faster in its last seconds than on average: the clip's
    /// end can't be due after the demo has run out.
    #[test]
    fn no_line_is_due_past_the_demos_end() {
        // 200 s of 10,000 frames, with a kill 10 s before the end.
        let mut s = streak("a.dem", &[(9000, 490.0)], 50.0);
        s.frame_times = Arc::new(Vec::new());
        s.total_demo_frames = 10_000;
        s.kills[0].1 = 190.0;
        let jobs = [job(
            "a.dem",
            &[
                (8900, "sys_record_start"),
                (9400, "sys_record_stop"),
                (9750, "dodstudio_chain_01_next"),
            ],
        )];
        let batch = |s: &CaptureStreak| batch_file(&jobs, std::slice::from_ref(s), false).unwrap();
        let text = batch(&s);
        assert!(text.contains("at\t488.000\tsys_record_start"), "{text}");
        assert!(text.contains("at\t498.000\tsys_record_stop"), "{text}");
        assert!(text.contains("next\t500.000"), "{text}");
        // A length the kill doesn't fit in says nothing of the demo's end.
        s.kills[0].1 = 900.0;
        assert!(batch(&s).contains("next\t505.000"));
    }

    #[test]
    fn obs_mode_waits_for_the_recording_at_each_audio_sync() {
        let streaks = [streak("a.dem", &[(3000, 330.0)], 100.0)];
        let jobs = [job(
            "a.dem",
            &[
                (2800, "sys_sound"),
                (2800, "echo \"[dod-studio] AUDIO_SYNC - Tick 2800\""),
                (2900, "sys_record_start"),
                // A clip chained to the one before (#1169): its AUDIO_SYNC
                // has no sound flush beside it, and still waits.
                (2950, "echo \"[dod-studio] AUDIO_SYNC - Tick 2950\""),
            ],
        )];
        // The hook's own names (goldsrc-hooks `batch.rs`, whose test pins
        // the same text).
        assert_eq!(WAIT_FOR_RECORDING, "ds_capture_batch wait_for_recording");
        assert_eq!(RECORDING_GO, "ds_capture_batch recording");
        let wait = format!("at\t328.000\t{WAIT_FOR_RECORDING}");
        let obs = batch_file_playing(&jobs, &streaks, false, &HashMap::new(), true).unwrap();
        assert!(
            obs.contains(&format!(
                "at\t328.000\techo \"[dod-studio] AUDIO_SYNC - Tick 2800\"\n{wait}\n"
            )),
            "{obs}"
        );
        assert!(
            obs.contains(&format!("at\t329.500\t{WAIT_FOR_RECORDING}\n")),
            "{obs}"
        );
        assert_eq!(obs.matches(WAIT_FOR_RECORDING).count(), 2);
        let hlae = batch_file(&jobs, &streaks, false).unwrap();
        assert!(!hlae.contains(WAIT_FOR_RECORDING), "{hlae}");
    }

    #[test]
    fn a_demo_with_no_viewdemo_times_has_to_be_patched() {
        let mut s = streak("a.dem", &[(3000, 330.0)], 100.0);
        s.viewdemo_times.clear();
        let e = batch_file(&[job("a.dem", &[(1, "x")])], &[s], false).unwrap_err();
        assert!(e.contains("no demo-player times"), "{e}");
    }

    #[test]
    fn a_copied_demo_is_played_from_its_copy_on_the_originals_clock() {
        let streaks = [streak("D:/demos/a.dem", &[(3000, 330.0)], 100.0)];
        let jobs = [job("D:/demos/a.dem", &[(2900, "sys_record_start")])];
        let play_as = HashMap::from([(
            "D:/demos/a.dem".to_string(),
            PathBuf::from("C:/game/dod/dodstudio_src_01_a.dem"),
        )]);
        let text = batch_file_playing(&jobs, &streaks, false, &play_as, false).unwrap();
        assert!(
            text.contains("demo\tC:/game/dod/dodstudio_src_01_a.dem\n"),
            "{text}"
        );
        assert!(text.contains("at\t329.000\tsys_record_start"), "{text}");
    }

    #[test]
    fn the_primer_is_left_out() {
        let streaks = [streak("a.dem", &[(3000, 330.0)], 100.0)];
        let mut primer = job("a.dem", &[(500, "dodstudio_primer_next")]);
        primer.blocks.clear();
        let text = batch_file(&[primer, job("a.dem", &[(2900, "x")])], &streaks, false).unwrap();
        assert_eq!(text.matches("demo\t").count(), 1, "{text}");
        assert!(!text.contains("primer"), "{text}");
    }

    #[test]
    fn with_the_decal_flush_every_seek_lands_on_a_clear() {
        let streaks = [streak("a.dem", &[(3000, 330.0)], 100.0)];
        let jobs = [job(
            "a.dem",
            &[(200, "sys_fast_forward"), (2500, "sys_normal_speed")],
        )];
        let text = batch_file(&jobs, &streaks, true).unwrap();
        assert!(
            text.contains("at\t325.000\tds_map_clear_decals\n"),
            "{text}"
        );
    }

    /// The seek, the clear and the speed drop of a clip all go by its own
    /// kill, also where another clip's, or another player's, is nearer. With
    /// frames unevenly long, the nearest kill's clock put them seconds off.
    #[test]
    fn a_clips_seek_and_clear_go_by_its_own_kill() {
        let uneven = |kills| {
            let mut streak = streak("a.dem", kills, 100.0);
            streak.frame_times = Arc::new(Vec::new());
            streak
        };
        let streaks = [uneven(&[(3000, 330.0)]), uneven(&[(9000, 410.0)])];
        let mut two_clips = job(
            "a.dem",
            &[
                (200, "sys_fast_forward"),
                (2500, "sys_normal_speed"),
                (3500, "sys_record_stop"),
                (3600, "sys_fast_forward"),
                (5000, "sys_normal_speed"),
                (5500, "sys_record_start"),
            ],
        );
        two_clips.blocks[0].record_stop_tick = 3500;
        two_clips.blocks.push(CaptureBlock {
            block_index: 1,
            source_streak_indices: vec![1],
            record_start_tick: 5500,
            ..two_clips.blocks[0].clone()
        });
        let text = batch_file(&[two_clips], &streaks, true).unwrap();
        assert!(text.contains("seek\t336.000\t340.000\n"), "{text}");
        assert!(
            text.contains("at\t370.000\tds_map_clear_decals\n"),
            "{text}"
        );
        assert!(text.contains("at\t370.000\tsys_normal_speed\n"), "{text}");

        // A clip in the demo's first seconds, which no seek leads to.
        let streaks = [uneven(&[(3000, 330.0)]), uneven(&[(500, 290.0)])];
        let near = job(
            "a.dem",
            &[(10, "sys_normal_speed"), (100, "sys_record_start")],
        );
        let text = batch_file(&[near], &streaks, true).unwrap();
        assert!(
            text.contains("at\t300.100\tds_map_clear_decals\n"),
            "{text}"
        );
        assert!(text.contains("at\t300.100\tsys_normal_speed\n"), "{text}");
    }

    /// The hook refuses a whole file for one time below 0 (goldsrc-hooks
    /// `batch::time`), every other demo's clips with it.
    #[test]
    fn a_first_kill_soon_after_the_map_start_seeks_to_no_time_below_zero() {
        // The recording starts with the map: its first frame is at 0 s of
        // server time and the pre-roll at 25 s, less than the settle.
        let streaks = [streak("a.dem", &[(3000, 30.0)], 100.0)];
        let jobs = [job(
            "a.dem",
            &[(200, "sys_fast_forward"), (2500, "sys_normal_speed")],
        )];
        let text = batch_file(&jobs, &streaks, false).unwrap();
        assert!(text.contains("seek\t0.000\t0.000\n"), "{text}");
        assert!(!text.contains("\t-"), "{text}");
    }

    #[test]
    fn a_gap_shorter_than_the_settle_is_fast_forwarded_whole() {
        let streaks = [streak("a.dem", &[(3000, 330.0)], 100.0)];
        // Clip ends at 336 s, the next pre-roll starts at 356 s: 20 s apart.
        let jobs = [job(
            "a.dem",
            &[
                (200, "sys_fast_forward"),
                (2500, "sys_normal_speed"),
                (3600, "sys_fast_forward"),
                (5600, "sys_normal_speed"),
            ],
        )];
        let text = batch_file(&jobs, &streaks, false).unwrap();
        assert_eq!(text.matches("seek\t").count(), 1, "{text}");
        assert!(text.contains("at\t336.000\tsys_fast_forward\n"), "{text}");
    }

    #[test]
    fn the_early_lines_step_aside_and_the_start_line_quotes_the_file() {
        assert_eq!(
            early_lines(true),
            [
                "ds_capture_run_in_background 1",
                "ds_capture_stay_behind 1",
                "ds_capture_batch away"
            ]
        );
        assert_eq!(
            early_lines(false),
            ["ds_capture_run_in_background 1", "ds_capture_stay_behind 0"]
        );
        let mut batch = RuntimeBatch {
            file: PathBuf::from("C:/x y/b.txt"),
            ..Default::default()
        };
        assert_eq!(
            start_lines(&batch),
            ["ds_capture_batch start \"C:/x y/b.txt\""]
        );
        // A demo played from another drive by its full path (#779).
        batch.other_drives_in_place = true;
        assert_eq!(
            start_lines(&batch),
            [
                "ds_demo_other_drives 1",
                "ds_capture_batch start \"C:/x y/b.txt\""
            ]
        );
    }
}
