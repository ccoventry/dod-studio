//! What the game and OBS said about each clip, applied to the takes a batch
//! left on disk (#1109, #1401). The take check (`capture_manager`'s
//! `check_takes`) first asks the disk; this then adds what only the batch's
//! own reports know:
//!
//! - The batch ended while a clip recorded (#1081, `mark_cut_short`, which
//!   `check_takes` runs first): that clip is cut short, with what ended it.
//! - OBS started recording a clip after its first frame (#1109): the take is
//!   missing its opening, so it isn't captured.
//! - A clip's OBS recording did not start (#2271): the clip played on
//!   unrecorded, so it isn't captured, whatever its folder holds.
//! - The game recorded a clip with no start, no stop or no frames (#1401):
//!   a failed clip, not captured, whatever its folder holds.
//! - The game recorded a clip shorter than planned, or without one of its
//!   planned kills (#1401): captured, since the take may still be usable,
//!   but flagged on Last Batch, in a toast and in the activity log.
//! - A clip's demo stopped while OBS recorded it: not the whole clip, so it
//!   isn't captured. The session wrote that beside the take; the game's own
//!   summary says it too, but not of a clip that had yet to start, nor with no
//!   events pipe to bring it.
//! - The game skipped a clip's demo (#2025): no take, with the hook's reason
//!   on Last Batch.
//! - The game froze while an OBS clip recorded (#2388): OBS records the
//!   window on the wall clock, so the take holds a still picture for as long
//!   as the freeze. If the game came back, it is captured, since the rest of
//!   the take is whole, with the freeze's length on Last Batch.
//!
//! The verdicts themselves are `native::capture_engine::clip_verdict`'s.

use std::path::Path;
use std::time::Instant;

use native::capture_engine::ClipSummary;
use native::capture_engine::GameFreeze;
use native::capture_engine::clip_verdict::{
    self, ClipFailure, ClipVerdict, demo_ordinals, recording_order,
};
use native::hlcr::take_plan::TakePlan;
use native::log_markdown;
use native::obs::take_state::{self, ObsTakeState};

use crate::capture_manager::{CaptureManifest, CutBy, Records, VerifiedBlock};

/// What the batch's listener heard about its clips while it ran.
#[derive(Debug, Default)]
pub(crate) struct ClipEvidence {
    /// The clips OBS started recording late (#1109).
    pub late_starts: Vec<native::obs::LateStart>,
    /// The OBS takes salvaged after their stop failed (#2066), by take folder.
    pub salvaged: Vec<std::path::PathBuf>,
    /// The OBS clips whose recording did not start (#2271), by take folder.
    pub not_recorded: Vec<std::path::PathBuf>,
    /// The hook's summary of each clip it recorded (#1221).
    pub reports: Vec<ClipSummary>,
    /// The demos the hook's batch skipped, and why (#2025).
    pub skipped_demos: Vec<SkippedDemo>,
    /// The freezes that held a clip's recording still (#2388).
    pub freezes: Vec<ClipFreeze>,
    /// The freeze still going, if a clip was recording when the game said it
    /// froze, as long as it was then, and when that was.
    pub frozen_in: Option<(ClipFreeze, Instant)>,
}

/// A freeze while a clip recorded (#2388): the markers' count when the game
/// said it froze, which finds the clip ([`recording_block`]), and how long the
/// game drew none.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClipFreeze {
    pub records: Records,
    pub stalled: std::time::Duration,
}

impl ClipEvidence {
    /// Keeps a freeze while a clip recorded, once the game came back from it
    /// (#2388). The clip is the one recording when `GAME_FROZEN` arrived:
    /// the hook queues that line while the engine thread is stuck, so
    /// nothing the game says can come between the freeze's start and it,
    /// and a clip recording then started before the freeze and can't stop
    /// until the game draws again, so the whole freeze is in it.
    /// `GAME_RESUMED` gives only the length: the watchdog notices frames
    /// coming back up to half a second late (more while it writes a hang's
    /// dump), and by then the clip may have stopped, or the next one
    /// started. The hook sends `GAME_RESUMED` only after a `GAME_FROZEN` it
    /// sent. One still going when the batch ends is kept by
    /// [`Self::end_freeze`].
    pub(crate) fn note_freeze(&mut self, freeze: GameFreeze, records: Records) {
        match freeze {
            GameFreeze::Frozen(stalled) => {
                self.frozen_in = records
                    .recording()
                    .then(|| (ClipFreeze { records, stalled }, Instant::now()));
            }
            GameFreeze::Resumed(stalled) => {
                if let Some((freeze, _)) = self.frozen_in.take() {
                    self.freezes.push(ClipFreeze { stalled, ..freeze });
                }
            }
        }
    }

    /// Keeps a freeze still going as the batch ends (Cancel, the game closed),
    /// as long as it got. The batch's end cuts its clip short
    /// (`mark_cut_short`), which is what Last Batch says; the still picture in
    /// the partial take is the freeze's. The hook says when the game goes on
    /// again for as long as Studio listens, so one left here never ended.
    pub(crate) fn end_freeze(&mut self) {
        if let Some((freeze, said_at)) = self.frozen_in.take() {
            let stalled = freeze.stalled + said_at.elapsed();
            self.freezes.push(ClipFreeze { stalled, ..freeze });
        }
    }

