//! What a take was planned to hold, and whether the take on disk matches
//! (#1084).
//!
//! A batch plans each recording block: the demo frames recording starts and
//! stops on, and the kills inside them. Those become seconds on the
//! `viewdemo` clock (`patch::viewdemo_clock`), the clock the hook DLL runs a
//! Seek Between Clips batch on, so the plan is the window it records (a
//! patched demo plays the same frames on the demo's own clock, which keeps
//! pace with it). Not the scanner's `frame_times`: they stop at the end of
//! the demo's loading segment, a few dozen frames, so they never reach a
//! clip. The video's frame rate turns the span into a frame count: HLAE
//! writes one frame per `1 / mirv_movie_fps` seconds of demo time. The plan
//! is written beside the take (`take_meta`), so the checks can hold the
//! video to it long after the batch is gone:
//!
//! - **Length**: a video well short of or past its planned frame count is a
//!   capture problem (frames lost, or recording started or stopped at the
//!   wrong moment). The tolerance is [`SHORT_SHARE`] / [`SHORT_MIN_SECONDS`],
//!   the same slack #1105's partial-take check allows: the recording starts
//!   and stops on the frame after its command and the demo's clock is read
//!   at the demo's own frame rate, so a few frames either way are normal, and
//!   a take that is wrong is wrong by seconds.
//! - **Kills in the clip**: each kill's place in the video is its demo time
//!   minus the recording's start, less what any sped-up stretch before it
//!   saves (#831), plus the lead-in the video holds ahead of that start. One
//!   outside the video is a bad seek or a wrong recording window.
//!
//! An OBS take's video starts before the recording window: OBS starts on the
//! clip's `AUDIO_SYNC`, at the sound flush a second ahead of the record start,
//! so a slow start can't miss the clip's first frame (#1109). The plan carries
//! that lead-in (`lead_secs`, #2357) and the checks count it as video.
//!
//! A take captured before the plan was recorded, or whose demo's kills have
//! no `viewdemo` times (a scan older than them), has none, and is reported as
//! unknown, never as a problem.

use crate::hlcr::take_length::{SHORT_MIN_SECONDS, SHORT_SHARE};

/// How far outside the video a kill may fall before it counts as outside:
/// demo times are rounded to the demo's frames (10 ms at 100 fps) and
/// recording starts a frame after its command, so a tenth of a second keeps
/// that rounding from being a warning while a real miss is far more.
pub const KILL_MARGIN_SECS: f64 = 0.1;

/// How many frames late a sped-up stretch starts and ends, on average
/// ([`TakePlan::as_recorded_at`]).
const LATE_FRAMES: f64 = 1.5;

/// What one recording block was planned to hold.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TakePlan {
    /// The recording's planned length in seconds of demo time.
    pub length_secs: f64,
    /// Where each of the block's kills falls in the recording, in seconds of
    /// demo time from its first frame (negative: before it starts).
    pub kill_offsets_secs: Vec<f64>,
    /// The stretches recorded sped up (#831's fast-forwarded gaps between
    /// kills). The video holds each at its speed, so it is shorter than
    /// `length_secs` and a kill after one sits earlier in it; the checks go
    /// through [`TakePlan::video_secs`]. Empty for a take recorded at real
    /// time, and in every plan written before #831.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sped_up: Vec<SpedUp>,
    /// Seconds of demo time the video holds before the recording's first
    /// frame: OBS mode's lead-in from the clip's `AUDIO_SYNC` (#2357), set
    /// for every OBS plan, `Some(0.0)` when the sound flush was clamped to
    /// the record start at the demo's first frame. `None` for HLAE and AGR,
    /// which start on `START_RECORD` and hold none, and in every plan written
    /// before it; an older OBS take gets the one its capture used when it is
    /// checked ([`with_old_obs_lead`]), which a recorded `Some(0.0)` must not
    /// get. Not written when `None`, so such a plan keeps its old file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_secs: Option<f64>,
    /// The block's kills with what each was, for the kill times a render
    /// carries (`kill_times`, part of #2067): once each, two kills of one
    /// bullet included, where `kill_offsets_secs` holds one entry per frame
    /// of a merged block. Empty in every plan written before it, and when the
    /// video's start isn't known well enough to place them
    /// (`builder::planned_kills::drop_unplaceable`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kills: Vec<PlannedKill>,
}

