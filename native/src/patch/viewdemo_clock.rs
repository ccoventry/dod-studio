//! A demo's ticks placed on the `viewdemo` clock: the server time each kill's
//! `viewdemo_times` entry is in, which the hook DLL runs a batch on
//! (`runtime_batch`, #434) and so the clock a Seek Between Clips take is
//! recorded on.
//!
//! The scanner's `frame_times` only reach the end of a demo's loading
//! segment (a few dozen frames), so for a clip's ticks this is the only clock
//! that says how many seconds lie between them: a tick is placed by the
//! nearest kill of the same demo, that kill's `viewdemo` time plus the
//! playback time between the two frames (the demo's average frame rate where
//! `frame_times` don't reach), and never past the demo's end: its last
//! seconds may be recorded at another rate than its average, which would
//! place a clip's stop where the demo has none left. A clip's own ticks are
//! placed by the kills it records alone (`Clock::of_clip`), so its lead-in and
//! trail are as long as asked whatever other kills are near. The take plan
//! (#1084) reads its seconds here too, so a plan says what the batch actually
//! scheduled.

use std::path::Path;

use crate::patch::types::CaptureStreak;

/// One kill whose frame and `viewdemo` time are both known.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    tick: i32,
    viewdemo: f64,
    /// Playback seconds from the kill to the demo's end, infinite when the
    /// scan doesn't say.
    to_end: f64,
}

/// How many of the nearest kills place a tick (see `Clock::seconds`).
const NEAREST_ANCHORS: usize = 7;
/// How far, in playback seconds, a kill may be from the tick to count.
const NEAR_SECONDS: f64 = 30.0;

/// Places ticks of one demo on the `viewdemo` clock.
pub(crate) struct Clock<'a> {
    /// Never empty, sorted by tick.
    anchors: Vec<Anchor>,
    frame_times: &'a [f32],
    fps: f64,
}

impl<'a> Clock<'a> {
    /// The clock for one clip's ticks: `kill_frames`, the kills it records,
    /// place them, and no other kill does. A neighbour's kill, at the demo's
    /// average rate, would put the clip's lead-in or trail seconds off
    /// where frames come faster or slower than that. The whole demo's clock
    /// when none of these kills has a `viewdemo` time.
    pub(crate) fn of_clip(&self, kill_frames: &[i32]) -> Clock<'a> {
        let own = |a: &&Anchor| kill_frames.contains(&a.tick);
        let mut anchors: Vec<Anchor> = self.anchors.iter().filter(own).copied().collect();
        if anchors.is_empty() {
            anchors.clone_from(&self.anchors);
        }
        Clock {
            anchors,
            frame_times: self.frame_times,
            fps: self.fps,
        }
    }

    fn playback(&self, tick: i32) -> Option<f64> {
        usize::try_from(tick)
            .ok()
            .and_then(|t| self.frame_times.get(t))
            .map(|&t| f64::from(t))
    }

    /// Where `tick` falls on the `viewdemo` clock, in seconds.
    pub(crate) fn seconds(&self, tick: i32) -> f64 {
        // With frame times, the demo clock is playback time plus an offset,
        // and each kill gives one reading of it. One kill's reading is off by
        // up to a network frame (the kill's server time is its packet's), so
        // the median of the nearest few is used.
        if let Some(at) = self.playback(tick) {
            let mut near: Vec<(i64, f64)> = self
                .anchors
                .iter()
                .filter_map(|a| {
                    let played = self.playback(a.tick)?;
                    // Only kills close by: the offset can step at a pause.
                    ((played - at).abs() <= NEAR_SECONDS).then(|| {
                        let distance = (i64::from(a.tick) - i64::from(tick)).abs();
                        (distance, a.viewdemo - played)
                    })
                })
                .collect();
            if !near.is_empty() {
                near.sort_by_key(|&(distance, _)| distance);
                near.truncate(NEAREST_ANCHORS);
                let mut offsets: Vec<f64> = near.iter().map(|&(_, o)| o).collect();
                offsets.sort_by(f64::total_cmp);
                return (at + offsets[offsets.len() / 2]).max(0.0);
            }
        }
        self.seconds_by_nearest_kill(tick).max(0.0)
    }

    /// `tick` placed by the nearest kill, for one the frame times don't reach.
    ///
    /// Two kills whose frames came faster than the demo's average are closer
    /// on the clock than their frames say, so past the midpoint the later
    /// kill would place a tick before ones the earlier kill placed. Neither
    /// side goes past the midpoint in time, which keeps ticks in order.
    fn seconds_by_nearest_kill(&self, tick: i32) -> f64 {
        let ticks_to = |a: &Anchor| (i64::from(a.tick) - i64::from(tick)).abs();
        let placed_by = |a: &Anchor| {
            a.viewdemo
                + match (self.playback(tick), self.playback(a.tick)) {
                    (Some(at), Some(kill)) => at - kill,
                    _ => (f64::from(tick - a.tick) / self.fps).min(a.to_end),
                }
        };
        let (before, after) = self
            .anchors
            .split_at(self.anchors.partition_point(|a| a.tick <= tick));
        match (before.last(), after.first()) {
            (Some(earlier), Some(later)) => {
                let nearer_earlier = ticks_to(earlier) <= ticks_to(later);
                let at = placed_by(if nearer_earlier { earlier } else { later });
                let midpoint = (earlier.viewdemo + later.viewdemo) / 2.0;
                if later.viewdemo < earlier.viewdemo {
                    // The clock started again between the two (a map change),
                    // so there is no midpoint to keep to.
                    at
                } else if nearer_earlier {
                    at.min(midpoint)
                } else {
                    at.max(midpoint)
                }
            }
            (Some(only), None) | (None, Some(only)) => placed_by(only),
            // `clock_for` makes no clock without a kill.
            (None, None) => 0.0,
        }
    }
}