    /// Keeps the demo the hook's batch skipped (#2025) and returns the
    /// `capture_demo_skipped` payload for the Capture page. `demo_names` are
    /// the batch's demo files in `DEMO_START` order. A number outside them
    /// (a hook of another version, a batch file edited by hand) names no
    /// demo: the payload carries the hook's whole line and nothing is kept.
    pub(crate) fn note_skipped(
        &mut self,
        problem: &native::capture_engine::BatchProblem,
        demo_names: &[String],
    ) -> serde_json::Value {
        let named = problem.demo.and_then(|number| {
            let file = demo_names.get((number as usize).checked_sub(1)?)?;
            (!file.is_empty()).then(|| (number, file.clone()))
        });
        let Some((number, file)) = named else {
            return serde_json::json!({ "demo": null, "number": null, "why": problem.line });
        };
        self.skipped_demos.push(SkippedDemo {
            demo: number,
            file: file.clone(),
            why: problem.why.clone(),
        });
        serde_json::json!({ "demo": file, "number": number, "why": problem.why })
    }
}

/// A demo the hook's batch skipped (#2025).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SkippedDemo {
    /// 1-based, as `DEMO_START` counts it.
    pub demo: u32,
    /// The demo's file name, for the activity log.
    pub file: String,
    /// Why, in the hook's words.
    pub why: String,
}

/// The rate the hook's frame count can be read at: the movie modes' video
/// rate. OBS and AGR record something other than the frames the hook counts.
fn video_fps(manifest: &CaptureManifest) -> Option<f64> {
    let mode = manifest.capture_mode.as_str();
    let hlae_video = mode == native::patch::CaptureMode::DirectToVideo.to_str_id()
        || mode == native::patch::CaptureMode::FrameSequence.to_str_id();
    (hlae_video && manifest.capture_fps > 0).then_some(f64::from(manifest.capture_fps))
}

/// The plan to record beside a take with this `verdict`: without its kills
/// when the clip isn't whole. It may have started late, and then every kill
/// sits that much too late in its video (#2067).
pub(crate) fn plan_to_record(
    plan: Option<TakePlan>,
    verdict: Option<ClipVerdict>,
) -> Option<TakePlan> {
    plan.map(|plan| {
        if verdict.is_some() {
            without_kills(plan)
        } else {
            plan
        }
    })
}

fn without_kills(mut plan: TakePlan) -> TakePlan {
    plan.kills.clear();
    plan
}

/// [`plan_to_record`] for the take at `folder` while its batch still runs,
/// from the hook's summaries so far. `frozen`: the game froze while it
/// recorded, which the take's own state only says at the batch's end
/// ([`mark_frozen`]).
pub(crate) fn plan_so_far(
    manifest: &CaptureManifest,
    reports: &[ClipSummary],
    frozen: bool,
    folder: &Path,
) -> Option<TakePlan> {
    let verdicts = clip_verdict::verdicts(&manifest.blocks, reports, video_fps(manifest));
    let (block, verdict) = manifest
        .blocks
        .iter()
        .zip(verdicts)
        .find(|(block, _)| block.take_folder == folder)?;
    let plan = plan_to_record(block.plan.clone(), verdict)?;
    Some(if frozen { without_kills(plan) } else { plan })
}

/// The take folder a game freeze leaves a still picture in, when a clip was
/// recording as it began and its take holds one ([`holds_still_pictures`]).
pub(crate) fn frozen_take(manifest: &CaptureManifest, records: Records) -> Option<&Path> {
    if !holds_still_pictures(manifest) {
        return None;
    }
    recording_block(manifest, records).map(|i| manifest.blocks[i].take_folder.as_path())
}

/// Marks each take OBS started recording after its clip's first frame
/// (#1109) as missing its opening: not captured, not renderable, so the
/// highlights stay to capture again and the clean-up leaves it alone.
fn mark_started_late(verified: &mut [VerifiedBlock], late_starts: &[native::obs::LateStart]) {
    for late in late_starts {
        let Some(block) = block_at_folder(verified, &late.take_folder) else {
            continue;
        };
        block.started_late_ms = Some(late.late.as_millis() as u64);
        block.captured = false;
        block.renderable = false;
        log_markdown(&crate::messages::capture::take_verify_started_late(
            &block.take_key,
            block.started_late_ms.unwrap_or_default(),
            &block.take_folder,
        ));
    }
}

/// The take the batch checked in `folder`, as the OBS session names it.
fn block_at_folder<'a>(
    verified: &'a mut [VerifiedBlock],
    folder: &Path,
) -> Option<&'a mut VerifiedBlock> {
    verified
        .iter_mut()
        .find(|b| Path::new(&b.take_folder) == folder)
}

/// Marks each take whose OBS recording did not start (#2271) as not
/// captured, not renderable: nothing was recorded for its clip, so whatever
/// its folder holds is not its recording, and its highlights stay to
/// capture again. What the folder's content said of the take (cut short,
/// short) goes too. Marked as reached (`obs_not_recorded`), so Last Batch
/// shows it as Missing also when the failed start ended the batch; the
/// activity log says why.
fn mark_not_recorded(verified: &mut [VerifiedBlock], folders: &[std::path::PathBuf]) {
    for folder in folders {
        let Some(block) = block_at_folder(verified, folder) else {
            continue;
        };
        mark_one_not_recorded(block);
    }
}

/// Marks one take whose OBS recording did not start (#2271), for the
/// batch's own report and the catch-up's state file alike.
pub(crate) fn mark_one_not_recorded(block: &mut VerifiedBlock) {
    block.obs_not_recorded = true;
    block.captured = false;
    block.renderable = false;
    block.cut_short = false;
    block.cut_by = None;
    block.short_take = None;
    log_markdown(&crate::messages::capture::take_verify_obs_not_recorded(
        &block.take_key,
        &block.take_folder,
    ));
}