/// One kill of a take.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlannedKill {
    /// Seconds of demo time from the recording's first frame, as in
    /// `kill_offsets_secs`; [`TakePlan::video_secs`] places it in the video.
    pub at_secs: f64,
    /// The demo says it was a headshot (`analysis::Headshot::Yes`): false
    /// when it wasn't and when the demo can't tell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub headshot: bool,
    /// The weapon as the highlight names it; empty when it names none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub weapon: String,
}

/// One stretch of a recording played faster than real time.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpedUp {
    /// Where it starts and ends, in seconds of demo time from the
    /// recording's first frame.
    pub from_secs: f64,
    pub to_secs: f64,
    /// How many times real time it plays at.
    pub speed: f64,
}

impl TakePlan {
    /// Where `demo_secs` (demo time from the recording's first frame) falls
    /// in the video: after the lead-in, less the time each sped-up stretch
    /// before it saves. A stretch with a speed that isn't above 1 saves
    /// nothing.
    pub fn video_secs(&self, demo_secs: f64) -> f64 {
        let saved: f64 = self
            .sped_up
            .iter()
            .filter(|s| s.speed.is_finite() && s.speed > 1.0)
            .map(|s| {
                let played = (demo_secs.min(s.to_secs) - s.from_secs.max(0.0)).max(0.0);
                played * (1.0 - 1.0 / s.speed)
            })
            .sum();
        self.lead_secs.unwrap_or(0.0) + demo_secs - saved
    }

    /// This plan as HLAE records it at `fps`: each end of a sped-up stretch
    /// comes about a frame and a half late. Its command runs on the first
    /// frame past its time (half a frame, on average) and changes the speed
    /// from the frame after. The last frames of a stretch at 4x are four
    /// frames of demo time each, so every stretch takes a little more off the
    /// video: 0.06 s at 4x and 60 fps (measured: 0.05 s over 13 of them).
    ///
    /// An OBS plan (one with a lead-in) stays as it is. The game's own frame
    /// rate decides it there, which no file says; measured with OBS at 60 fps,
    /// kills after three stretches at 4x were right on one game build and up
    /// to 0.1 s early on the other.
    pub fn as_recorded_at(&self, fps: f64) -> Self {
        let mut plan = self.clone();
        if fps.is_finite() && fps > 0.0 && self.lead_secs.is_none() {
            let late = LATE_FRAMES / fps;
            for stretch in &mut plan.sped_up {
                stretch.from_secs += late;
                stretch.to_secs += late * stretch.speed;
            }
        }
        plan
    }

    /// The video's planned length in seconds, its lead-in included.
    pub fn video_length_secs(&self) -> f64 {
        self.video_secs(self.length_secs)
    }
}

/// The longest lead-in OBS mode records ahead of a take's first frame: its
/// `AUDIO_SYNC` lands this far ahead of the record start, or the whole
/// pre-roll's length ahead when that is shorter (the builder's
/// `SOUND_FLUSH_LEAD_SECONDS`, which a builder test holds this to).
pub const OBS_LEAD_SECS: f64 = 1.0;

/// `plan` as the length and kill checks read it, for a take its saved
/// settings say was captured in `mode` (`CaptureMode::to_str_id`) with
/// `pre_roll_secs` of pre-roll. OBS mode has started every take's recording
/// on its `AUDIO_SYNC` since before plans were saved, but a plan written
/// before #2357 has no lead-in recorded (`None`), so its good take reads
/// about a second long: such a plan gets the lead its capture used, the
/// pre-roll up to [`OBS_LEAD_SECS`]. A plan with a lead of its own, `Some(0.0)`
/// included (a new take clamped at the demo's start, which holds none), and
/// every other mode's, is unchanged. An old take whose `AUDIO_SYNC` was
/// clamped at the demo's start holds less lead than that, so its video may
/// still be a little off the plan; a take really cut short is still well
/// short of it.
pub fn with_old_obs_lead(mut plan: TakePlan, mode: &str, pre_roll_secs: f64) -> TakePlan {
    if mode == crate::patch::CaptureMode::Obs.to_str_id()
        && plan.lead_secs.is_none()
        && pre_roll_secs.is_finite()
        && pre_roll_secs > 0.0
    {
        plan.lead_secs = Some(pre_roll_secs.min(OBS_LEAD_SECS));
    }
    plan
}

