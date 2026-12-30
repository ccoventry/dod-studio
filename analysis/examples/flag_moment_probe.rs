//! Cap outs and saved last flags over real demos (#1132): does "every flag but
//! this one is theirs" tell a cap out on this map, how long before it do the
//! kills that led into it come, and how far from the flag?
//!
//! The last rows (TAG) are the kills that carry one of the flag tags.
//!
//! Tab separated rows on stdout, the row's kind first. Distances are world
//! units from where the flag's cappers stood; `-` is what the demo doesn't say.
//!
//!     cargo run --release -p analysis --example flag_moment_probe -- demo.dem...
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "dev-only probe run by hand: a panic on bad input is its error report (#1179)"
)]

use analysis::{
    Analysis, AttemptOutcome, BREAK_WINDOW, CancelCause, FlagCapture, KillPosition, Round, Team,
};
use std::path::Path;

/// The time on the `viewdemo` bar. A macro as the time's type is not public.
macro_rules! secs {
    ($t:expr) => {
        ($t).viewdemo_offset.as_secs_f32()
    };
}

/// Kills this long before a cap out are listed.
const LOOK_BACK: f32 = 60.0;
/// A round won this soon after a capture was won by it.
const WIN_AFTER: f32 = 3.0;

fn side(team: &Team) -> char {
    match team {
        Team::Allies | Team::British => 'A',
        Team::Axis => 'X',
        _ => '-',
    }
}

