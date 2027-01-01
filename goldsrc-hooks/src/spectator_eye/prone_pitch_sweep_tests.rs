//! Made-up crawls by the hundred: how fast the camera turns through one at
//! worst, against the crawl's own slope (#1921, #1922). Each crawl has its own
//! length, pitches, message interval and history entries, and an end the
//! look-ahead places up to 0.02 s off, as it does in game. The figures in
//! `docs/goldsrc_spectator_camera.md` are these, printed by
//!
//!     cargo test -p goldsrc-hooks --lib made_up_crawls -- --nocapture

use super::tests::history_of;
use super::*;

const TARGET: i32 = 3;
const FRAME: f64 = 0.006;
/// Real snapshots before the crawl and after it.
const BEFORE: usize = 4;
const AFTER: usize = 8;
const CRAWLS: u64 = 200;
/// How far the look-ahead's end can be from its real one.
const END_OFF: f64 = 0.02;

/// A small xorshift, so every run makes the same crawls.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f64 / (1u64 << 24) as f64
    }

    fn pick(&mut self, from: &[f64]) -> f64 {
        from[(self.unit() * from.len() as f64) as usize]
    }
}

/// What the engine does with a crawl.
#[derive(Clone, Copy)]
struct Setting {
    interp: f64,
    /// How much later than the frame's clock less `interp` it draws.
    draws_off: f64,
}

struct Crawl {
    snapshots: Vec<Snapshot>,
    end: Resume,
    /// Body degrees a second from the last pitch sent before it to the
    /// first after it, on the history's clock.
    slope: f64,
}

/// How the history's clock runs.
#[derive(Clone, Copy, PartialEq)]
enum Clock {
    Rises,
    /// At 100 updates a second, back by up to 0.02 s now and then.
    StepsBack,
}

/// A crawl of `zeroed` snapshots sent as 0.
fn crawl(seed: u64, zeroed: usize, clock: Clock) -> Crawl {
    let mut rng = Rng(seed * 7919 + 13);
    for _ in 0..5 {
        rng.unit();
    }
    let interval = match clock {
        Clock::Rises => rng.pick(&[0.033, 0.033, 0.035, 0.01]),
        Clock::StepsBack => 0.011,
    };
    let from = (rng.unit() * 20.0 - 10.0) as f32;
    let turns = (1.0 + rng.unit() * 6.0) as f32;
    let to = if rng.unit() < 0.5 {
        from - turns
    } else {
        from + turns
    };
    let (start, end) = (BEFORE - 1, BEFORE + zeroed);
    let mut msg_time = 100.0 + rng.unit();
    let mut entry = 0.0;
    let mut x = 0.0;
    let snapshots: Vec<Snapshot> = (0..end + AFTER)
        .map(|i| {
            msg_time += interval;
            // Entries are on a 0.01 s grid, up to 0.03 s early.
            let early = rng.pick(&[0.0, 0.0, 1.0, 2.0]);
            let on_the_grid = ((msg_time * 100.0).floor() - early) / 100.0;
            entry = if clock == Clock::StepsBack || on_the_grid > entry + 0.0015 {
                on_the_grid
            } else {
                entry + 0.01
            };
            let crawls = i > start && i < end;
            if crawls {
                // About 50 units a second.
                x += (50.0 * interval) as f32;
            }
            Snapshot {
                time: entry as f32,
                msg_time: msg_time as f32,
                pitch: match i {
                    _ if crawls => 0.0,
                    i if i <= start => from,
                    _ => to,
                },
                prone: true,
                crawl_body: crawls,
                origin: [x, 0.0],
            }
        })
        .collect();
    let seconds = f64::from(snapshots[end].time) - f64::from(snapshots[start].time);
    let off = (rng.unit() * 2.0 - 1.0) * END_OFF;
    Crawl {
        end: Resume {
            time: f64::from(snapshots[end].msg_time) + off,
            pitch: to,
        },
        slope: f64::from(to - from) / seconds,
        snapshots,
    }
}

/// The fastest frame through a crawl, in times its slope, and the furthest
/// one turned back.
fn fastest(crawl: &Crawl, setting: Setting) -> (f64, f64) {
    let Setting {
        interp, draws_off, ..
    } = setting;
    let all = &crawl.snapshots;
    let mut hold = PronePitch::new();
    let (mut most, mut back) = (0f64, 0f64);
    let mut last: Option<f32> = None;
    let mut time = f64::from(all[0].msg_time);
    while time < f64::from(all[all.len() - 1].msg_time) + interp {
        let newest = all
            .iter()
            .rposition(|s| f64::from(s.msg_time) <= time)
            .unwrap();
        let at = time - interp + draws_off;
        // A snapshot whose animtime did not change gets no entry.
        let mut history = all[..=newest].to_vec();
        history.dedup_by_key(|s| s.time);
        let entry = history[history.len() - 1];
        // From the newest back, the first entry before the draw time and the
        // one pushed after it.
        let before = history.iter().rposition(|s| f64::from(s.time) <= at);
        let after = (before.unwrap_or(0) + 1).min(history.len() - 1);
        let (older, newer) = (history[after.saturating_sub(1)], history[after]);
        let span = f64::from(newer.time) - f64::from(older.time);
        let along = if span > 0.0 {
            ((at - f64::from(older.time)) / span).clamp(0.0, 1.2) as f32
        } else {
            1.0
        };
        let drawn = older.pitch + (newer.pitch - older.pitch) * along;
        let sent_as_zero = entry.crawl_body;
        let frame = Frame {
            time,
            interp,
            target: TARGET,
            newest: Snapshot {
                msg_time: all[newest].msg_time,
                ..entry
            },
            resume: sent_as_zero.then_some(crawl.end),
            drawn,
            drawn_origin: [
                older.origin[0] + (newer.origin[0] - older.origin[0]) * along,
                0.0,
                0.0,
            ],
            history: history_of(&history),
            clock_offset: None,
        };
        let pitch = hold.body_pitch(&frame).unwrap_or(drawn);
        if let Some(last) = last {
            let turned = f64::from(pitch - last) / FRAME / crawl.slope;
            most = most.max(turned);
            back = back.min(turned);
        }
        last = Some(pitch);
        time += FRAME;
    }
    (most, back)
}

