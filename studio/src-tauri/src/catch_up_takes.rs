// catch_up_takes.rs
// Which takes of a batch nobody watched end are partial (#20).
//
// A watched batch knows from its markers which clip its end cut (#1081,
// #1124) and which OBS started late (#1109). A batch that ran on after
// Studio closed has only what is on disk, and a partial take there can look
// whole. Three things on disk still tell, one per kind of take:
//
// - The game's console log. Every launch passes `-condebug`, so the game
//   copies each `[dod-studio]` marker into `qconsole.log` beside `hl.exe`,
//   and only the end of a batch Studio watched clears it (Auto-clear Logs).
//   A `START_RECORD` with no `STOP_RECORD` after it is the clip the game was
//   recording when it closed, in any capture mode: the only sign an AGR
//   take has.
// - HLAE's `sound.wav`, whose size HLAE fills in when a recording stops
//   (`take_length::is_unfinished_take`), for when the log is gone.
// - OBS mode's take state (`obs::take_state`): Studio drives OBS, so a
//   recording Studio never stopped (it closed mid-clip, while the game went
//   on), a late start and a recording that never started (#2271) are known
//   only from what it wrote down.
//
// Each marks a take not captured, not renderable and left on disk, as a
// watched batch does.

use crate::capture_manager::{CaptureManifest, CutBy, Records, VerifiedBlock};
use crate::clip_verdicts::{mark_cut_short, mark_one_cut_short, recording_block};
use native::capture_engine::clip_verdict::{ClipFailure, demo_ordinals};
use native::log_markdown;
use native::obs::take_state::{self, PartialTake};
use native::obs::{Marker, MarkerKind};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// How much of the console log's end is read. A log nobody clears holds
/// every game session since (48 MB and 30 MB on two test installs,
/// measured 2026-10-30), and one batch's run took up to 5.8 MB of it, so this is over
/// ten times that.
const LOG_TAIL_BYTES: u64 = 64 * 1024 * 1024;

/// The last [`LOG_TAIL_BYTES`] of the console log at `path`, or `None` when
/// there is none.
pub(crate) fn read_console_log(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(LOG_TAIL_BYTES)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    // Valid UTF-8 moves into the String without a copy of the tail.
    Some(
        String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
    )
}

/// The clip recordings `manifest`'s batch made, as the markers in `log` say:
/// the last run in the log that is this batch's. `None` when none is.
pub(crate) fn records_in(manifest: &CaptureManifest, log: &str) -> Option<Records> {
    let markers: Vec<Marker> = log
        .lines()
        .filter_map(native::obs::log_tail::parse_marker)
        .collect();
    let demos = demo_ordinals(&manifest.blocks);
    // A run starts at its first demo's `DEMO_START`.
    let mut end = markers.len();
    for start in (0..markers.len()).rev() {
        if !is_first_demo(&markers[start]) {
            continue;
        }
        let run = &markers[start..end];
        end = start;
        if let Some(records) = replay(run, manifest, &demos) {
            return Some(records);
        }
    }
    None
}

fn is_first_demo(marker: &Marker) -> bool {
    marker.kind == MarkerKind::DemoStart && marker.demo_progress.is_some_and(|(job, _, _)| job == 1)
}

/// One run's recordings, when it is `manifest`'s batch: as many demos, at
/// least one clip, and every `START_RECORD` the start of one of its clips in
/// the demo playing. A run of another batch, a preview or someone's own game
/// fails one of those.
fn replay(run: &[Marker], manifest: &CaptureManifest, demos: &[u32]) -> Option<Records> {
    let (_, total, _) = run.first()?.demo_progress?;
    if Some(&total) != demos.last() {
        return None;
    }
    let is_clip_start = |demo: u32, tick: i64| {
        manifest
            .blocks
            .iter()
            .zip(demos)
            .any(|(b, &d)| d == demo && i64::from(b.record_start_tick) == tick)
    };
    let mut records = Records::default();
    let mut demo = 0;
    let mut starts = 0;
    for marker in run {
        match marker.kind {
            MarkerKind::DemoStart => {
                let (job, _, _) = marker.demo_progress?;
                demo = job;
                records.demo_started(job);
            }
            MarkerKind::StartRecord => {
                if !is_clip_start(demo, marker.tick?) {
                    return None;
                }
                starts += 1;
                records.clip_started(marker.tick);
            }
            MarkerKind::StopRecord => records.clip_stopped(),
            _ => {}
        }
    }
    (starts > 0).then_some(records)
}