fn dist(a: Option<[f32; 3]>, b: Option<[f32; 3]>) -> Option<f32> {
    let (a, b) = (a?, b?);
    Some(((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt())
}

fn show(v: Option<f32>) -> String {
    v.map_or("-".into(), |v| format!("{v:.0}"))
}

/// The flags `team` does not hold once `capture` is made.
fn left_after(c: &FlagCapture) -> Vec<u8> {
    c.owners_before
        .iter()
        .filter(|(area, owner)| Some(*area) != c.area_index && side(owner) != side(&c.team))
        .map(|(area, _)| *area)
        .collect()
}

fn survey(path: &str) {
    let name = Path::new(path)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let Ok(bytes) = std::fs::read(path) else {
        println!("FAILED\t{name}\tread");
        return;
    };
    let a = match Analysis::try_from_bytes(&bytes) {
        Ok(a) => a,
        Err(_) => {
            println!("FAILED\t{name}\tparse");
            return;
        }
    };
    let s = &a.state;
    let kind = &a.demo_info.demo_type;
    let map = &a.demo_info.map_name;
    let recorder = s
        .players
        .iter()
        .find(|p| {
            matches!(p.connection, analysis::Connection::Connected { client_id }
                if kind != "HLTV" && Some(client_id) == s.pov_player_index)
        })
        .map(|p| p.id.clone());
    let who = |id: Option<&analysis::PlayerGlobalId>| match (id, &recorder) {
        (Some(id), Some(r)) if id == r => "recorder",
        (Some(_), _) => "other",
        _ => "-",
    };
    let (caps, attempts, kills) = (
        &s.objectives.captures,
        &s.objectives.attempts,
        &s.kill_positions,
    );
    println!(
        "DEMO\t{name}\t{kind}\t{map}\tflags {}\tcaptures {}\tattempts {}\tkills {}\tclan {}\tcleared {}",
        s.objectives.flags.len(),
        caps.len(),
        attempts.len(),
        kills.len(),
        s.clan_match_detected,
        kills.iter().filter(|k| k.capture_area.cleared_flag).count(),
    );
    // Where a flag is: the middle of where its cappers stood.
    let spot = |area: u8| -> Option<[f32; 3]> {
        let at: Vec<[f32; 3]> = caps
            .iter()
            .filter(|c| c.area_index == Some(area))
            .filter_map(|c| c.origin)
            .collect();
        (!at.is_empty()).then(|| {
            let mut mid = [0.0; 3];
            for (i, m) in mid.iter_mut().enumerate() {
                let mut v: Vec<f32> = at.iter().map(|o| o[i]).collect();
                v.sort_by(f32::total_cmp);
                *m = v[v.len() / 2];
            }
            mid
        })
    };
    let wins: Vec<(f32, char)> = s
        .rounds
        .iter()
        .filter_map(|r| match r {
            Round::Completed {
                end_time,
                winner_stats: Some((team, _)),
                ..
            } => Some((secs!(end_time), side(team))),
            _ => None,
        })
        .collect();
    for (at, team) in &wins {
        let last = caps.iter().rfind(|c| secs!(&c.time) <= *at + 0.5);
        match last {
            Some(c) => println!(
                "WIN\t{name}\t{map}\t{at:.1}\t{team}\tlast_cap_by {}\tgap {:.2}\tflag {:?}\tnot_held {:?}",
                side(&c.team),
                at - secs!(&c.time),
                c.area_index,
                left_after(c)
            ),
            None => println!("WIN\t{name}\t{map}\t{at:.1}\t{team}\tno_capture"),
        }
    }
    for c in caps {
        let left = left_after(c);
        let at = secs!(&c.time);
        // The last capture before a win; an earlier one near it did not win.
        let won = wins
            .iter()
            .find(|(w, t)| *t == side(&c.team) && *w >= at - 0.5 && *w - at <= WIN_AFTER)
            .filter(|(w, _)| {
                !caps
                    .iter()
                    .any(|o| secs!(&o.time) > at && secs!(&o.time) <= *w)
            });
        if !left.is_empty() && won.is_none() {
            continue;
        }
        let timed = attempts.iter().any(|t| {
            Some(t.area_index) == c.area_index
                && t.outcome == AttemptOutcome::Captured
                && t.ended
                    .as_ref()
                    .is_some_and(|e| e.frame_index == c.time.frame_index)
        });
        println!(
            "CAPOUT\t{name}\t{kind}\t{map}\t{at:.1}\t{}\tflag {:?} {}\tcappers {}\tby {}\tround_won {}\tnot_held {left:?}\ttimed {timed}\tplace {}",
            side(&c.team),
            c.area_index,
            c.flag_name,
            c.cappers().count(),
            who(c.capper.as_ref()),
            won.map_or("no".into(), |(w, _)| format!("{:.2}", w - at)),
            c.origin.is_some(),
        );
        for k in kills.iter().filter(|k| {
            let gap = at - secs!(&k.time);
            (0.0..=LOOK_BACK).contains(&gap)
                && !k.teamkill
                && k.killer_team
                    .as_ref()
                    .is_some_and(|t| side(t) == side(&c.team))
        }) {
            let died = kills.iter().any(|d| {
                d.victim == k.killer && secs!(&d.time) >= secs!(&k.time) && secs!(&d.time) <= at
            });
            println!(
                "LED\t{name}\t{kind}\t{map}\t{at:.1}\tgap {:.2}\tby {}\tcapper {}\tkiller_from_flag {}\tvictim_from_flag {}\tdied_before_cap {died}\tcapped_before_in_life {}",
                at - secs!(&k.time),
                who(k.killer.as_ref()),
                c.cappers().any(|p| Some(p) == k.killer.as_ref()),
                show(dist(k.killer_origin, c.origin)),
                show(dist(k.victim_origin, c.origin)),
                caps.iter()
                    .filter(|o| secs!(&o.time) < at
                        && at - secs!(&o.time) < LOOK_BACK
                        && o.cappers().any(|p| Some(p) == k.killer.as_ref()))
                    .count(),
            );
        }
    }
    // Kills of the team that needs one more flag, by how far from it they fell:
    // most flags are taken by a touch, so no attempt shows there.
    for k in kills.iter().filter(|k| !k.teamkill && k.killer.is_some()) {
        let Some(owners) = owners_at(s, k.time.frame_index) else {
            continue;
        };
        let Some(attackers) = k.victim_team.as_ref().map(side) else {
            continue;
        };
        let missing: Vec<u8> = owners
            .iter()
            .filter(|(_, o)| *o != attackers)
            .map(|(a, _)| *a)
            .collect();
        let [area] = missing[..] else { continue };
        let at = secs!(&k.time);
        let taken = caps
            .iter()
            .find(|c| secs!(&c.time) >= at && c.area_index == Some(area))
            .filter(|c| side(&c.team) == attackers)
            .map(|c| secs!(&c.time) - at);
        println!(
            "HOLD\t{name}\t{kind}\t{map}\t{at:.1}\tflag {area}\tby {}\tvictim_from_flag {}\tkiller_from_flag {}\ttaken_after {}\tcleared {}",
            who(k.killer.as_ref()),
            show(dist(k.victim_origin, spot(area))),
            show(dist(k.killer_origin, spot(area))),
            show(taken),
            k.capture_area.cleared_flag,
        );
    }
    for t in attempts {
        let Some(owners) = owners_at(s, t.started.frame_index) else {
            continue;
        };
        let last = owners
            .iter()
            .all(|(a, o)| *a == t.area_index || *o == side(&t.team));
        let cancelled = t
            .ended
            .as_ref()
            .filter(|_| t.outcome == AttemptOutcome::Cancelled);
        let breaking: Option<&KillPosition> = match (&t.cancel_cause, cancelled) {
            (Some(CancelCause::Break { breaker }), Some(end)) => kills.iter().rfind(|k| {
                k.killer.as_ref() == Some(breaker)
                    && !k.teamkill
                    && k.time.viewdemo_offset <= end.viewdemo_offset
                    && k.time.viewdemo_offset + BREAK_WINDOW >= end.viewdemo_offset
            }),
            _ => None,
        };
        if !last && breaking.is_none() {
            continue;
        }
        let place = spot(t.area_index);
        let end = t.ended.as_ref().map(|t| secs!(t));
        let capped_out = end.and_then(|e| {
            caps.iter()
                .find(|c| {
                    secs!(&c.time) > e && side(&c.team) == side(&t.team) && left_after(c).is_empty()
                })
                .map(|c| secs!(&c.time) - e)
        });
        let reset = end.and_then(|e| {
            wins.iter()
                .find(|(w, _)| *w > e)
                .map(|(w, t)| format!("{:.1} {t}", w - e))
        });
        println!(
            "{}\t{name}\t{kind}\t{map}\t{:.1}\t{}\tflag {}\t{:?}\tlasted {}\t{}\tby {}\tkill_at {}\tgap {}\tvictim_from_flag {}\tkiller_from_flag {}\tcapped_out_after {}\tround_won_after {}",
            if last { "LAST" } else { "BREAK" },
            secs!(&t.started),
            side(&t.team),
            t.area_index,
            t.outcome,
            show(end.map(|e| e - secs!(&t.started))),
            match &t.cancel_cause {
                Some(CancelCause::Break { .. }) => "break",
                Some(CancelCause::Abandoned) => "abandoned",
                Some(CancelCause::Unattributed) => "unattributed",
                None => "-",
            },
            who(breaking.and_then(|k| k.killer.as_ref())),
            breaking.map_or("-".into(), |k| format!("{:.1}", secs!(&k.time))),
            breaking
                .zip(end)
                .map_or("-".into(), |(k, e)| format!("{:.2}", e - secs!(&k.time))),
            show(breaking.and_then(|k| dist(k.victim_origin, place))),
            show(breaking.and_then(|k| dist(k.killer_origin, place))),
            show(capped_out),
            reset.unwrap_or("-".into()),
        );
    }
    for k in kills {
        let tags = k.capture_area.flag_tags();
        if !tags.is_empty() {
            println!(
                "TAG\t{name}\t{kind}\t{map}\t{:.1}\tby {}\t{tags:?}",
                secs!(&k.time),
                who(k.killer.as_ref()),
            );
        }
    }
}

/// Who held what at `frame`. The captures say, as they keep the owners before
/// each: the next capture's list, or what the last one left behind it.
fn owners_at(s: &analysis::AnalyzerState, frame: usize) -> Option<Vec<(u8, char)>> {
    let caps = &s.objectives.captures;
    let sides = |c: &FlagCapture| -> Vec<(u8, char)> {
        c.owners_before.iter().map(|(a, o)| (*a, side(o))).collect()
    };
    caps.iter()
        .find(|c| c.time.frame_index >= frame)
        .filter(|c| !crossed_reset(s, frame, c.time.frame_index))
        .map(sides)
        .or_else(|| {
            let c = caps.iter().rfind(|c| c.time.frame_index < frame)?;
            let mut owners = (!crossed_reset(s, c.time.frame_index, frame)).then(|| sides(c))?;
            for (area, owner) in &mut owners {
                if Some(*area) == c.area_index {
                    *owner = side(&c.team);
                }
            }
            Some(owners)
        })
}

/// Whether a round ended or started between two frames: the owners start over.
fn crossed_reset(s: &analysis::AnalyzerState, from: usize, to: usize) -> bool {
    s.rounds.iter().any(|r| match r {
        Round::Completed {
            start_time,
            end_time,
            ..
        } => {
            (from..to).contains(&start_time.frame_index)
                || (from..to).contains(&end_time.frame_index)
        }
        Round::Active { start_time, .. } => (from..to).contains(&start_time.frame_index),
    })
}

fn main() {
    for path in std::env::args().skip(1) {
        survey(&path);
    }
}