/// The fastest frame of each of [`CRAWLS`] crawls, sorted, and the
/// furthest any of them turned back.
fn play(zeroed: usize, clock: Clock, setting: Setting) -> (Vec<f64>, f64) {
    let played: Vec<(f64, f64)> = (1..=CRAWLS)
        .map(|seed| fastest(&crawl(seed, zeroed, clock), setting))
        .collect();
    let mut most: Vec<f64> = played.iter().map(|p| p.0).collect();
    most.sort_by(f64::total_cmp);
    (most, played.iter().map(|p| p.1).fold(0.0, f64::min))
}

/// Wherever the engine draws from the clock less `ex_interp`: its draw time is
/// read off the drawn origin and pitch.
#[test]
fn made_up_crawls_are_turned_through_without_a_jump() {
    println!("ex_interp\tzeroed\tdraws off (s)\tmedian\t95%\tmost\tback");
    for interp in [0.1, 0.05, 0.02] {
        for zeroed in [2, 3, 7, 16, 61] {
            for draws_off in [-0.03, -0.015, -0.007, 0.0, 0.007, 0.015, 0.03] {
                let setting = Setting { interp, draws_off };
                let (most, back) = play(zeroed, Clock::Rises, setting);
                let part = |of: f64| most[((most.len() - 1) as f64 * of) as usize];
                println!(
                    "{interp}\t{zeroed}\t{draws_off}\t{:.2}\t{:.2}\t{:.2}\t{back:.2}",
                    part(0.5),
                    part(0.95),
                    part(1.0)
                );
                // At a short `ex_interp` a crawl of a few snapshots is mostly
                // over before its end has arrived, and the engine off the
                // clock can be past it.
                let allowed = if interp > 0.09 {
                    1.6
                } else if zeroed >= 7 && draws_off.abs() < 0.01 {
                    3.2
                } else {
                    continue;
                };
                assert!(
                    part(1.0) <= allowed && back > -0.3,
                    "ex_interp {interp}, {zeroed} zeroed, {draws_off} off: {} and {back}",
                    part(1.0)
                );
            }
        }
    }
}

/// At 100 updates a second the history's clock steps back: the crawl goes on
/// along its line, where it started over and jumped to the pitch the crawl
/// ends on.
#[test]
fn a_history_clock_that_steps_back_keeps_a_crawl_on_its_line() {
    println!("zeroed\tdraws off (s)\tmedian\tmost\tback");
    for zeroed in [7, 16, 61] {
        for draws_off in [-0.02, 0.0, 0.02] {
            let setting = Setting {
                interp: 0.1,
                draws_off,
            };
            let (most, back) = play(zeroed, Clock::StepsBack, setting);
            let (median, most) = (most[most.len() / 2], most[most.len() - 1]);
            println!("{zeroed}\t{draws_off}\t{median:.2}\t{most:.2}\t{back:.2}");
            // The end's own entry can be the one that steps back.
            assert!(
                median <= 1.3 && most <= 8.0 && back > -0.1,
                "{zeroed} zeroed, {draws_off} off: {median}, {most} and {back}"
            );
        }
    }
}

/// The camera comes onto a player (a switch, a seek) who lies still, and who
/// then goes prone on the spot from a crouch: sent as 0 with an origin that
/// doesn't move, so nothing drawn has said when the engine draws.
#[test]
fn going_prone_after_the_camera_came_onto_a_still_player_has_no_jump() {
    const SNAPSHOTS: usize = 60;
    for (interval, interp) in [(0.033, 0.1), (0.033, 0.05), (0.01, 0.1)] {
        let (start, end) = (30, 50);
        let snapshots: Vec<Snapshot> = (0..SNAPSHOTS)
            .map(|i| {
                let zeroed = (start..end).contains(&i);
                let time = (100.0 + i as f64 * interval) as f32;
                Snapshot {
                    time,
                    msg_time: time,
                    pitch: match i {
                        _ if zeroed => 0.0,
                        i if i < start => -4.0,
                        _ => 3.0,
                    },
                    prone: i >= start,
                    crawl_body: zeroed,
                    origin: [0.0; 2],
                }
            })
            .collect();
        let crawl = Crawl {
            end: Resume {
                time: f64::from(snapshots[end].msg_time),
                pitch: 3.0,
            },
            slope: 7.0 / ((end - start + 1) as f64 * interval),
            // What the engine has of a player just come into view.
            snapshots: snapshots[10..].to_vec(),
        };
        let setting = Setting {
            interp,
            draws_off: 0.0,
        };
        let (most, back) = fastest(&crawl, setting);
        assert!(
            most <= 1.2 && back > -0.01,
            "{interval} s apart, ex_interp {interp}: {most} and {back}"
        );
    }
}
