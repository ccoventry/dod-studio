//! The kill times a rendered video carries, for the VEGAS script that marks
//! each kill on the timeline (part of #2067).
//!
//! A take's plan says where each kill falls in its video
//! (`TakePlan::video_secs`: fast-forwarded gaps and OBS's lead-in counted), so
//! a render writes that beside its clip tag (#1442): one text under
//! [`METADATA_KEY`], inside a MOV or MP4. A file that can't hold it (an AVI,
//! an MKV, an OBS video nothing re-encoded) has it in Studio's app data
//! instead (`kill_list`).
//!
//! The text is `v1/<length>/<kill>/<kill>/...`: the video's length in seconds
//! (empty when it isn't known), so a reader can tell a file another program
//! cut, then each kill as `<seconds>,<hs or nothing>,<weapon or nothing>`, in
//! time order: `v1/12.400/4.510,hs,K98/9.200,,MP40`. The VEGAS script that
//! places the markers reads it, so a change of shape gets a new version prefix.
//!
//! A take whose video may not hold its kills where the plan says gets none:
//! no marker is better than one in the wrong place.

use std::fmt::Write;
use std::path::Path;

use super::take_plan::{KILL_MARGIN_SECS, TakePlan};
use super::take_settings::CaptureSettings;
use crate::capture_engine::clip_verdict::SHORT_TOLERANCE_SECS;
use crate::game_config::cfg_scan::commands_in;
use crate::game_config::console_line::name_and_value;
use crate::obs::take_state::{self, LEAD_IN, LEAD_SLACK, ObsTakeState};

/// The metadata key a render writes its kill times under, beside
/// `clip_id::METADATA_KEY`.
pub const METADATA_KEY: &str = "dodstudio_kills";

/// What every text starts with, so a later format can be told apart.
const VERSION: &str = "v1";

/// How a headshot is written.
const HEADSHOT: &str = "hs";

/// The engine's own speed setting and the demo player's. A take recorded
/// while one wasn't 1 runs at another rate than the plan counts, for as long
/// as it was set.
const SPEED_SETTINGS: &[&str] = &["sys_timescale", "dem_speed"];

/// FFmpeg options that cut, delay or retime a video. A Custom render with one
/// of them no longer has its kills where the take has them.
const RETIMING_OPTIONS: &[&str] = &[
    "-ss",
    "-sseof",
    "-t",
    "-to",
    "-itsoffset",
    "-itsscale",
    "-output_ts_offset",
    "-frames",
    "-vframes",
    "-fs",
];
/// The options whose value is a chain of filters.
const FILTER_OPTIONS: &[&str] = &[
    "-vf",
    "-filter",
    "-filter_complex",
    "-lavfi",
    "-bsf",
    "-vbsf",
];
/// The filters in one that do the same.
const RETIMING_FILTERS: &[&str] = &[
    "setpts",
    "setts",
    "trim",
    "tpad",
    "minterpolate",
    "framestep",
    "select",
    "loop",
    "reverse",
    "concat",
    "mpdecimate",
    "decimate",
    "tinterlace",
    "telecine",
    "zoompan",
];

/// Why a take's video gets no kill times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoKillTimes {
    /// The take's file holds no kills with their times: captured before they
    /// were saved, called short at the batch's end, or in OBS mode by a batch
    /// that couldn't hold the game for OBS's start
    /// (`builder::planned_kills::drop_unplaceable`).
    NotSaved,
    /// The video is not as long as its plan, so the kills aren't where the
    /// plan puts them.
    LengthOff,
    /// OBS's start left the video with more or less ahead of the clip than
    /// planned (`ObsTakeState::lead_ms`).
    LeadOff,
    /// The game froze while OBS recorded the take, which adds the freeze to
    /// the video: the kills after it come that much later than planned, and
    /// the take doesn't say where in it the freeze was
    /// (`ObsTakeState::frozen_ms`).
    GameFroze,
    /// Every kill falls outside the video.
    NoneInVideo,
    /// The take's own commands changed the game's speed ([`SPEED_SETTINGS`]).
    SpeedChanged,
    /// The Custom codec's arguments cut or retime the video.
    Retimed,
}

