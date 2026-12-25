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
//! The text is `v1/<kill>/<kill>/...`, each kill `<seconds>,<hs or
//! nothing>,<weapon or nothing>`, in time order: `v1/4.510,hs,K98/9.200,,MP40`.
//! `vegas/[DoD Studio] Kill Markers.cs` reads it, so a change of shape gets a
//! new version prefix.
//!
//! A take whose video may not hold its kills where the plan says gets none:
//! no marker is better than one in the wrong place.

use std::fmt::Write;
use std::path::Path;

use super::take_plan::{KILL_MARGIN_SECS, TakePlan, length_mismatch};
use super::take_settings::CaptureSettings;

/// The metadata key a render writes its kill times under, beside
/// `clip_id::METADATA_KEY`.
pub const METADATA_KEY: &str = "dodstudio_kills";

/// What every text starts with, so a later format can be told apart.
const VERSION: &str = "v1";

/// How a headshot is written.
const HEADSHOT: &str = "hs";

/// The engine's own speed setting. A take recorded while it wasn't 1 runs at
/// another rate than the plan counts, for as long as it was set.
const SPEED_CVAR: &str = "sys_timescale";

/// Why a take's video gets no kill times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoKillTimes {
    /// The take's file holds no kills with their times: captured before they
    /// were saved, or in OBS mode by a batch that couldn't hold the game for
    /// OBS's start (`builder::planned_kills::drop_unplaceable`).
    NotSaved,
    /// The video is not as long as its plan, so the kills aren't where the
    /// plan puts them.
    LengthOff,
    /// Every kill falls outside the video.
    NoneInVideo,
    /// The take's own commands changed the game's speed ([`SPEED_CVAR`]).
    SpeedChanged,
}

/// The kill times of the video made from the take in `take_folder`, whose
/// frames are read at `fps`, or why it gets none. Reads the take's
/// `dodstudio_take.json` and counts its frames where that is cheap (an OBS
/// video's length isn't checked).
pub fn for_take(take_folder: &Path, fps: u32) -> Result<String, NoKillTimes> {
    let meta = super::take_meta::read_for_take(take_folder).ok_or(NoKillTimes::NotSaved)?;
    if meta.settings.as_ref().is_some_and(changes_speed) {
        return Err(NoKillTimes::SpeedChanged);
    }
    let plan = meta.plan.ok_or(NoKillTimes::NotSaved)?;
    let frames = super::scanner::take_frame_count(take_folder);
    text(&plan, frames.map(|n| (n as u64, f64::from(fps))))
}

/// The text for a video of `plan`, holding `frames` at a rate (both `None`
/// when they aren't known: its length is then taken as planned).
fn text(plan: &TakePlan, frames: Option<(u64, f64)>) -> Result<String, NoKillTimes> {
    if plan.kills.is_empty() {
        return Err(NoKillTimes::NotSaved);
    }
    if frames.is_some_and(|(count, fps)| length_mismatch(plan, fps, count).is_some()) {
        return Err(NoKillTimes::LengthOff);
    }
    let video_secs = match frames {
        Some((count, fps)) if fps > 0.0 => count as f64 / fps,
        _ => plan.video_length_secs(),
    };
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
    let mut out = VERSION.to_string();
    for (at, headshot, weapon) in kills {
        let headshot = if headshot { HEADSHOT } else { "" };
        // Writing to a String never fails.
        let _ = write!(out, "/{at:.3},{headshot},{weapon}");
    }
    Ok(out)
}

/// How many kills a text made here holds.
pub fn count(text: &str) -> usize {
    text.split('/').count().saturating_sub(1)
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

/// Whether the take's Initial or Scheduled Commands set [`SPEED_CVAR`] to
/// anything but 1.
fn changes_speed(settings: &CaptureSettings) -> bool {
    settings
        .lines
        .iter()
        .chain(settings.commands.iter().map(|c| &c.command))
        .flat_map(|line| line.split(';'))
        .any(|command| {
            let mut words = command.split_whitespace();
            words
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(SPEED_CVAR))
                && words
                    .next()
                    .is_some_and(|value| value.trim_matches('"').parse::<f32>() != Ok(1.0))
        })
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
            lead_secs: 0.0,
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
        assert_eq!(text, "v1/4.510,hs,K98/9.200,,MP40");
        assert_eq!(count(&text), 2);
    }

    #[test]
    fn a_kill_with_no_weapon_leaves_it_empty_and_separators_in_a_name_go() {
        let p = plan(5.0, vec![kill(1.0, false, " "), kill(2.0, false, "a/b,c")]);
        assert_eq!(text(&p, None).unwrap(), "v1/1.000,,/2.000,,a b c");
    }

    #[test]
    fn sped_up_gaps_and_obs_lead_in_move_the_kills_with_the_video() {
        let mut p = plan(28.0, vec![kill(5.0, false, ""), kill(23.0, false, "")]);
        p.sped_up = vec![SpedUp {
            from_secs: 7.0,
            to_secs: 19.0,
            speed: 4.0,
        }];
        p.lead_secs = 1.0;
        assert_eq!(text(&p, None).unwrap(), "v1/6.000,,/15.000,,");
    }

    #[test]
    fn a_video_off_its_planned_length_gets_none() {
        let p = plan(10.0, vec![kill(2.0, false, "K98")]);
        assert!(text(&p, Some((3000, 300.0))).is_ok());
        assert_eq!(text(&p, Some((1500, 300.0))), Err(NoKillTimes::LengthOff));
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
        assert_eq!(
            text(&p, Some((1000, 100.0))).unwrap(),
            "v1/0.000,,/10.000,,"
        );
        let outside = plan(10.0, vec![kill(30.0, false, "")]);
        assert_eq!(text(&outside, None), Err(NoKillTimes::NoneInVideo));
    }

    #[test]
    fn a_take_without_saved_kills_gets_none() {
        let dir = Scratch::new("kill_times_none");
        assert_eq!(for_take(dir.path(), 300), Err(NoKillTimes::NotSaved));
        let mut meta = SessionMeta::new("s", 300);
        meta.plan = Some(TakePlan {
            kill_offsets_secs: vec![2.0],
            ..plan(10.0, Vec::new())
        });
        take_meta::write(dir.path(), &meta).unwrap();
        assert_eq!(for_take(dir.path(), 300), Err(NoKillTimes::NotSaved));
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
            ("sys_timescale 1", Ok("v1/2.000,hs,K98".to_string())),
            (
                "cl_bob 0; SYS_TIMESCALE \"0.5\"",
                Err(NoKillTimes::SpeedChanged),
            ),
        ] {
            meta.settings = Some(with_line(line));
            take_meta::write(dir.path(), &meta).unwrap();
            assert_eq!(for_take(dir.path(), 300), expected, "{line}");
        }
    }
}