/// Rewrites `manifest` so each block whose take isn't where it says points
/// at the folder of the same name where it is: through the block's own
/// link, when it is still beside the game and leads into this batch's
/// session folder (link names repeat in every batch, so a later batch's
/// link leads to its own takes), or under another session folder of the
/// batch. A clip sent to another drive (#1489) has its manifest file
/// rewritten a moment later; Studio closing in between leaves the file
/// naming the drive it left. Logs how many it followed, and returns it.
pub(crate) fn follow_moved_takes(manifest: &mut CaptureManifest) -> usize {
    let sessions: Vec<std::path::PathBuf> = manifest
        .blocks
        .iter()
        .filter_map(|b| b.take_folder.parent().map(Path::to_path_buf))
        .fold(Vec::new(), |mut seen, p| {
            if !seen.contains(&p) {
                seen.push(p);
            }
            seen
        });
    let mut found = 0;
    for block in &mut manifest.blocks {
        let Some(link) = &block.route_link else {
            continue;
        };
        if block.take_folder.is_dir() {
            continue;
        }
        let Some(name) = block.take_folder.file_name().map(ToOwned::to_owned) else {
            continue;
        };
        let through_link = native::sys::junction::target(link)
            .filter(|t| t.file_name() == Some(std::ffi::OsStr::new(&manifest.session_id)));
        let here = through_link
            .iter()
            .chain(&sessions)
            .map(|session| session.join(&name))
            .find(|folder| folder.is_dir());
        if let Some(here) = here {
            block.take_folder = here;
            found += 1;
        }
    }
    if found > 0 {
        log_markdown(&crate::messages::catch_up::moved_takes_found(
            &manifest.session_id,
            found,
        ));
    }
    found
}

/// Marks the clip the game was recording when it closed, as its console log
/// tells (`records_in`). Returns how many takes it marked (0 or 1).
pub(crate) fn apply_console_log(
    manifest: &CaptureManifest,
    blocks: &mut [VerifiedBlock],
    log: Option<&str>,
    log_path: &Path,
) -> usize {
    let Some(records) = log.and_then(|log| records_in(manifest, log)) else {
        log_markdown(&crate::messages::catch_up::console_log_has_no_run(
            &manifest.session_id,
            log_path.display(),
        ));
        return 0;
    };
    let captured: Vec<bool> = blocks.iter().map(|b| b.captured).collect();
    mark_cut_short(manifest, blocks, records, CutBy::GameClosed);
    let mut marked = 0;
    for (v, was) in blocks.iter().zip(captured) {
        if was && !v.captured {
            log_markdown(&crate::messages::catch_up::recording_when_game_closed(
                &v.take_key,
                &v.take_folder,
            ));
            marked += 1;
        }
    }
    marked
}

/// The take key of the clip the game was recording when it closed, whether or
/// not its take can be reached.
pub(crate) fn recording_at_close(manifest: &CaptureManifest, log: Option<&str>) -> Option<String> {
    let recording = recording_block(manifest, records_in(manifest, log?)?)?;
    Some(manifest.blocks[recording].take_key.clone())
}

/// [`apply_console_log`] for the clip an earlier start read from that log
/// ([`recording_at_close`]): the log can be gone by now.
pub(crate) fn apply_recording_at_close(
    manifest: &CaptureManifest,
    blocks: &mut [VerifiedBlock],
    take_key: &str,
) {
    if let Some(v) = blocks
        .iter_mut()
        .find(|v| v.take_key == take_key && v.captured)
    {
        mark_one_cut_short(manifest, v, CutBy::GameClosed);
        log_markdown(&crate::messages::catch_up::recording_when_game_closed(
            &v.take_key,
            &v.take_folder,
        ));
    }
}

/// Marks each take HLAE never finished as cut short when the game closed. A
/// watched batch knows this from its markers (#1124); a batch nobody watched
/// end has only the take itself. Returns how many it marked.
pub(crate) fn apply_unfinished_takes(
    manifest: &CaptureManifest,
    blocks: &mut [VerifiedBlock],
) -> usize {
    let mut marked = 0;
    for (v, block) in blocks.iter_mut().zip(&manifest.blocks) {
        if !v.captured || v.rendered {
            continue;
        }
        if native::hlcr::take_length::is_unfinished_take(&block.take_folder) {
            v.captured = false;
            v.renderable = false;
            v.cut_short = true;
            v.cut_by = Some(CutBy::GameClosed);
            log_markdown(&crate::messages::catch_up::cut_short_when_game_closed(
                &block.take_key,
                block.take_folder.display(),
            ));
            marked += 1;
        }
    }
    marked
}