/// Puts each clip's verdict on its take: a failed clip is not captured, a
/// short one stays captured with the warning. A take the batch's end cut
/// short or whose video stopped early already says why it isn't whole, and
/// keeps that, as does a clip OBS did not record. Returns how many captured
/// takes are short.
fn mark_verdicts(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    reports: &[ClipSummary],
) -> usize {
    let verdicts = clip_verdict::verdicts(&manifest.blocks, reports, video_fps(manifest));
    let mut short = 0;
    for (block, verdict) in verified.iter_mut().zip(verdicts) {
        let Some(verdict) = verdict else { continue };
        if block.cut_short
            || block.started_late_ms.is_some()
            || block.obs_salvaged
            || block.obs_not_recorded
            || block.wrong_size.is_some()
        {
            continue;
        }
        match verdict {
            ClipVerdict::Failed(why) => mark_clip_failed(block, why),
            ClipVerdict::Short(s) => {
                block.clip_verdict = Some(verdict);
                short += usize::from(block.captured);
                log_markdown(&crate::messages::capture::take_verify_clip_short(
                    &block.take_key,
                    s,
                ));
            }
        }
    }
    short
}

/// Marks a take whose clip failed as not captured, not renderable, and says
/// why.
pub(crate) fn mark_clip_failed(block: &mut VerifiedBlock, why: ClipFailure) {
    block.clip_verdict = Some(ClipVerdict::Failed(why));
    block.captured = false;
    block.renderable = false;
    // The game's own failure is why there is no video (#2082): a clip it
    // never recorded never started FFmpeg either.
    block.no_video = false;
    log_markdown(&crate::messages::capture::take_verify_clip_failed(
        &block.take_key,
        why,
        &block.take_folder,
    ));
}

/// Marks a captured take whose demo stopped while OBS recorded it, by the
/// state the session kept beside it, as the clip that never ended which it is.
/// For the batch's own take check and the catch-up's alike. Returns whether it
/// did.
pub(crate) fn mark_cut_by_demo_end(block: &mut VerifiedBlock, state: &ObsTakeState) -> bool {
    let cut = state.cut_by_demo_end && block.captured && !block.rendered;
    if cut {
        mark_clip_failed(block, ClipFailure::NoStop);
    }
    cut
}

/// Puts the game's reason on each clip without a take whose demo the hook's
/// batch skipped (#2025), so Last Batch says why instead of only "Missing".
/// A clip the demo recorded before the skip keeps its take, and a clip
/// cut short by the skip keeps its partial one: only a clip with nothing to
/// show is marked and counted.
fn mark_skipped_demos(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    skipped: &[SkippedDemo],
) {
    let ordinals = demo_ordinals(&manifest.blocks);
    for skip in skipped {
        let mut count = 0;
        for (block, _) in verified
            .iter_mut()
            .zip(&ordinals)
            .filter(|(b, o)| **o == skip.demo && !crate::unreached_clips::shows_it_was_reached(b))
        {
            block.skipped_by_game = Some(skip.why.clone());
            count += 1;
        }
        if count > 0 {
            log_markdown(&crate::messages::capture::take_verify_demo_skipped(
                count, &skip.file, &skip.why,
            ));
        }
    }
}

/// The position in `manifest.blocks` of the clip `records` says is
/// recording, if one is (more starts than stops). It is the block of the
/// demo playing whose `record_start_tick` is the tick the last
/// `START_RECORD` named. Without a demo, the first block from position
/// `stopped` in recording order with that tick: a demo the hook's batch
/// skipped sends no markers, so the recording clip can sit further on than
/// the count says (#861's `resolve_block` does the same). With no tick, or
/// none matching, the block at `stopped`. Without markers both counts are 0
/// and there is none. The clip the batch's end cut short (#1081), and the
/// one a freeze held still (#2388, `mark_frozen`).
pub(crate) fn recording_block(manifest: &CaptureManifest, records: Records) -> Option<usize> {
    if !records.recording() {
        return None;
    }
    let order = recording_order(&manifest.blocks);
    let demo = demo_ordinals(&manifest.blocks);
    let by_tick = records.last_start_tick().and_then(|tick| {
        let starts_at = |i: usize| i64::from(manifest.blocks[i].record_start_tick) == tick;
        match records.last_start_demo() {
            Some(d) => order.iter().find(|&&i| demo[i] == d && starts_at(i)),
            None => order
                .iter()
                .skip(records.stopped())
                .find(|&&i| starts_at(i)),
        }
    });
    by_tick.or_else(|| order.get(records.stopped())).copied()
}

/// Marks the clip the batch's end cut short (#1081), with what ended it:
/// the one still recording ([`recording_block`]).
pub(crate) fn mark_cut_short(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    records: Records,
    cut_by: CutBy,
) {
    if let Some(block) = recording_block(manifest, records).and_then(|i| verified.get_mut(i)) {
        mark_one_cut_short(manifest, block, cut_by);
    }
}

/// [`mark_cut_short`] for the clip already known to be the one cut.
pub(crate) fn mark_one_cut_short(
    manifest: &CaptureManifest,
    block: &mut VerifiedBlock,
    cut_by: CutBy,
) {
    // A cut clip's take is short too: the batch's end is the reason it gives,
    // also for a take with no video yet (#2082) or one salvaged after OBS's
    // stop failed (#2066): the end is why.
    block.cut_short = block.captured || block.cut_short || block.no_video || block.obs_salvaged;
    block.no_video = false;
    block.obs_salvaged = false;
    if block.cut_short {
        block.cut_by = Some(cut_by);
        // The session's last stop succeeded, so the take's own state reads
        // whole: the Render tab and take cleanup only see the disk (#2115).
        if manifest.capture_mode == native::patch::CaptureMode::Obs.to_str_id() {
            native::obs::take_state::note_cut_by_batch_end(Path::new(&block.take_folder));
        }
    }
    block.short_take = None;
    block.captured = false;
    block.renderable = false;
}