/// The plan for a block that records frames `start_frame` to `stop_frame`,
/// with kills on `kill_frames`, where `seconds` places a frame on the clock
/// the recording runs on. `None` when the window is empty: nothing to plan.
pub fn plan_for_block(
    seconds: impl Fn(i32) -> f64,
    start_frame: i32,
    stop_frame: i32,
    kill_frames: &[i32],
) -> Option<TakePlan> {
    if start_frame < 0 || stop_frame <= start_frame {
        return None;
    }
    let start = seconds(start_frame);
    let stop = seconds(stop_frame);
    if !(start.is_finite() && stop.is_finite()) || stop <= start {
        return None;
    }
    let kill_offsets_secs = kill_frames
        .iter()
        .map(|&frame| seconds(frame) - start)
        .filter(|at| at.is_finite())
        .collect();
    Some(TakePlan {
        length_secs: stop - start,
        kill_offsets_secs,
        sped_up: Vec::new(),
        lead_secs: None,
        kills: Vec::new(),
    })
}

/// A video whose frame count differs from the plan's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LengthMismatch {
    pub planned_frames: u64,
    pub actual_frames: u64,
}

/// The planned frame count for `plan` at `fps`.
pub fn planned_frames(plan: &TakePlan, fps: f64) -> u64 {
    (plan.video_length_secs() * fps).round().max(0.0) as u64
}

/// Whether `actual_frames` is noticeably short of or past the plan at `fps`.
/// `None` when it is within tolerance, or `fps` isn't a positive rate.
pub fn length_mismatch(plan: &TakePlan, fps: f64, actual_frames: u64) -> Option<LengthMismatch> {
    if !(fps.is_finite() && fps > 0.0) {
        return None;
    }
    let planned = planned_frames(plan, fps);
    let slack_secs = (plan.video_length_secs() * SHORT_SHARE).max(SHORT_MIN_SECONDS);
    let off_secs = (actual_frames as f64 - planned as f64).abs() / fps;
    (off_secs > slack_secs).then_some(LengthMismatch {
        planned_frames: planned,
        actual_frames,
    })
}