/// Playback seconds from a kill of `streak` at `kill_secs` to the demo's end:
/// `demo_fps` is the demo's frames over its length, so the two give the
/// length back.
fn seconds_to_end(streak: &CaptureStreak, kill_secs: f32) -> f64 {
    let length = f64::from(streak.total_demo_frames) / f64::from(streak.demo_fps);
    let left = length - f64::from(kill_secs);
    if left.is_finite() && left >= 0.0 {
        left
    } else {
        f64::INFINITY
    }
}

/// The clock of `demo`, from the kills of its highlights in `streaks`.
/// `Err` when none of them has a `viewdemo` time (a scan older than them).
pub(crate) fn clock_for<'a>(demo: &str, streaks: &'a [CaptureStreak]) -> Result<Clock<'a>, String> {
    let mine: Vec<&CaptureStreak> = streaks.iter().filter(|s| s.source_demo == demo).collect();
    let mut anchors: Vec<Anchor> = mine
        .iter()
        .flat_map(|s| {
            s.kills
                .iter()
                .zip(&s.viewdemo_times)
                .filter(|(_, vd)| vd.is_finite() && **vd > 0.0)
                .map(|(kill, vd)| Anchor {
                    tick: kill.0,
                    viewdemo: f64::from(*vd),
                    to_end: seconds_to_end(s, kill.1),
                })
        })
        .collect();
    if anchors.is_empty() {
        return Err(crate::messages::viewdemo_clock::no_demo_player_times(
            Path::new(demo).display(),
        ));
    }
    anchors.sort_by_key(|a| a.tick);
    let frame_times = mine
        .iter()
        .map(|s| s.frame_times.as_slice())
        .max_by_key(|f| f.len())
        .unwrap_or(&[]);
    let fps = mine
        .iter()
        .map(|s| s.demo_fps)
        .find(|&f| f > 0.0)
        .unwrap_or(30.0);
    Ok(Clock {
        anchors,
        frame_times,
        fps: f64::from(fps),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last 16 s of `ci_fixture.dem` hold more frames a second than the
    /// demo's average, which put its last tick 0.4 s past its end: a clip's
    /// stop there never ran, and its take read as shorter than planned.
    #[test]
    fn a_demos_last_tick_is_placed_at_its_end_not_past_it() {
        for name in ["ci_fixture.dem", "dodstudio_benchmark_anzio.dem"] {
            let demo = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../test-fixtures")
                .join(name);
            let ((_, streaks, ..), analysis) =
                crate::patch::scanner::scan_demo_for_highlights_with_analysis(&demo).unwrap();
            let clock = clock_for(&demo.to_string_lossy(), &streaks).unwrap();
            let end = analysis.state.current_time.viewdemo_offset.as_secs_f64();
            let last = clock.seconds(streaks[0].total_demo_frames);
            assert!((last - end).abs() < 0.1, "{name}: {last} of {end}");
        }
    }

    /// Kills at these `(tick, viewdemo seconds)`, at 100 ticks a second of
    /// the demo's average and no frame times, as in a real scan.
    fn clock(kills: &[(i32, f64)]) -> Clock<'static> {
        Clock {
            anchors: kills
                .iter()
                .map(|&(tick, viewdemo)| Anchor {
                    tick,
                    viewdemo,
                    to_end: f64::INFINITY,
                })
                .collect(),
            frame_times: &[],
            fps: 100.0,
        }
    }

    #[test]
    fn a_later_tick_never_gets_an_earlier_time() {
        // 10 s of frames in 8 s, then 10 s of frames in 25 s.
        let clock = clock(&[(1000, 50.0), (2000, 58.0), (3000, 83.0)]);
        let times: Vec<f64> = (900..3100).map(|tick| clock.seconds(tick)).collect();
        assert!(times.is_sorted(), "{times:?}");
    }

    #[test]
    fn a_tick_is_timed_from_its_nearest_kill() {
        let clock = clock(&[(1000, 50.0), (2000, 58.0)]);
        assert_eq!(clock.seconds(900), 49.0);
        assert_eq!(clock.seconds(1300), 53.0);
        assert_eq!(clock.seconds(1700), 55.0);
        assert_eq!(clock.seconds(2100), 59.0);
    }

    #[test]
    fn a_clips_clock_goes_by_the_kills_it_records() {
        let clock = clock(&[(1000, 50.0), (2000, 58.0), (3000, 83.0)]);
        assert_eq!(clock.of_clip(&[2000]).seconds(1400), 52.0);
        // Kills with no times of their own go by the demo's others.
        assert_eq!(clock.of_clip(&[2500]).seconds(1400), clock.seconds(1400));
    }

    #[test]
    fn kills_either_side_of_a_map_change_place_their_own_ticks() {
        let clock = clock(&[(1000, 900.0), (2000, 20.0)]);
        assert_eq!(clock.seconds(1400), 904.0);
        assert_eq!(clock.seconds(1600), 16.0);
    }
}