/// The kill times of a video rendered from the take in `take_folder` with
/// `custom_args` (a Custom codec's, else `None`), or why it gets none;
/// otherwise as [`for_take`].
pub fn for_render(
    take_folder: &Path,
    fps: u32,
    custom_args: Option<&str>,
) -> Result<String, NoKillTimes> {
    if custom_args.is_some_and(retimes) {
        return Err(NoKillTimes::Retimed);
    }
    for_take(take_folder, Some(fps))
}

/// The kill times of the video the take in `take_folder` is, or why it gets
/// none. `fps` is the rate its frames are read at, `None` when only the video
/// itself says. Reads the take's `dodstudio_take.json` and counts its frames
/// where that is cheap (an OBS video's length isn't checked).
pub fn for_take(take_folder: &Path, fps: Option<u32>) -> Result<String, NoKillTimes> {
    let meta = super::take_meta::read_for_take(take_folder).ok_or(NoKillTimes::NotSaved)?;
    if meta.settings.as_ref().is_some_and(changes_speed) {
        return Err(NoKillTimes::SpeedChanged);
    }
    let plan = meta.plan.ok_or(NoKillTimes::NotSaved)?;
    let obs_state = take_state::read_for_take(take_folder);
    if lead_is_off(&plan, obs_state.as_ref()) {
        return Err(NoKillTimes::LeadOff);
    }
    if obs_state.is_some_and(|state| state.frozen_ms.is_some()) {
        return Err(NoKillTimes::GameFroze);
    }
    let recorded = super::scanner::take_frame_count(take_folder)
        .zip(fps.filter(|&fps| fps > 0).map(f64::from));
    match recorded {
        Some((frames, fps)) => text(&plan.as_recorded_at(fps), Some(frames as f64 / fps)),
        None => text(&plan, None),
    }
}

/// Whether the lead-in OBS recorded isn't the one a take is planned with. A
/// clip near its demo's start is planned with a short one, or a lead of zero.
/// The session keeps none for about a second ([`LEAD_IN`]), so none is a
/// second here; a plan without a lead-in isn't OBS's.
fn lead_is_off(plan: &TakePlan, state: Option<&ObsTakeState>) -> bool {
    if state.is_some_and(|s| s.started_late_ms.is_some()) {
        return true;
    }
    let recorded_secs = match state.and_then(|s| s.lead_ms) {
        Some(ms) => ms as f64 / 1000.0,
        None if plan.lead_secs.is_some() => LEAD_IN.as_secs_f64(),
        None => return false,
    };
    (plan.lead_secs.unwrap_or(0.0) - recorded_secs).abs() > LEAD_SLACK.as_secs_f64()
}

/// The text for a video of `plan` that is `recorded_secs` long, `None` when
/// nobody counted: its length is then taken as planned, and left out.
///
/// The length has to match far closer than the take checks ask
/// (`length_mismatch`, a tenth of the clip): a take that began a second late
/// is a second short, and every kill in it a second off. Takes come within a
/// frame of their plan ([`SHORT_TOLERANCE_SECS`]).
fn text(plan: &TakePlan, recorded_secs: Option<f64>) -> Result<String, NoKillTimes> {
    if plan.kills.is_empty() {
        return Err(NoKillTimes::NotSaved);
    }
    let planned_secs = plan.video_length_secs();
    let video_secs = recorded_secs.unwrap_or(planned_secs);
    if (planned_secs - video_secs).abs() > SHORT_TOLERANCE_SECS {
        return Err(NoKillTimes::LengthOff);
    }
    if !video_secs.is_finite() || video_secs <= 0.0 {
        return Err(NoKillTimes::NoneInVideo);
    }
    let mut kills: Vec<(f64, bool, String)> = plan
        .kills
        .iter()
        .map(|k| (plan.video_secs(k.at_secs), k.headshot, field(&k.weapon)))
        .filter(|(at, ..)| (-KILL_MARGIN_SECS..=video_secs + KILL_MARGIN_SECS).contains(at))
        .map(|(at, headshot, weapon)| (at.clamp(0.0, video_secs), headshot, weapon))
        .collect();
    if kills.is_empty() {
        return Err(NoKillTimes::NoneInVideo);
    }
    kills.sort_by(|a, b| a.0.total_cmp(&b.0));
    let length = recorded_secs.map_or_else(String::new, |secs| format!("{secs:.3}"));
    let mut out = format!("{VERSION}/{length}");
    for (at, headshot, weapon) in kills {
        let headshot = if headshot { HEADSHOT } else { "" };
        // Writing to a String never fails.
        let _ = write!(out, "/{at:.3},{headshot},{weapon}");
    }
    Ok(out)
}