/// Whether a take of this batch records a game freeze as a still picture
/// (#2388). OBS records the game's window on the wall clock while the demo
/// plays at real time (`host_framerate 0`), so a freeze adds its length of
/// unchanging picture to the file. HLAE's frame sequence and direct-to-video
/// and AGR record one frame per frame the game draws, on a fixed step of
/// demo time (`mirv_movie_fps`, `host_framerate`): a freeze draws no frame,
/// so it adds nothing to the take and the demo doesn't move on meanwhile;
/// their takes come out whole and are left unmarked.
fn holds_still_pictures(manifest: &CaptureManifest) -> bool {
    manifest.capture_mode == native::patch::CaptureMode::Obs.to_str_id()
}

/// Puts each freeze on the OBS take recording when it began (#2388). Only a
/// captured take is marked: one that isn't already says why (cut short,
/// started late, salvaged, failed), and a take gets one reason. A clip held
/// still by two freezes keeps both lengths. The take's own state on disk says
/// it either way, for the Render tab's take checks.
fn mark_frozen(manifest: &CaptureManifest, verified: &mut [VerifiedBlock], freezes: &[ClipFreeze]) {
    if !holds_still_pictures(manifest) {
        return;
    }
    for freeze in freezes {
        let Some(block) =
            recording_block(manifest, freeze.records).and_then(|i| verified.get_mut(i))
        else {
            continue;
        };
        native::obs::take_state::note_frozen(Path::new(&block.take_folder), freeze.stalled);
        if !block.captured {
            continue;
        }
        let secs = freeze.stalled.as_secs_f64();
        block.freeze_secs.push(secs);
        log_markdown(
            &crate::messages::capture::take_verify_recorded_across_freeze(&block.take_key, secs),
        );
    }
}

/// Applies everything in `evidence` to `verified`. Returns how many
/// captured takes are shorter than planned, for the batch's last line.
pub(crate) fn apply(
    manifest: &CaptureManifest,
    verified: &mut [VerifiedBlock],
    evidence: &ClipEvidence,
) -> usize {
    mark_started_late(verified, &evidence.late_starts);
    crate::salvaged_obs_takes::mark_reported_salvaged(verified, &evidence.salvaged);
    mark_not_recorded(verified, &evidence.not_recorded);
    let short = mark_verdicts(manifest, verified, &evidence.reports);
    if manifest.capture_mode == native::patch::CaptureMode::Obs.to_str_id() {
        for (block, planned) in verified.iter_mut().zip(&manifest.blocks) {
            if let Some(state) = take_state::read(&planned.take_folder) {
                mark_cut_by_demo_end(block, &state);
            }
        }
    }
    mark_skipped_demos(manifest, verified, &evidence.skipped_demos);
    // Last, once every reason a take isn't captured is on it.
    mark_frozen(manifest, verified, &evidence.freezes);
    short
}

#[cfg(test)]
mod tests {
    use super::*;
    use native::capture_engine::clip_verdict::{ClipFailure, ShortClip};
    use native::hlcr::take_plan::PlannedKill;

    fn manifest(mode: &str, plans: &[Option<f64>]) -> CaptureManifest {
        CaptureManifest {
            session_id: "s".into(),
            blocks: plans
                .iter()
                .enumerate()
                .map(|(i, length)| native::patch::types::CaptureBlock {
                    demo_name: "a".into(),
                    block_index: i,
                    drive_index: 0,
                    take_folder: format!("a_b{i}").into(),
                    take_key: format!("s/a_b{i}"),
                    source_streak_indices: vec![i],
                    start_tick: 0,
                    end_tick: 0,
                    record_start_tick: 0,
                    record_stop_tick: 0,
                    ramped_gaps: 0,
                    plan: length.map(|length_secs| TakePlan {
                        length_secs,
                        kill_offsets_secs: vec![1.0],
                        sped_up: Vec::new(),
                        lead_secs: None,
                        kills: Vec::new(),
                    }),
                    planned_bytes: None,
                    route_link: None,
                })
                .collect(),
            capture_fps: 60,
            capture_mode: mode.into(),
            agr_fps: 0,
            streak_uids: vec![],
            one_alone: false,
            streak_sources: vec![],
            project_path: None,
            settings: None,
        }
    }