/// The kills that fall outside a video `video_secs` long, as their offsets
/// from its start in the video, in plan order.
pub fn kills_outside(plan: &TakePlan, video_secs: f64) -> Vec<f64> {
    plan.kill_offsets_secs
        .iter()
        .map(|&at| plan.video_secs(at))
        .filter(|&at| at < -KILL_MARGIN_SECS || at > video_secs + KILL_MARGIN_SECS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clock at 100 fps: frame `i` is at `i / 100` seconds.
    fn clock(frame: i32) -> f64 {
        f64::from(frame) / 100.0
    }

    fn plan(length_secs: f64, kills: &[f64]) -> TakePlan {
        TakePlan {
            length_secs,
            kill_offsets_secs: kills.to_vec(),
            sped_up: Vec::new(),
            lead_secs: None,
            kills: Vec::new(),
        }
    }

    /// A 28 s plan with kills at 5 s and 23 s and the gap between them, 7 s
    /// to 19 s, at 4x: 12 s of it play in 3 s, so the video is 19 s.
    fn ramped() -> TakePlan {
        TakePlan {
            sped_up: vec![SpedUp {
                from_secs: 7.0,
                to_secs: 19.0,
                speed: 4.0,
            }],
            ..plan(28.0, &[5.0, 23.0])
        }
    }

    #[test]
    fn a_plan_is_the_recording_window_and_each_kill_in_it() {
        let p = plan_for_block(clock, 1000, 2900, &[1500, 2000]).unwrap();
        assert!((p.length_secs - 19.0).abs() < 1e-9);
        assert!((p.kill_offsets_secs[0] - 5.0).abs() < 1e-9);
        assert!((p.kill_offsets_secs[1] - 10.0).abs() < 1e-9);
    }

    #[test]
    fn an_empty_or_backwards_window_has_no_plan() {
        assert_eq!(plan_for_block(clock, 1000, 1000, &[]), None);
        assert_eq!(plan_for_block(clock, 2000, 1000, &[]), None);
        assert_eq!(plan_for_block(clock, -3, 1000, &[]), None);
    }

    #[test]
    fn a_clock_that_cannot_place_a_frame_gives_no_plan_or_leaves_the_kill_out() {
        let broken = |frame: i32| if frame > 2500 { f64::NAN } else { clock(frame) };
        assert_eq!(plan_for_block(broken, 1000, 2900, &[1500]), None);
        let p = plan_for_block(broken, 1000, 2400, &[1500, 2600]).unwrap();
        assert_eq!(p.kill_offsets_secs.len(), 1);
    }

    #[test]
    fn the_planned_frame_count_is_the_length_at_the_capture_rate() {
        assert_eq!(planned_frames(&plan(19.0, &[]), 300.0), 5700);
    }

    #[test]
    fn a_take_a_few_frames_off_its_plan_is_fine() {
        let p = plan(19.0, &[]);
        assert_eq!(length_mismatch(&p, 300.0, 5700), None);
        assert_eq!(length_mismatch(&p, 300.0, 5700 + 6), None);
        assert_eq!(length_mismatch(&p, 300.0, 5700 - 6), None);
    }

    #[test]
    fn a_take_within_a_tenth_of_its_length_is_fine() {
        // 19 s plans 5700 frames; 1.9 s (a tenth) is 570 frames of slack.
        assert_eq!(length_mismatch(&plan(19.0, &[]), 300.0, 5700 - 560), None);
    }

    #[test]
    fn a_take_much_shorter_than_planned_is_a_mismatch() {
        let m = length_mismatch(&plan(19.0, &[]), 300.0, 1500).unwrap();
        assert_eq!((m.planned_frames, m.actual_frames), (5700, 1500));
    }

    #[test]
    fn a_take_much_longer_than_planned_is_a_mismatch() {
        let m = length_mismatch(&plan(19.0, &[]), 300.0, 9000).unwrap();
        assert_eq!((m.planned_frames, m.actual_frames), (5700, 9000));
    }

    #[test]
    fn a_short_clip_gets_at_least_half_a_second_of_slack() {
        let p = plan(2.0, &[]);
        assert_eq!(length_mismatch(&p, 300.0, 600 + 140), None);
        assert!(length_mismatch(&p, 300.0, 600 + 160).is_some());
    }

    #[test]
    fn no_capture_rate_means_no_length_verdict() {
        assert_eq!(length_mismatch(&plan(19.0, &[]), 0.0, 10), None);
        assert_eq!(length_mismatch(&plan(19.0, &[]), f64::NAN, 10), None);
    }

    #[test]
    fn kills_inside_the_video_are_not_outside() {
        assert!(kills_outside(&plan(19.0, &[2.0, 10.0, 17.0]), 19.0).is_empty());
    }

    #[test]
    fn a_kill_past_the_end_of_the_video_is_outside() {
        let p = plan(19.0, &[5.0, 12.0]);
        assert_eq!(kills_outside(&p, 8.0), vec![12.0]);
    }

    #[test]
    fn a_kill_before_the_video_starts_is_outside() {
        let p = plan(19.0, &[-2.5, 5.0]);
        assert_eq!(kills_outside(&p, 19.0), vec![-2.5]);
    }

    #[test]
    fn a_kill_a_hair_off_either_end_is_inside_the_margin() {
        let p = plan(19.0, &[-0.05, 19.05]);
        assert!(kills_outside(&p, 19.0).is_empty());
    }

    #[test]
    fn a_sped_up_stretch_shortens_the_video_by_what_it_saves() {
        let p = ramped();
        assert!((p.video_length_secs() - 19.0).abs() < 1e-9);
        assert_eq!(planned_frames(&p, 60.0), 1140);
    }

    #[test]
    fn a_time_before_inside_or_after_a_sped_up_stretch_maps_into_the_video() {
        let p = ramped();
        assert!((p.video_secs(5.0) - 5.0).abs() < 1e-9);
        assert!((p.video_secs(11.0) - 8.0).abs() < 1e-9);
        assert!((p.video_secs(23.0) - 14.0).abs() < 1e-9);
    }

    #[test]
    fn a_take_as_long_as_its_sped_up_plan_is_fine_and_one_at_real_time_is_not() {
        let p = ramped();
        assert_eq!(length_mismatch(&p, 60.0, 1140), None);
        // The gap recorded at real time: 28 s against 19.
        assert!(length_mismatch(&p, 60.0, 28 * 60).is_some());
    }

    /// Without it a kill after three gaps is 0.15 s too late, and a good take
    /// with five reads as too short.
    #[test]
    fn a_stretch_ends_late_as_recorded_which_shortens_the_video_more() {
        let off_by = |gaps: usize, speed: f64, fps: f64| {
            let mut p = plan(110.0, &[]);
            p.sped_up = [10.0, 30.0, 50.0, 70.0, 85.0][..gaps]
                .iter()
                .map(|&from_secs| SpedUp {
                    from_secs,
                    to_secs: from_secs + 12.0,
                    speed,
                })
                .collect();
            p.video_length_secs() - p.as_recorded_at(fps).video_length_secs()
        };
        for (gaps, speed, fps, expected) in [
            (0, 4.0, 60.0, 0.0),
            (1, 4.0, 60.0, 0.056),
            (5, 4.0, 60.0, 0.281),
            (5, 4.0, 120.0, 0.141),
            (1, 16.0, 60.0, 0.352),
        ] {
            let off = off_by(gaps, speed, fps);
            assert!((off - expected).abs() < 0.001, "{gaps} at {speed}x: {off}");
        }
        let mut obs = ramped();
        obs.lead_secs = Some(1.0);
        assert_eq!(obs.as_recorded_at(60.0), obs);
    }

    #[test]
    fn a_kill_after_a_sped_up_stretch_is_inside_the_shorter_video() {
        assert!(kills_outside(&ramped(), 19.0).is_empty());
        assert_eq!(kills_outside(&ramped(), 10.0), vec![14.0]);
    }

    #[test]
    fn a_speed_of_one_or_less_saves_nothing() {
        let mut p = ramped();
        p.sped_up[0].speed = 1.0;
        assert!((p.video_length_secs() - 28.0).abs() < 1e-9);
        p.sped_up[0].speed = f64::NAN;
        assert!((p.video_length_secs() - 28.0).abs() < 1e-9);
    }

    #[test]
    fn a_plan_written_before_sped_up_stretches_reads_as_real_time() {
        let p: TakePlan =
            serde_json::from_str(r#"{"length_secs":19.0,"kill_offsets_secs":[5.0]}"#).unwrap();
        assert_eq!(p, plan(19.0, &[5.0]));
    }

    #[test]
    fn a_sped_up_plan_round_trips_through_json() {
        let text = serde_json::to_string(&ramped()).unwrap();
        assert_eq!(serde_json::from_str::<TakePlan>(&text).unwrap(), ramped());
    }

    /// #2357: a 10 s OBS plan whose video starts on `AUDIO_SYNC`, a second
    /// before the recording's first frame, with kills at 2 s and 8 s.
    fn obs_led_in() -> TakePlan {
        TakePlan {
            lead_secs: Some(1.0),
            ..plan(10.0, &[2.0, 8.0])
        }
    }

    #[test]
    fn an_obs_take_holding_its_lead_in_is_its_planned_length() {
        let p = obs_led_in();
        assert!((p.video_length_secs() - 11.0).abs() < 1e-9);
        assert_eq!(planned_frames(&p, 120.0), 1320);
        assert_eq!(length_mismatch(&p, 120.0, 1320), None);
        assert_eq!(length_mismatch(&p, 120.0, 1322), None);
    }

    #[test]
    fn an_obs_take_cut_short_is_still_flagged() {
        let m = length_mismatch(&obs_led_in(), 120.0, 900).unwrap();
        assert_eq!((m.planned_frames, m.actual_frames), (1320, 900));
    }

    #[test]
    fn the_lead_in_moves_each_kill_later_in_the_video() {
        let p = obs_led_in();
        assert!((p.video_secs(2.0) - 3.0).abs() < 1e-9);
        assert!((p.video_secs(8.0) - 9.0).abs() < 1e-9);
        assert!(kills_outside(&p, 11.0).is_empty());
        // A video that stopped at the plan's 8.5 s mark of demo time (9.5 s
        // of video) holds both kills; one stopped at 8.5 s of video doesn't.
        assert!(kills_outside(&p, 9.5).is_empty());
        assert_eq!(kills_outside(&p, 8.5), vec![9.0]);
    }

    #[test]
    fn a_lead_in_and_a_sped_up_stretch_add_up() {
        let p = TakePlan {
            lead_secs: Some(1.0),
            ..ramped()
        };
        assert!((p.video_length_secs() - 20.0).abs() < 1e-9);
        assert!((p.video_secs(23.0) - 15.0).abs() < 1e-9);
    }

    #[test]
    fn a_plan_written_before_lead_ins_has_none_and_one_without_writes_none() {
        let p: TakePlan =
            serde_json::from_str(r#"{"length_secs":10.0,"kill_offsets_secs":[2.0]}"#).unwrap();
        assert_eq!(p.lead_secs, None);
        let text = serde_json::to_string(&plan(10.0, &[2.0])).unwrap();
        assert!(!text.contains("lead_secs"), "{text}");
        let text = serde_json::to_string(&obs_led_in()).unwrap();
        assert_eq!(
            serde_json::from_str::<TakePlan>(&text).unwrap(),
            obs_led_in()
        );
        // A recorded lead of zero is written, so it reads back as one.
        let zero = TakePlan {
            lead_secs: Some(0.0),
            ..plan(10.0, &[2.0])
        };
        let text = serde_json::to_string(&zero).unwrap();
        assert!(text.contains("\"lead_secs\":0.0"), "{text}");
        assert_eq!(serde_json::from_str::<TakePlan>(&text).unwrap(), zero);
    }

    #[test]
    fn an_old_obs_plan_gets_the_lead_in_its_pre_roll_gave() {
        let p = with_old_obs_lead(plan(10.0, &[2.0, 8.0]), "obs", 4.0);
        assert_eq!(p, obs_led_in());
        let p = with_old_obs_lead(plan(10.0, &[]), "obs", 0.5);
        assert!((p.lead_secs.unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(
            with_old_obs_lead(plan(10.0, &[]), "obs", 0.0).lead_secs,
            None
        );
        assert_eq!(
            with_old_obs_lead(plan(10.0, &[]), "obs", f64::NAN).lead_secs,
            None
        );
    }

    #[test]
    fn a_plan_with_its_own_lead_or_of_another_mode_is_unchanged() {
        let own = TakePlan {
            lead_secs: Some(0.4),
            ..plan(10.0, &[])
        };
        assert_eq!(with_old_obs_lead(own.clone(), "obs", 4.0), own);
        // A new take clamped at the demo's start records a lead of none.
        let none = TakePlan {
            lead_secs: Some(0.0),
            ..plan(10.0, &[])
        };
        assert_eq!(with_old_obs_lead(none.clone(), "obs", 4.0), none);
        for mode in ["frame_sequence", "direct_to_video", "agr", ""] {
            assert_eq!(
                with_old_obs_lead(plan(10.0, &[2.0]), mode, 4.0),
                plan(10.0, &[2.0])
            );
        }
    }

    #[test]
    fn a_plan_round_trips_through_json() {
        let p = plan(19.0, &[5.0]);
        let text = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<TakePlan>(&text).unwrap(), p);
    }
}