/// Marks each clip whose OBS recording did not start (#2271) not captured,
/// whatever its folder holds, from the state the session kept beside it
/// (`obs::take_state`). Runs before `apply_console_log`, so a clip the game
/// was playing unrecorded when it closed is not also called cut short with
/// a partial take. Returns how many it marked.
pub(crate) fn apply_obs_not_recorded(
    manifest: &CaptureManifest,
    blocks: &mut [VerifiedBlock],
) -> usize {
    let mut marked = 0;
    for (v, block) in blocks.iter_mut().zip(&manifest.blocks) {
        if !v.captured || v.rendered {
            continue;
        }
        if take_state::read(&block.take_folder).is_some_and(|s| s.not_recorded) {
            crate::clip_verdicts::mark_one_not_recorded(v);
            marked += 1;
        }
    }
    marked
}

/// Marks each OBS take Studio never stopped, that OBS started late or whose
/// demo stopped mid-clip, from
/// the state the session kept beside it (`obs::take_state`), and each whose
/// state can't be read. Returns how many it marked.
pub(crate) fn apply_obs_take_states(
    manifest: &CaptureManifest,
    blocks: &mut [VerifiedBlock],
) -> usize {
    let mut marked = 0;
    for (v, block) in blocks.iter_mut().zip(&manifest.blocks) {
        if !v.captured || v.rendered {
            continue;
        }
        let Some(state) = take_state::read(&block.take_folder) else {
            // No file is a whole take; one that can't be read says nothing,
            // so the Render tab lists the take as partial and this agrees.
            if take_state::partial_take(&block.take_folder) == Some(PartialTake::Unreadable) {
                v.captured = false;
                v.renderable = false;
                v.obs_state_unreadable = true;
                log_markdown(&crate::messages::catch_up::cut_short_because(
                    &block.take_key,
                    crate::messages::catch_up::OBS_STATE_UNREADABLE,
                    block.take_folder.display(),
                ));
                marked += 1;
            }
            continue;
        };
        if !state.recording && state.started_late_ms.is_none() {
            if state.cut_by_demo_end {
                // A watched batch says the same of it, from the game's summary.
                crate::clip_verdicts::mark_clip_failed(v, ClipFailure::NoStop);
                marked += 1;
            }
            continue;
        }
        v.captured = false;
        v.renderable = false;
        v.started_late_ms = state.started_late_ms;
        if state.recording {
            v.cut_short = true;
            v.cut_by = Some(CutBy::StudioClosed);
        }
        let why = match state.started_late_ms {
            Some(ms) if !state.recording => crate::messages::catch_up::recording_started_late(ms),
            _ => crate::messages::catch_up::nobody_stopped_the_recording(
                CutBy::StudioClosed.log_text(),
            ),
        };
        log_markdown(&crate::messages::catch_up::cut_short_because(
            &block.take_key,
            &why,
            block.take_folder.display(),
        ));
        marked += 1;
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::capture_engine::clip_verdict::ClipVerdict;
    use native::obs::take_state::ObsTakeState;
    use native::patch::CaptureBlock;

    fn block(take_folder: &Path, demo: &str, index: usize, start: i32) -> CaptureBlock {
        CaptureBlock {
            demo_name: demo.to_string(),
            block_index: index,
            drive_index: 0,
            take_folder: take_folder.to_path_buf(),
            take_key: format!("s/{demo}_b{index}"),
            source_streak_indices: vec![index],
            start_tick: 0,
            end_tick: 100,
            record_start_tick: start,
            record_stop_tick: start + 100,
            ramped_gaps: 0,
            plan: None,
            planned_bytes: None,
            route_link: None,
        }
    }

    fn manifest(blocks: Vec<CaptureBlock>) -> CaptureManifest {
        CaptureManifest {
            session_id: "session_a".to_string(),
            capture_fps: 0,
            capture_mode: "agr".to_string(),
            agr_fps: 0,
            streak_uids: blocks
                .iter()
                .map(|b| format!("u{}", b.block_index))
                .collect(),
            one_alone: false,
            streak_sources: blocks.iter().map(|_| "a.dem".to_string()).collect(),
            project_path: None,
            settings: None,
            blocks,
        }
    }

    /// Two demos: chain_01's clips start at ticks 900 and 2000, chain_02's at 500.
    fn two_demos(folder: &Path) -> CaptureManifest {
        manifest(vec![
            block(&folder.join("b0"), "chain_01", 0, 900),
            block(&folder.join("b1"), "chain_01", 1, 2000),
            block(&folder.join("b2"), "chain_02", 0, 500),
        ])
    }

    fn verified(manifest: &CaptureManifest) -> Vec<VerifiedBlock> {
        manifest
            .blocks
            .iter()
            .map(|b| VerifiedBlock {
                take_key: b.take_key.clone(),
                take_folder: b.take_folder.to_string_lossy().into_owned(),
                demo_name: b.demo_name.clone(),
                block_index: b.block_index,
                source_streak_indices: b.source_streak_indices.clone(),
                captured: true,
                renderable: true,
                rendered: false,
                bytes: 1,
                cut_short: false,
                cut_by: None,
                short_take: None,
                started_late_ms: None,
                clip_verdict: None,
                ramped_gaps: 0,
                not_reached: false,
                skipped_by_game: None,
                no_video: false,
                wrong_size: None,
                obs_salvaged: false,
                obs_not_recorded: false,
                obs_state_unreadable: false,
                freeze_secs: Vec::new(),
            })
            .collect()
    }

    fn log(lines: &[&str]) -> String {
        lines
            .iter()
            .map(|l| format!("[dod-studio] {l}\r\n"))
            .collect()
    }

    #[test]
    fn the_clip_with_no_stop_is_the_one_the_game_was_recording() {
        let m = two_demos(Path::new("D:/takes"));
        let text = log(&[
            "DEMO_START 1 2 2",
            "START_RECORD - Tick 900",
            "STOP_RECORD - Tick 1000",
            "START_RECORD - Tick 2000",
        ]);
        let mut blocks = verified(&m);
        assert_eq!(
            apply_console_log(&m, &mut blocks, Some(&text), Path::new("q.log")),
            1
        );
        let captured: Vec<bool> = blocks.iter().map(|b| b.captured).collect();
        assert_eq!(captured, vec![true, false, true]);
        assert!(blocks[1].cut_short);
        assert_eq!(blocks[1].cut_by, Some(CutBy::GameClosed));
    }

    /// The take is out of reach when the log is read, and the log is gone
    /// once it isn't.
    #[test]
    fn the_clip_the_log_named_is_marked_without_the_log() {
        let m = two_demos(Path::new("D:/takes"));
        let text = log(&["DEMO_START 1 2 2", "START_RECORD - Tick 900"]);
        let cut = recording_at_close(&m, Some(&text)).expect("the first clip");
        assert_eq!(recording_at_close(&m, None), None);
        let mut blocks = verified(&m);
        apply_recording_at_close(&m, &mut blocks, &cut);
        let captured: Vec<bool> = blocks.iter().map(|b| b.captured).collect();
        assert_eq!(captured, vec![false, true, true]);
        assert_eq!(blocks[0].cut_by, Some(CutBy::GameClosed));
    }

    #[test]
    fn a_batch_the_game_finished_marks_nothing() {
        let m = two_demos(Path::new("D:/takes"));
        let text = log(&[
            "DEMO_START 1 2 2",
            "START_RECORD - Tick 900",
            "STOP_RECORD - Tick 1000",
            "START_RECORD - Tick 2000",
            "STOP_RECORD - Tick 2100",
            "DEMO_START 2 2 1",
            "START_RECORD - Tick 500",
            "STOP_RECORD - Tick 600",
            "BATCH_COMPLETE",
        ]);
        let mut blocks = verified(&m);
        assert_eq!(
            apply_console_log(&m, &mut blocks, Some(&text), Path::new("q.log")),
            0
        );
        assert!(blocks.iter().all(|b| b.captured));
    }

    /// The same tick in another demo is another clip: chain_02 has no clip at
    /// 900, so this run is some other batch's.
    #[test]
    fn a_run_of_another_batch_is_not_read_as_this_one() {
        let m = two_demos(Path::new("D:/takes"));
        let other = log(&[
            "DEMO_START 1 2 2",
            "DEMO_START 2 2 1",
            "START_RECORD - Tick 900",
        ]);
        assert!(records_in(&m, &other).is_none());
        // Another number of demos.
        let other = log(&["DEMO_START 1 3 2", "START_RECORD - Tick 900"]);
        assert!(records_in(&m, &other).is_none());
        // No clip started: nothing to go by.
        assert!(records_in(&m, &log(&["DEMO_START 1 2 2"])).is_none());
        assert!(records_in(&m, "").is_none());
    }

    /// A later run of another batch (one started in the same game) doesn't
    /// hide this batch's run before it, which that start cut short.
    #[test]
    fn the_last_run_that_is_this_batch_is_read() {
        let m = two_demos(Path::new("D:/takes"));
        let text = format!(
            "noise\n{}{}",
            log(&["DEMO_START 1 2 2", "START_RECORD - Tick 900"]),
            log(&[
                "DEMO_START 1 1 1",
                "START_RECORD - Tick 4242",
                "STOP_RECORD - Tick 4300"
            ]),
        );
        let mut blocks = verified(&m);
        apply_console_log(&m, &mut blocks, Some(&text), Path::new("q.log"));
        let captured: Vec<bool> = blocks.iter().map(|b| b.captured).collect();
        assert_eq!(captured, vec![false, true, true]);
    }

    #[test]
    fn without_a_log_nothing_is_marked() {
        let m = two_demos(Path::new("D:/takes"));
        let mut blocks = verified(&m);
        assert_eq!(
            apply_console_log(&m, &mut blocks, None, Path::new("q.log")),
            0
        );
        assert!(blocks.iter().all(|b| b.captured));
    }

    #[test]
    fn the_console_log_is_read_from_its_end() {
        let dir = Scratch::new("catch_up_console_tail");
        let path = dir.path().join("qconsole.log");
        assert_eq!(read_console_log(&path), None);
        std::fs::write(&path, "[dod-studio] DEMO_START 1 2 2\n").unwrap();
        assert_eq!(
            read_console_log(&path).as_deref(),
            Some("[dod-studio] DEMO_START 1 2 2\n")
        );
    }

    #[test]
    fn a_console_log_with_bad_bytes_still_reads() {
        let dir = Scratch::new("catch_up_console_lossy");
        let path = dir.path().join("qconsole.log");
        std::fs::write(&path, [b'o', b'k', b' ', 0xff, b' ', b'e']).unwrap();
        let expected = format!("ok {} e", char::REPLACEMENT_CHARACTER);
        assert_eq!(read_console_log(&path).as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn an_obs_take_studio_never_stopped_or_that_started_late_is_not_captured() {
        let takes = Scratch::new("catch_up_obs_state");
        let m = manifest(vec![
            block(&takes.path().join("b0"), "chain_01", 0, 900),
            block(&takes.path().join("b1"), "chain_01", 1, 2000),
            block(&takes.path().join("b2"), "chain_01", 2, 3000),
        ]);
        for b in &m.blocks {
            std::fs::create_dir_all(&b.take_folder).unwrap();
        }
        take_state::save(
            &m.blocks[0].take_folder,
            ObsTakeState {
                recording: false,
                frozen_ms: None,
                started_late_ms: Some(605),
                salvaged: false,
                not_recorded: false,
                cut_by_batch_end: false,
                cut_by_demo_end: false,
                lead_ms: None,
                lead_prompt: false,
                ran_on_ms: None,
            },
        );
        take_state::save(
            &m.blocks[1].take_folder,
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
        let mut blocks = verified(&m);
        assert_eq!(apply_obs_take_states(&m, &mut blocks), 2);
        assert!(!blocks[0].captured && !blocks[0].renderable);
        assert_eq!(blocks[0].started_late_ms, Some(605));
        assert!(!blocks[0].cut_short);
        assert!(!blocks[1].captured && blocks[1].cut_short);
        assert_eq!(blocks[1].cut_by, Some(CutBy::StudioClosed));
        // No state file: a whole take.
        assert!(blocks[2].captured);
    }

    /// Its demo stopped mid-clip and the batch went on, so Studio did stop the
    /// recording: only the state says that the clip never reached its end.
    #[test]
    fn an_obs_take_whose_demo_stopped_mid_clip_is_not_captured() {
        let takes = Scratch::new("catch_up_obs_demo_stopped");
        let m = manifest(vec![block(&takes.path().join("b0"), "chain_01", 0, 900)]);
        std::fs::create_dir_all(&m.blocks[0].take_folder).unwrap();
        take_state::save(
            &m.blocks[0].take_folder,
            ObsTakeState {
                cut_by_demo_end: true,
                ..ObsTakeState::default()
            },
        );
        let mut blocks = verified(&m);
        assert_eq!(apply_obs_take_states(&m, &mut blocks), 1);
        assert!(!blocks[0].captured && !blocks[0].renderable);
        assert_eq!(
            blocks[0].clip_verdict,
            Some(ClipVerdict::Failed(ClipFailure::NoStop))
        );
    }

    /// A crash or a full drive cut the state file off: what the session saw
    /// isn't known, so the take isn't counted as whole.
    #[test]
    fn an_obs_take_whose_state_cannot_be_read_is_not_captured() {
        let takes = Scratch::new("catch_up_obs_state_unreadable");
        let m = manifest(vec![
            block(&takes.path().join("b0"), "chain_01", 0, 900),
            block(&takes.path().join("b1"), "chain_01", 1, 2000),
        ]);
        for b in &m.blocks {
            std::fs::create_dir_all(&b.take_folder).unwrap();
        }
        std::fs::write(
            m.blocks[0].take_folder.join(take_state::FILE),
            br#"{"record"#,
        )
        .unwrap();
        let mut blocks = verified(&m);
        assert_eq!(apply_obs_take_states(&m, &mut blocks), 1);
        assert!(!blocks[0].captured && !blocks[0].renderable);
        assert!(blocks[0].obs_state_unreadable);
        assert!(blocks[1].captured && blocks[1].renderable);
        assert!(!blocks[1].obs_state_unreadable);
    }

    /// #2271 after a mid-batch close: a file where clip 2's take folder
    /// goes, so its OBS recording never started. The disk alone counts it
    /// captured; the session's state file says nothing was recorded.
    #[test]
    fn a_clip_obs_did_not_record_is_not_captured_after_studio_closed() {
        let takes = Scratch::new("catch_up_obs_not_recorded");
        let m = manifest(vec![
            block(&takes.path().join("b0"), "chain_01", 0, 900),
            block(&takes.path().join("b1"), "chain_01", 1, 2000),
        ]);
        for b in &m.blocks {
            std::fs::create_dir_all(&b.take_folder).unwrap();
            std::fs::write(b.take_folder.join("take0000"), b"x").unwrap();
        }
        take_state::save(
            &m.blocks[1].take_folder,
            ObsTakeState {
                not_recorded: true,
                ..ObsTakeState::default()
            },
        );
        let mut blocks =
            crate::capture_manager::verify_capture_takes_settling(&m, None, &mut |_| {});
        assert!(blocks[1].captured, "the disk alone counts it captured");
        assert_eq!(apply_obs_not_recorded(&m, &mut blocks), 1);
        assert_eq!(apply_obs_take_states(&m, &mut blocks), 0);
        assert!(blocks[0].captured);
        assert!(!blocks[1].captured && !blocks[1].renderable);
        assert!(blocks[1].obs_not_recorded && !blocks[1].cut_short);
    }

    /// The same, with the game closing while clip 2 played unrecorded: in
    /// `catch_up_one`'s order the console log finds clip 2 already not
    /// captured, so it is not called cut short with a partial take.
    #[test]
    fn a_clip_obs_did_not_record_is_not_cut_short_when_the_game_closed_in_it() {
        let takes = Scratch::new("catch_up_obs_not_recorded_game_closed");
        let m = manifest(vec![
            block(&takes.path().join("b0"), "chain_01", 0, 900),
            block(&takes.path().join("b1"), "chain_01", 1, 2000),
        ]);
        for b in &m.blocks {
            std::fs::create_dir_all(&b.take_folder).unwrap();
            std::fs::write(b.take_folder.join("take0000"), b"x").unwrap();
        }
        take_state::save(
            &m.blocks[1].take_folder,
            ObsTakeState {
                not_recorded: true,
                ..ObsTakeState::default()
            },
        );
        let text = log(&[
            "DEMO_START 1 1 2",
            "START_RECORD - Tick 900",
            "STOP_RECORD - Tick 1000",
            "START_RECORD - Tick 2000",
        ]);
        let mut blocks =
            crate::capture_manager::verify_capture_takes_settling(&m, None, &mut |_| {});
        assert_eq!(apply_obs_not_recorded(&m, &mut blocks), 1);
        assert_eq!(
            apply_console_log(&m, &mut blocks, Some(&text), Path::new("q.log")),
            0
        );
        assert!(blocks[0].captured);
        assert!(!blocks[1].captured && blocks[1].obs_not_recorded);
        assert!(!blocks[1].cut_short && blocks[1].cut_by.is_none());
    }

    /// A clip sent to another drive just before Studio closed: its manifest
    /// file still names the drive it left, and catch-up finds it through
    /// its link, or under the batch's other session folder.
    #[test]
    fn a_take_sent_to_another_drive_is_found_where_it_is() {
        let root = Scratch::new("catch_up_moved");
        let (a, b) = (
            root.join("a").join("session_a"),
            root.join("b").join("session_a"),
        );
        std::fs::create_dir_all(a.join("chain_01_b0")).unwrap();
        std::fs::create_dir_all(b.join("chain_01_b1")).unwrap();
        std::fs::create_dir_all(b.join("chain_01_b2")).unwrap();
        let link = root.join("_take_chain_01_b2");
        native::sys::junction::create(&link, &b).unwrap();
        let mut blocks = vec![
            block(&a.join("chain_01_b0"), "chain_01", 0, 900),
            block(&a.join("chain_01_b1"), "chain_01", 1, 2000),
            block(&a.join("chain_01_b2"), "chain_01", 2, 3000),
            block(&b.join("chain_01_b9"), "chain_01", 9, 4000),
        ];
        for b in &mut blocks {
            b.route_link = Some(root.join(format!("_take_x_{}", b.block_index)));
        }
        blocks[2].route_link = Some(link.clone());
        let mut m = manifest(blocks);

        assert_eq!(follow_moved_takes(&mut m), 2);
        assert_eq!(
            m.blocks[0].take_folder,
            a.join("chain_01_b0"),
            "where it was"
        );
        assert_eq!(
            m.blocks[1].take_folder,
            b.join("chain_01_b1"),
            "another session folder"
        );
        assert_eq!(
            native::sys::junction::plain_canonical(&m.blocks[2].take_folder).unwrap(),
            native::sys::junction::plain_canonical(&b.join("chain_01_b2")).unwrap(),
            "through its link"
        );
        assert_eq!(
            m.blocks[3].take_folder,
            b.join("chain_01_b9"),
            "nowhere: left as it was"
        );
        let _ = native::sys::junction::remove(&link);
    }

    /// A link of the same name that a later batch left beside the game
    /// leads to that batch's takes: never followed.
    #[test]
    fn a_later_batchs_link_of_the_same_name_is_not_followed() {
        let root = Scratch::new("catch_up_other_batch");
        let mine = root.join("a").join("session_a");
        let newer = root.join("a").join("session_new");
        std::fs::create_dir_all(newer.join("chain_01_b2")).unwrap();
        let link = root.join("_take_chain_01_b2");
        native::sys::junction::create(&link, &newer).unwrap();
        let mut blocks = vec![block(&mine.join("chain_01_b2"), "chain_01", 2, 900)];
        blocks[0].route_link = Some(link.clone());
        let mut m = manifest(blocks);
        assert_eq!(follow_moved_takes(&mut m), 0);
        assert_eq!(m.blocks[0].take_folder, mine.join("chain_01_b2"));
        let _ = native::sys::junction::remove(&link);
    }

    /// A block written through its drive's link never moved: left alone.
    #[test]
    fn a_block_without_a_link_of_its_own_is_left_alone() {
        let root = Scratch::new("catch_up_unmoved");
        let (a, b) = (root.join("a").join("s"), root.join("b").join("s"));
        std::fs::create_dir_all(b.join("chain_01_b1")).unwrap();
        let mut m = manifest(vec![
            block(&a.join("chain_01_b1"), "chain_01", 1, 900),
            block(&b.join("chain_01_b2"), "chain_01", 2, 2000),
        ]);
        assert_eq!(follow_moved_takes(&mut m), 0);
        assert_eq!(m.blocks[0].take_folder, a.join("chain_01_b1"));
    }
}