    fn on_disk(manifest: &CaptureManifest) -> Vec<VerifiedBlock> {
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

    /// The hook's summary of clip `n` of demo 1.
    fn report(n: u32, line: &str) -> ClipSummary {
        let mut c = native::capture_engine::ClipSummary {
            markers: Vec::new(),
            ..Default::default()
        };
        for field in line.split(' ') {
            match field.split_once('=') {
                Some(("start", v)) => c.start = v.parse().ok(),
                Some(("stop", v)) => c.stop = v.parse().ok(),
                Some(("frames", v)) => c.frames = v.parse().ok(),
                Some(("markers", v)) => c.markers = v.split(',').map(str::to_string).collect(),
                _ => {}
            }
        }
        c.demo = Some((1, 1));
        c.demo_clip = Some((n, 2));
        c
    }

    /// #2025: the clips of a demo the game skipped get its reason; a clip it
    /// recorded before the skip keeps its take, and other demos are untouched.
    #[test]
    fn a_skipped_demos_clips_without_a_take_get_the_games_reason() {
        let mut m = manifest("ffmpeg", &[None, None, None]);
        m.blocks[2].demo_name = "b".into();
        let mut blocks = on_disk(&m);
        blocks[1].captured = false;
        blocks[2].captured = false;
        blocks[1].bytes = 0;
        blocks[2].bytes = 0;
        let evidence = ClipEvidence {
            late_starts: vec![],
            reports: vec![],
            skipped_demos: vec![SkippedDemo {
                demo: 1,
                file: "a.dem".into(),
                why: "the demo stopped playing".into(),
            }],
            salvaged: vec![],
            not_recorded: vec![],
            freezes: vec![],
            frozen_in: None,
        };
        apply(&m, &mut blocks, &evidence);
        let got: Vec<_> = blocks
            .iter()
            .map(|b| b.skipped_by_game.as_deref())
            .collect();
        assert_eq!(got, [None, Some("the demo stopped playing"), None]);
    }

    /// #2025: a clip the skip cut short has a partial take to show, so it is
    /// not marked skipped; a clip with nothing is.
    #[test]
    fn a_clip_cut_short_by_the_skip_keeps_its_own_status() {
        let m = manifest("ffmpeg", &[None, None]);
        let mut blocks = on_disk(&m);
        blocks[0].captured = false;
        blocks[0].cut_short = true;
        blocks[1].captured = false;
        blocks[1].bytes = 0;
        let evidence = ClipEvidence {
            skipped_demos: vec![SkippedDemo {
                demo: 1,
                file: "a.dem".into(),
                why: "the demo stopped playing".into(),
            }],
            ..ClipEvidence::default()
        };
        apply(&m, &mut blocks, &evidence);
        assert_eq!(blocks[0].skipped_by_game, None);
        assert!(blocks[1].skipped_by_game.is_some());
    }

    /// #2025: the payload names the demo by file and number; a number outside
    /// the batch names no demo and keeps nothing.
    #[test]
    fn a_skip_is_noted_by_number_and_an_unknown_number_names_no_demo() {
        let names = vec!["a.dem".to_string(), "a.dem".to_string()];
        let problem = |demo, why: &str| native::capture_engine::BatchProblem {
            demo,
            why: why.into(),
            line: format!("the line: {why}"),
        };
        let mut evidence = ClipEvidence::default();
        let got = evidence.note_skipped(&problem(Some(2), "stopped"), &names);
        assert_eq!(
            got,
            serde_json::json!({ "demo": "a.dem", "number": 2, "why": "stopped" })
        );
        assert_eq!(evidence.skipped_demos.len(), 1);
        assert_eq!(evidence.skipped_demos[0].demo, 2);
        let got = evidence.note_skipped(&problem(Some(7), "stopped"), &names);
        assert_eq!(
            got,
            serde_json::json!({ "demo": null, "number": null, "why": "the line: stopped" })
        );
        let got = evidence.note_skipped(&problem(None, "no file"), &names);
        assert_eq!(got["demo"], serde_json::Value::Null);
        assert_eq!(evidence.skipped_demos.len(), 1);
    }

    /// #1109: a take OBS started after its clip did is missing the opening.
    #[test]
    fn a_take_obs_started_late_is_not_captured_and_says_by_how_much() {
        let m = manifest("obs", &[None, None]);
        let mut blocks = on_disk(&m);
        let evidence = ClipEvidence {
            late_starts: vec![native::obs::LateStart {
                take_folder: "a_b1".into(),
                late: std::time::Duration::from_millis(240),
            }],
            reports: vec![],
            skipped_demos: vec![],
            salvaged: vec![],
            not_recorded: vec![],
            freezes: vec![],
            frozen_in: None,
        };
        apply(&m, &mut blocks, &evidence);
        let got: Vec<_> = blocks
            .iter()
            .map(|b| (b.captured, b.renderable, b.started_late_ms))
            .collect();
        assert_eq!(got, [(true, true, None), (false, false, Some(240))]);
        assert!(blocks.iter().all(|b| !b.cut_short));
    }

    /// #2066, review of #2109: a salvage the session reported marks the
    /// take though no state file says so; a late start wins over it.
    #[test]
    fn a_take_obs_reported_salvaged_is_not_captured() {
        let m = manifest("obs", &[None, None, None]);
        let mut blocks = on_disk(&m);
        let evidence = ClipEvidence {
            late_starts: vec![native::obs::LateStart {
                take_folder: "a_b2".into(),
                late: std::time::Duration::from_millis(240),
            }],
            reports: vec![],
            skipped_demos: vec![],
            salvaged: vec!["a_b1".into(), "a_b2".into()],
            not_recorded: vec![],
            freezes: vec![],
            frozen_in: None,
        };
        apply(&m, &mut blocks, &evidence);
        let got: Vec<_> = blocks
            .iter()
            .map(|b| (b.captured, b.obs_salvaged, b.started_late_ms))
            .collect();
        assert_eq!(
            got,
            [
                (true, false, None),
                (false, true, None),
                (false, false, Some(240))
            ]
        );
    }

    /// #2271: a clip whose OBS recording did not start played on
    /// unrecorded, so it is not captured, though its folder holds a file.
    #[test]
    fn a_clip_obs_did_not_record_is_not_captured_whatever_its_folder_holds() {
        let m = manifest("obs", &[None, None, None]);
        let mut blocks = on_disk(&m);
        // What the folder's file made of the take goes with it: Cancel cut
        // the clip, but nothing of it was recorded.
        blocks[1].cut_short = true;
        blocks[1].cut_by = Some(crate::capture_manager::CutBy::Cancel);
        let evidence = ClipEvidence {
            not_recorded: vec!["a_b1".into()],
            ..ClipEvidence::default()
        };
        apply(&m, &mut blocks, &evidence);
        let got: Vec<_> = blocks
            .iter()
            .map(|b| (b.captured, b.renderable, b.obs_not_recorded, b.cut_short))
            .collect();
        assert_eq!(
            got,
            [
                (true, true, false, false),
                (false, false, true, false),
                (true, true, false, false)
            ]
        );
        assert_eq!(blocks[1].cut_by, None);
    }

    /// #2271: a hook report that fails a clip OBS did not record doesn't
    /// give it a verdict, so Last Batch reads Missing, not failed.
    #[test]
    fn a_clip_obs_did_not_record_gets_no_verdict_from_a_failing_report() {
        let m = manifest("obs", &[None, None]);
        let mut blocks = on_disk(&m);
        let evidence = ClipEvidence {
            reports: vec![report(2, "start=0 markers=START_RECORD")],
            not_recorded: vec!["a_b1".into()],
            ..ClipEvidence::default()
        };
        apply(&m, &mut blocks, &evidence);
        assert_eq!(blocks[1].clip_verdict, None);
        assert!(blocks[1].obs_not_recorded && !blocks[1].captured);
        assert!(blocks[0].captured && blocks[0].clip_verdict.is_none());
    }

    /// #1398's case S: the game's clip had no start, the take folder held
    /// something, and the highlights used to be marked Captured.
    #[test]
    fn a_failed_clip_is_not_captured_however_full_its_folder() {
        let m = manifest("direct_to_video", &[Some(10.0), Some(10.0)]);
        let mut blocks = on_disk(&m);
        // The take check found it without video too (#2082): the game's
        // failure, not FFmpeg, is why.
        blocks[1].no_video = true;
        blocks[1].captured = false;
        let evidence = ClipEvidence {
            late_starts: vec![],
            reports: vec![
                report(
                    1,
                    "start=0 stop=10 frames=600 markers=AUDIO_SYNC,START_RECORD,STOP_RECORD",
                ),
                report(2, "stop=30 markers=AUDIO_SYNC,STOP_RECORD"),
            ],
            skipped_demos: vec![],
            salvaged: vec![],
            not_recorded: vec![],
            freezes: vec![],
            frozen_in: None,
        };
        assert_eq!(apply(&m, &mut blocks, &evidence), 0);
        assert!(blocks[0].captured && blocks[0].clip_verdict.is_none());
        assert!(!blocks[1].captured && !blocks[1].renderable && !blocks[1].no_video);
        assert_eq!(
            blocks[1].clip_verdict,
            Some(ClipVerdict::Failed(ClipFailure::NoStart))
        );
    }

    #[test]
    fn a_short_clip_stays_captured_with_its_warning() {
        let m = manifest("direct_to_video", &[Some(20.0)]);
        let mut blocks = on_disk(&m);
        let evidence = ClipEvidence {
            late_starts: vec![],
            reports: vec![report(
                1,
                "start=0 stop=12 frames=720 markers=START_RECORD,STOP_RECORD",
            )],
            skipped_demos: vec![],
            salvaged: vec![],
            not_recorded: vec![],
            freezes: vec![],
            frozen_in: None,
        };
        assert_eq!(apply(&m, &mut blocks, &evidence), 1);
        assert!(blocks[0].captured);
        assert_eq!(
            blocks[0].clip_verdict,
            Some(ClipVerdict::Short(ShortClip {
                recorded_secs: 12.0,
                planned_secs: 20.0,
                kills_outside: 0
            }))
        );
    }

    /// The batch's end already says why a take it cut short isn't whole.
    #[test]
    fn a_take_the_batch_end_cut_short_keeps_its_own_reason() {
        let m = manifest("direct_to_video", &[Some(20.0)]);
        let mut blocks = on_disk(&m);
        blocks[0].cut_short = true;
        blocks[0].captured = false;
        let evidence = ClipEvidence {
            late_starts: vec![],
            reports: vec![report(1, "start=0 frames=300 markers=START_RECORD")],
            skipped_demos: vec![],
            salvaged: vec![],
            not_recorded: vec![],
            freezes: vec![],
            frozen_in: None,
        };
        apply(&m, &mut blocks, &evidence);
        assert_eq!(blocks[0].clip_verdict, None);
    }

    /// The markers' count while clip `n` (1-based) of demo 1 records, its
    /// block starting at tick `n * 100` ([`freeze_manifest`]).
    fn recording_clip(n: usize) -> Records {
        let mut records = Records::default();
        records.demo_started(1);
        for i in 0..n {
            if i > 0 {
                records.clip_stopped();
            }
            records.clip_started(Some(i as i64 * 100 + 100));
        }
        records
    }

    /// Three clips of one demo, each starting at its own tick.
    fn freeze_manifest(mode: &str) -> CaptureManifest {
        let mut m = manifest(mode, &[None, None, None]);
        for (i, block) in m.blocks.iter_mut().enumerate() {
            block.record_start_tick = i as i32 * 100 + 100;
        }
        m
    }

    /// A freeze of `secs` the game came back from while clip `n` recorded.
    fn freeze_in_clip(n: usize, secs: u64) -> ClipFreeze {
        ClipFreeze {
            records: recording_clip(n),
            stalled: std::time::Duration::from_secs(secs),
        }
    }

    /// #2388: OBS went on recording a frozen game, so the clip the freeze
    /// came in holds a still picture that long: captured, with the length.
    #[test]
    fn an_obs_clip_recorded_across_a_freeze_is_captured_with_its_length() {
        let m = freeze_manifest("obs");
        let mut blocks = on_disk(&m);
        let evidence = ClipEvidence {
            freezes: vec![freeze_in_clip(2, 40)],
            ..ClipEvidence::default()
        };
        apply(&m, &mut blocks, &evidence);
        let got: Vec<_> = blocks
            .iter()
            .map(|b| (b.captured, b.renderable, b.freeze_secs.clone()))
            .collect();
        assert_eq!(
            got,
            [
                (true, true, vec![]),
                (true, true, vec![40.0]),
                (true, true, vec![])
            ]
        );
    }

    /// #2388: HLAE's movie modes and AGR record one frame per frame the
    /// game draws, so a freeze adds nothing to the take: no mark.
    #[test]
    fn a_freeze_marks_no_take_of_the_frame_locked_modes() {
        for mode in ["frame_sequence", "direct_to_video", "agr"] {
            let m = freeze_manifest(mode);
            let mut blocks = on_disk(&m);
            let evidence = ClipEvidence {
                freezes: vec![freeze_in_clip(2, 40)],
                ..ClipEvidence::default()
            };
            apply(&m, &mut blocks, &evidence);
            assert!(blocks.iter().all(|b| b.freeze_secs.is_empty()), "{mode}");
        }
    }

    /// #2388: a take that isn't captured already says why; it gets no
    /// second reason.
    #[test]
    fn a_take_not_captured_gets_no_freeze_mark() {
        let m = freeze_manifest("obs");
        let mut blocks = on_disk(&m);
        let evidence = ClipEvidence {
            late_starts: vec![native::obs::LateStart {
                take_folder: "a_b1".into(),
                late: std::time::Duration::from_millis(240),
            }],
            freezes: vec![freeze_in_clip(2, 40)],
            ..ClipEvidence::default()
        };
        apply(&m, &mut blocks, &evidence);
        assert_eq!(blocks[1].started_late_ms, Some(240));
        assert!(blocks[1].freeze_secs.is_empty());
    }

    /// #2388: two freezes in one clip each keep their length.
    #[test]
    fn a_clip_held_still_twice_keeps_both_lengths() {
        let m = freeze_manifest("obs");
        let mut blocks = on_disk(&m);
        let evidence = ClipEvidence {
            freezes: vec![freeze_in_clip(3, 25), freeze_in_clip(3, 30)],
            ..ClipEvidence::default()
        };
        apply(&m, &mut blocks, &evidence);
        assert_eq!(blocks[2].freeze_secs, vec![25.0, 30.0]);
        assert!(blocks[..2].iter().all(|b| b.freeze_secs.is_empty()));
    }

    /// The demo stopped while OBS recorded, and no summary of the clip came:
    /// it had yet to start, or there is no events pipe. The session's word
    /// beside the take is enough, so its highlights stay to capture again.
    #[test]
    fn a_clip_whose_demo_stopped_is_not_captured_without_the_games_word() {
        let scratch = crate::test_support::Scratch::new("clip_verdicts_demo_stopped");
        let mut m = manifest("obs", &[None, None]);
        for block in &mut m.blocks {
            block.take_folder = scratch.path().join(&block.take_folder);
            std::fs::create_dir_all(&block.take_folder).unwrap();
        }
        take_state::save(
            &m.blocks[0].take_folder,
            ObsTakeState {
                cut_by_demo_end: true,
                ..ObsTakeState::default()
            },
        );
        let mut blocks = on_disk(&m);
        apply(&m, &mut blocks, &ClipEvidence::default());
        assert!(!blocks[0].captured && !blocks[0].renderable);
        assert_eq!(
            blocks[0].clip_verdict,
            Some(ClipVerdict::Failed(ClipFailure::NoStop))
        );
        assert!(blocks[1].captured && blocks[1].clip_verdict.is_none());
    }

    /// The Render tab's take checks have only the disk, so the freeze is in
    /// the take's own state, for a take that isn't captured too.
    #[test]
    fn a_freeze_is_kept_with_the_take_it_held_still() {
        let scratch = crate::test_support::Scratch::new("clip_verdicts_freeze_on_disk");
        let mut m = freeze_manifest("obs");
        for block in &mut m.blocks {
            block.take_folder = scratch.path().join(&block.take_folder);
            std::fs::create_dir_all(&block.take_folder).unwrap();
        }
        let mut blocks = on_disk(&m);
        blocks[0].captured = false;
        let evidence = ClipEvidence {
            freezes: vec![freeze_in_clip(1, 25), freeze_in_clip(2, 40)],
            ..ClipEvidence::default()
        };
        apply(&m, &mut blocks, &evidence);
        let kept: Vec<_> = m
            .blocks
            .iter()
            .map(|b| native::obs::take_state::read(&b.take_folder).and_then(|s| s.frozen_ms))
            .collect();
        assert_eq!(kept, [Some(25_000), Some(40_000), None]);
    }

    /// The batch ended (Cancel, the game closed) with the game still frozen:
    /// no `GAME_RESUMED` came, and the clip it was recording keeps the freeze.
    #[test]
    fn a_freeze_still_going_when_the_batch_ends_is_kept_with_the_take() {
        let scratch = crate::test_support::Scratch::new("clip_verdicts_freeze_to_the_end");
        let mut m = freeze_manifest("obs");
        for block in &mut m.blocks {
            block.take_folder = scratch.path().join(&block.take_folder);
            std::fs::create_dir_all(&block.take_folder).unwrap();
        }
        let mut blocks = on_disk(&m);
        let records = recording_clip(2);
        let mut evidence = ClipEvidence::default();
        evidence.note_freeze(FROZEN, records);
        let end = crate::capture_batch_end::BatchEnd::cancelled(records).with_clips(evidence);
        mark_cut_short(&m, &mut blocks, end.records, end.cut_by);
        apply(&m, &mut blocks, &end.clips);
        let kept = native::obs::take_state::read(&m.blocks[1].take_folder).unwrap();
        assert!(kept.cut_by_batch_end);
        assert!(kept.frozen_ms.is_some_and(|ms| ms >= 20_000), "{kept:?}");
        assert!(!blocks[1].captured && blocks[1].freeze_secs.is_empty());
    }

    /// The markers' count once clip `n` (1-based) of demo 1 has stopped.
    fn after_clip(n: usize) -> Records {
        let mut records = recording_clip(n);
        records.clip_stopped();
        records
    }

    const FROZEN: GameFreeze = GameFreeze::Frozen(std::time::Duration::from_secs(20));
    const RESUMED: GameFreeze = GameFreeze::Resumed(std::time::Duration::from_secs(40));

    /// #2406's review, finding 1 (a): the watchdog notices frames coming
    /// back late, so clip 2 may have stopped by the time `GAME_RESUMED`
    /// arrives. The freeze began while clip 2 recorded, so it is clip 2's.
    #[test]
    fn a_freeze_is_the_clip_that_recorded_when_it_began() {
        let mut evidence = ClipEvidence::default();
        evidence.note_freeze(FROZEN, recording_clip(2));
        evidence.note_freeze(RESUMED, after_clip(2));
        assert_eq!(evidence.freezes.len(), 1);
        assert_eq!(evidence.freezes[0].stalled.as_secs(), 40);
        let m = freeze_manifest("obs");
        assert_eq!(recording_block(&m, evidence.freezes[0].records), Some(1));
    }

    /// Finding 1 (b): a freeze that began between clips was recorded by no
    /// clip, though the next one started before the game's end of it came.
    #[test]
    fn a_freeze_that_began_between_clips_is_no_clips() {
        let mut evidence = ClipEvidence::default();
        evidence.note_freeze(FROZEN, after_clip(2));
        evidence.note_freeze(RESUMED, recording_clip(3));
        assert!(evidence.freezes.is_empty());
    }

    /// Finding 1 (c): an end with no freeze before it is kept by no clip.
    #[test]
    fn a_freezes_end_with_no_start_is_not_kept() {
        let mut evidence = ClipEvidence::default();
        evidence.note_freeze(RESUMED, recording_clip(1));
        assert!(evidence.freezes.is_empty());
    }

    /// #2388: a freeze is kept once it is over, once, for the clip recording
    /// when it began. One still going has no length yet, and one with no clip
    /// recording when it began was recorded by no clip.
    #[test]
    fn a_freeze_is_kept_once_for_the_clip_recording_when_it_began() {
        let mut evidence = ClipEvidence::default();
        evidence.note_freeze(FROZEN, recording_clip(1));
        assert!(evidence.freezes.is_empty());
        evidence.note_freeze(RESUMED, recording_clip(1));
        assert_eq!(evidence.freezes.len(), 1);
        evidence.note_freeze(RESUMED, recording_clip(1));
        assert_eq!(evidence.freezes.len(), 1, "one end per freeze");
        evidence.note_freeze(FROZEN, Records::default());
        evidence.note_freeze(RESUMED, Records::default());
        assert_eq!(evidence.freezes.len(), 1);
    }

    #[test]
    fn only_the_movie_modes_read_the_hooks_frame_count() {
        assert_eq!(video_fps(&manifest("direct_to_video", &[])), Some(60.0));
        assert_eq!(video_fps(&manifest("frame_sequence", &[])), Some(60.0));
        assert_eq!(video_fps(&manifest("obs", &[])), None);
        assert_eq!(video_fps(&manifest("agr", &[])), None);
    }

    /// #2067: with Render While Capturing a clip renders before the batch's
    /// end judges it, so a short one is told from the hook's summaries so far.
    #[test]
    fn a_short_clip_is_recorded_without_its_kills_while_the_batch_runs_too() {
        let mut batch = manifest("obs", &[Some(10.0), Some(10.0)]);
        for block in &mut batch.blocks {
            let plan = block.plan.as_mut().unwrap();
            plan.kills = vec![PlannedKill {
                at_secs: 1.0,
                headshot: false,
                weapon: String::new(),
            }];
        }
        let reports = [
            report(1, "start=5 stop=15 markers=START_RECORD,STOP_RECORD"),
            report(2, "start=22 stop=30 markers=START_RECORD,STOP_RECORD"),
        ];
        let kills = |reports: &[ClipSummary], folder: &str| {
            plan_so_far(&batch, reports, false, Path::new(folder)).map(|plan| plan.kills.len())
        };
        assert_eq!(kills(&reports, "a_b0"), Some(1), "whole");
        assert_eq!(kills(&reports, "a_b1"), Some(0), "short");
        assert_eq!(kills(&[], "a_b1"), Some(1), "not reported yet");
        assert_eq!(kills(&reports, "elsewhere"), None);
        let frozen = plan_so_far(&batch, &reports, true, Path::new("a_b0")).unwrap();
        assert!(frozen.kills.is_empty(), "the game froze in it");
    }

    /// The take a freeze makes longer, known as it begins: a render that
    /// starts before the batch's end gives that one no kill times.
    #[test]
    fn a_freeze_names_the_take_it_leaves_a_still_picture_in() {
        let m = freeze_manifest("obs");
        assert_eq!(frozen_take(&m, recording_clip(2)), Some(Path::new("a_b1")));
        assert_eq!(frozen_take(&m, after_clip(2)), None, "between two clips");
        let hlae = freeze_manifest("frame_sequence");
        assert_eq!(frozen_take(&hlae, recording_clip(2)), None);
    }
}