/// How many kills a text made here holds.
pub fn count(text: &str) -> usize {
    text.split('/').count().saturating_sub(2)
}

/// A weapon's name with the text's own separators and any control character
/// made a space; empty for a kill whose weapon isn't known.
fn field(weapon: &str) -> String {
    if weapon.trim().is_empty() {
        return String::new();
    }
    analysis::weapon_label(weapon)
        .chars()
        .map(|c| {
            if c == '/' || c == ',' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Whether the take's Initial or Scheduled Commands change one of
/// [`SPEED_SETTINGS`]: any command that names one, an alias's body included,
/// but a plain `sys_timescale 1`. A config they `exec` isn't read.
fn changes_speed(settings: &CaptureSettings) -> bool {
    settings
        .lines
        .iter()
        .chain(settings.commands.iter().map(|c| &c.command))
        .flat_map(|line| commands_in(line))
        .filter(|command| {
            let command = command.to_ascii_lowercase();
            SPEED_SETTINGS.iter().any(|name| command.contains(name))
        })
        .any(|command| !sets_normal_speed(&command))
}

/// Whether `command` sets one of [`SPEED_SETTINGS`] to 1, its words quoted or
/// not.
fn sets_normal_speed(command: &str) -> bool {
    name_and_value(command).is_some_and(|(name, value)| {
        let names_one = SPEED_SETTINGS.iter().any(|s| name.eq_ignore_ascii_case(s));
        names_one && value.parse::<f32>() == Ok(1.0)
    })
}

/// Whether a Custom codec's arguments cut or retime the video: one of
/// [`RETIMING_OPTIONS`], or one of [`RETIMING_FILTERS`] in a filter chain.
fn retimes(custom_args: &str) -> bool {
    // An option can name its stream: `-frames:v`.
    let is_one_of =
        |word: &str, options: &[&str]| options.contains(&word.split(':').next().unwrap_or(word));
    let words: Vec<&str> = custom_args.split_whitespace().collect();
    words.iter().any(|word| is_one_of(word, RETIMING_OPTIONS))
        || words
            .windows(2)
            .filter(|pair| is_one_of(pair[0], FILTER_OPTIONS))
            .any(|pair| names_retiming_filter(pair[1]))
}

/// Whether a filter chain (`[in]setpts@slow=2*PTS,scale=640:-1`) has one of
/// [`RETIMING_FILTERS`].
fn names_retiming_filter(chain: &str) -> bool {
    chain
        .split([',', ';', '[', ']'])
        .map(|filter| filter.trim_matches(['"', '\'']))
        .filter_map(|filter| filter.split(['=', '@']).next())
        .any(|name| RETIMING_FILTERS.contains(&name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlcr::take_meta::{self, SessionMeta};
    use crate::hlcr::take_plan::{PlannedKill, SpedUp};
    use crate::test_support::Scratch;

    fn kill(at_secs: f64, headshot: bool, weapon: &str) -> PlannedKill {
        PlannedKill {
            at_secs,
            headshot,
            weapon: weapon.to_string(),
        }
    }

    fn plan(length_secs: f64, kills: Vec<PlannedKill>) -> TakePlan {
        TakePlan {
            length_secs,
            kill_offsets_secs: kills.iter().map(|k| k.at_secs).collect(),
            sped_up: Vec::new(),
            lead_secs: None,
            kills,
        }
    }

    #[test]
    fn each_kill_is_its_time_headshot_and_weapon_in_time_order() {
        let p = plan(
            12.0,
            vec![kill(9.2, false, "MP40"), kill(4.51, true, "Weapon::K98")],
        );
        let text = text(&p, None).unwrap();
        assert_eq!(text, "v1//4.510,hs,K98/9.200,,MP40");
        assert_eq!(count(&text), 2);
    }

    #[test]
    fn a_kill_with_no_weapon_leaves_it_empty_and_separators_in_a_name_go() {
        let p = plan(5.0, vec![kill(1.0, false, " "), kill(2.0, false, "a/b,c")]);
        assert_eq!(text(&p, None).unwrap(), "v1//1.000,,/2.000,,a b c");
    }

    #[test]
    fn sped_up_gaps_and_obs_lead_in_move_the_kills_with_the_video() {
        let mut p = plan(28.0, vec![kill(5.0, false, ""), kill(23.0, false, "")]);
        p.sped_up = vec![SpedUp {
            from_secs: 7.0,
            to_secs: 19.0,
            speed: 4.0,
        }];
        p.lead_secs = Some(1.0);
        assert_eq!(text(&p, None).unwrap(), "v1//6.000,,/15.000,,");
    }

    #[test]
    fn a_video_off_its_planned_length_gets_none() {
        let p = plan(10.0, vec![kill(2.0, false, "K98")]);
        for whole in [9.8, 10.0, 10.2] {
            assert_eq!(
                text(&p, Some(whole)).unwrap(),
                format!("v1/{whole:.3}/2.000,,K98")
            );
        }
        for off in [5.0, 9.7, 10.3] {
            assert_eq!(text(&p, Some(off)), Err(NoKillTimes::LengthOff), "{off}");
        }
        // A tenth of a long clip is far too much for a marker.
        let long = plan(19.0, vec![kill(2.0, false, "K98")]);
        assert_eq!(text(&long, Some(17.2)), Err(NoKillTimes::LengthOff));
    }

    #[test]
    fn a_plan_with_no_length_gets_none() {
        for secs in [-0.05, 0.0, f64::NAN, f64::INFINITY] {
            let p = plan(secs, vec![kill(0.0, false, "")]);
            assert_eq!(text(&p, None), Err(NoKillTimes::NoneInVideo), "{secs}");
        }
    }

    #[test]
    fn a_take_whose_lead_in_is_not_the_planned_one_gets_none() {
        let recorded = |lead_ms| ObsTakeState {
            lead_ms,
            ..ObsTakeState::default()
        };
        let mut p = plan(10.0, vec![kill(2.0, false, "")]);
        p.lead_secs = Some(1.0);
        for off in [0, 600, 1500, 21_000] {
            assert!(lead_is_off(&p, Some(&recorded(Some(off)))), "{off} ms");
        }
        assert!(!lead_is_off(&p, Some(&recorded(Some(1200)))));
        assert!(!lead_is_off(&p, Some(&recorded(None))));
        assert!(!lead_is_off(&p, None), "an ordinary take keeps no state");
        p.lead_secs = Some(0.4);
        assert!(
            !lead_is_off(&p, Some(&recorded(Some(400)))),
            "planned short"
        );
        assert!(lead_is_off(&p, None), "planned short, and got a second");
        p.lead_secs = Some(0.2);
        let late = ObsTakeState {
            started_late_ms: Some(80),
            ..ObsTakeState::default()
        };
        assert!(lead_is_off(&p, Some(&late)), "a late start always");
        p.lead_secs = Some(0.0);
        assert!(!lead_is_off(&p, Some(&recorded(Some(30)))), "planned none");
        assert!(lead_is_off(&p, None), "planned none, and got a second");
        p.lead_secs = None;
        assert!(!lead_is_off(&p, None), "not an OBS take");
    }

    #[test]
    fn a_custom_render_that_cuts_or_retimes_the_video_gets_none() {
        for args in [
            "-ss 2 -c:v ffv1",
            "-vf setpts=2*PTS -c:v ffv1",
            "-frames:v 100",
            "-t 3",
            "-vf scale=1280:-1,tpad=start_duration=1",
            "-filter:v \"[in]setpts@slow=2*PTS\"",
            "-c:v libx264 -bsf:v setts=ts=TS*2",
            "-output_ts_offset 2",
            "-vf zoompan=d=2",
        ] {
            assert!(retimes(args), "{args}");
        }
        for args in [
            "-c:v ffv1 -level 3",
            "-c:v libx265 -tag:v hvc1 -crf 12",
            "-flags +loop -c:v libx264",
            "-vf lut3d=D:/luts/trim_select.cube,format=yuv422p",
            "",
        ] {
            assert!(!retimes(args), "{args}");
        }
        let dir = Scratch::new("kill_times_custom");
        assert_eq!(
            for_render(dir.path(), 300, Some("-ss 2")),
            Err(NoKillTimes::Retimed)
        );
    }

    #[test]
    fn a_kill_outside_the_video_is_left_out_and_one_on_its_edge_is_moved_in() {
        let p = plan(
            10.0,
            vec![
                kill(-3.0, false, ""),
                kill(-0.05, false, ""),
                kill(10.05, false, ""),
                kill(12.0, false, ""),
            ],
        );
        assert_eq!(text(&p, Some(10.0)).unwrap(), "v1/10.000/0.000,,/10.000,,");
        let outside = plan(10.0, vec![kill(30.0, false, "")]);
        assert_eq!(text(&outside, None), Err(NoKillTimes::NoneInVideo));
    }

    /// 99 frames at 10 fps with an 8 s gap at 2x: planned as 10 s with the kill
    /// at 8 s, recorded 0.075 s shorter with the kill as much earlier.
    #[test]
    fn a_counted_takes_kills_are_where_its_gaps_were_recorded() {
        let dir = Scratch::new("kill_times_gap");
        let mut meta = SessionMeta::new("s", 10);
        let mut planned = plan(14.0, vec![kill(12.0, false, "K98")]);
        planned.sped_up = vec![SpedUp {
            from_secs: 2.0,
            to_secs: 10.0,
            speed: 2.0,
        }];
        meta.plan = Some(planned);
        take_meta::write(dir.path(), &meta).unwrap();
        let stream = dir.path().join("all");
        std::fs::create_dir(&stream).unwrap();
        for i in 0..99 {
            std::fs::write(stream.join(format!("{i:05}.bmp")), "").unwrap();
        }
        assert_eq!(
            for_take(dir.path(), Some(10)).unwrap(),
            "v1/9.900/7.925,,K98"
        );
    }

    #[test]
    fn a_take_without_saved_kills_gets_none() {
        let dir = Scratch::new("kill_times_none");
        assert_eq!(for_take(dir.path(), Some(300)), Err(NoKillTimes::NotSaved));
        let mut meta = SessionMeta::new("s", 300);
        meta.plan = Some(TakePlan {
            kill_offsets_secs: vec![2.0],
            ..plan(10.0, Vec::new())
        });
        take_meta::write(dir.path(), &meta).unwrap();
        assert_eq!(for_take(dir.path(), Some(300)), Err(NoKillTimes::NotSaved));
    }

    #[test]
    fn a_take_whose_commands_change_the_games_speed_gets_none() {
        let dir = Scratch::new("kill_times_speed");
        let mut meta = SessionMeta::new("s", 300);
        meta.plan = Some(plan(10.0, vec![kill(2.0, true, "K98")]));
        let with_line = |line: &str| CaptureSettings {
            lines: vec![line.to_string()],
            ..CaptureSettings::default()
        };
        for (line, expected) in [
            (
                "sys_timescale 1; \"sys_timescale\" \"1.0\"; dem_speed 1",
                Ok("v1//2.000,hs,K98".to_string()),
            ),
            (
                "cl_bob 0; SYS_TIMESCALE \"0.5\"",
                Err(NoKillTimes::SpeedChanged),
            ),
            (
                "alias slowmo \"sys_timescale 0.5; cl_bob 0\"",
                Err(NoKillTimes::SpeedChanged),
            ),
            (
                "alias slow \"dem_speed 0.5\"",
                Err(NoKillTimes::SpeedChanged),
            ),
            ("\"sys_timescale\" \"0.5\"", Err(NoKillTimes::SpeedChanged)),
        ] {
            meta.settings = Some(with_line(line));
            take_meta::write(dir.path(), &meta).unwrap();
            assert_eq!(for_take(dir.path(), Some(300)), expected, "{line}");
        }
    }
}
