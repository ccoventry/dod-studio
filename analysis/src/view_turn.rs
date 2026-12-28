//! How far and how fast the recorder's view turned into a shot (#621): the
//! flick tag on a highlight's card is told from it, with the cutoffs in
//! `studio/src/highlight_tags.js`. A flick is the mouse moving really fast,
//! in one motion, to hit the target (`docs/highlight_finding.md`, "Flicks"),
//! so three numbers are kept: the turn that ended at the shot, the turn over a
//! longer time before it (much more than the first means the view was swinging
//! already), and the fastest moment.
//!
//! Turns are as big as they look: zoomed in, a small angle crosses much of the
//! screen. So a shot fired zoomed has its whole turn scaled by how far it was
//! zoomed in, also the part from before the scope was up: the cutoffs were set
//! on turns measured that way.

use std::collections::VecDeque;

/// The turn into the shot is looked for this long before it, in seconds.
const TURN_WINDOW: f32 = 0.25;
/// And the turn it may be only the end of.
pub(crate) const LONGER_WINDOW: f32 = 0.6;
/// The field of view of an unzoomed game.
const FULL_FOV: f32 = 90.0;
/// Two frames this close say nothing about speed: the client read two packets
/// at once, and a turn over no time would be any speed.
const SAME_MOMENT: f32 = 0.0005;
/// The most frames kept, over twice what a second at the highest frame rates
/// holds: in a copy whose clock stands still (#920) none is ever too old.
pub(crate) const MOST_VIEWS: usize = 4096;

/// How the view turned into a shot, in degrees as seen on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ViewTurn {
    /// The largest angle between where the view pointed at any frame in the
    /// 0.25 s before the shot and where it pointed at the shot.
    pub degrees: f32,
    /// The same over 0.6 s.
    pub degrees_longer: f32,
    /// The fastest it turned from one frame to the next in those 0.25 s, in
    /// degrees a second.
    pub peak: f32,
}

/// Where the view pointed at one frame.
#[derive(Clone, Copy, Debug)]
struct View {
    at: f32,
    /// Pitch and yaw, in degrees.
    angles: [f32; 2],
    /// 90 is unzoomed. 0 when the demo hasn't said.
    fov: f32,
}

/// Where the recorder's view pointed at each recent frame, oldest first.
#[derive(Clone, Debug, Default)]
pub(crate) struct ViewTrack(VecDeque<View>);

impl ViewTrack {
    /// Adds a frame, and forgets those more than `keep` seconds before it.
    pub(crate) fn push(&mut self, at: f32, angles: [f32; 2], fov: f32, keep: f32) {
        // The clock stepped back (a new signon): nothing before says when.
        if self.0.back().is_some_and(|last| at < last.at) {
            self.0.clear();
        }
        self.0.push_back(View { at, angles, fov });
        while self.0.len() > MOST_VIEWS || self.0.front().is_some_and(|first| at - first.at > keep)
        {
            self.0.pop_front();
        }
    }

    /// How the view turned into a shot at `shot`, or `None` when no frame up
    /// to then is kept.
    pub(crate) fn turn_into(&self, shot: f32) -> Option<ViewTurn> {
        let before = |span: f32| {
            self.0
                .iter()
                .filter(move |view| view.at <= shot + SAME_MOMENT && shot - view.at <= span)
        };
        let end = before(f32::INFINITY).next_back()?;
        let largest = |span: f32| {
            before(span)
                .map(|view| angle_between(view.angles, end.angles))
                .fold(0.0, f32::max)
        };
        let peak = before(TURN_WINDOW)
            .zip(before(TURN_WINDOW).skip(1))
            .filter(|(a, b)| b.at - a.at > SAME_MOMENT)
            .map(|(a, b)| angle_between(a.angles, b.angles) / (b.at - a.at))
            .fold(0.0, f32::max);
        let zoom = if end.fov > 0.0 && end.fov < FULL_FOV {
            FULL_FOV / end.fov
        } else {
            1.0
        };
        Some(ViewTurn {
            degrees: tenths(largest(TURN_WINDOW) * zoom),
            degrees_longer: tenths(largest(LONGER_WINDOW) * zoom),
            peak: tenths(peak * zoom),
        })
    }
}

/// To a tenth, which is far finer than the tag's cutoffs.
fn tenths(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

/// The angle between two views, each a pitch and a yaw, in degrees.
fn angle_between(a: [f32; 2], b: [f32; 2]) -> f32 {
    let direction = |[pitch, yaw]: [f32; 2]| {
        let (pitch, yaw) = (f64::from(pitch).to_radians(), f64::from(yaw).to_radians());
        [
            pitch.cos() * yaw.cos(),
            pitch.cos() * yaw.sin(),
            pitch.sin(),
        ]
    };
    let (a, b) = (direction(a), direction(b));
    let dot: f64 = a.iter().zip(b).map(|(a, b)| a * b).sum();
    dot.clamp(-1.0, 1.0).acos().to_degrees() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A track at 100 frames a second from 0 to `until`, its yaw by time.
    fn track(until: f32, fov: f32, yaw: impl Fn(f32) -> f32) -> ViewTrack {
        let mut track = ViewTrack::default();
        for frame in 0..=(until * 100.0).round() as u32 {
            let at = frame as f32 / 100.0;
            track.push(at, [0.0, yaw(at)], fov, 2.0);
        }
        track
    }

    /// Still, then `turn` degrees over the `lasting` seconds up to `end`.
    fn swing(turn: f32, end: f32, lasting: f32) -> impl Fn(f32) -> f32 {
        move |at| ((at - (end - lasting)) / lasting).clamp(0.0, 1.0) * turn
    }

    fn near(got: f32, want: f32) -> bool {
        (got - want).abs() < want * 0.02 + 0.05
    }

    #[test]
    fn angles_between_views() {
        let cases = [
            ([0.0, 0.0], [0.0, 0.0], 0.0),
            ([0.0, 0.0], [0.0, 90.0], 90.0),
            ([10.0, 0.0], [-20.0, 0.0], 30.0),
            // Yaw wraps.
            ([0.0, 170.0], [0.0, -170.0], 20.0),
            // Looking nearly straight down, yaw hardly turns the view.
            ([90.0, 0.0], [90.0, 90.0], 0.0),
        ];
        for (a, b, want) in cases {
            assert!((angle_between(a, b) - want).abs() < 0.01, "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_flick_is_all_turn_and_all_at_the_end() {
        let turn = track(2.0, 90.0, swing(30.0, 2.0, 0.1))
            .turn_into(2.0)
            .unwrap();
        assert!(near(turn.degrees, 30.0), "{turn:?}");
        assert!(near(turn.degrees_longer, 30.0), "{turn:?}");
        assert!(near(turn.peak, 300.0), "{turn:?}");
    }

    #[test]
    fn a_long_swing_shows_in_the_longer_turn() {
        let turn = track(2.0, 90.0, swing(60.0, 2.0, 0.6))
            .turn_into(2.0)
            .unwrap();
        assert!(near(turn.degrees, 25.0), "{turn:?}");
        assert!(near(turn.degrees_longer, 60.0), "{turn:?}");
        assert!(near(turn.peak, 100.0), "{turn:?}");
    }

    #[test]
    fn what_the_view_does_after_the_shot_is_not_in_it() {
        let turn = track(2.0, 90.0, swing(40.0, 2.0, 0.1))
            .turn_into(1.8)
            .unwrap();
        assert_eq!(turn, ViewTurn::default());
        // Nor what it did well before.
        let turn = track(2.0, 90.0, swing(40.0, 1.0, 0.1))
            .turn_into(2.0)
            .unwrap();
        assert_eq!(turn, ViewTurn::default());
    }

    #[test]
    fn through_a_scope_the_same_turn_is_bigger_on_screen() {
        let scoped = track(2.0, 20.0, swing(5.0, 2.0, 0.1))
            .turn_into(2.0)
            .unwrap();
        assert!(near(scoped.degrees, 22.5), "{scoped:?}");
        assert!(near(scoped.degrees_longer, 22.5), "{scoped:?}");
        assert!(near(scoped.peak, 225.0), "{scoped:?}");
        // The demo hasn't said what they saw: as it is.
        let unknown = track(2.0, 0.0, swing(5.0, 2.0, 0.1))
            .turn_into(2.0)
            .unwrap();
        assert!(near(unknown.degrees, 5.0), "{unknown:?}");
    }

    #[test]
    fn the_zoom_is_the_shots_own_for_the_whole_turn() {
        // Scoped in halfway through the turn, 0.05 s before the shot.
        let mut track = ViewTrack::default();
        let yaw = swing(5.0, 2.0, 0.1);
        for frame in 0..=200u16 {
            let at = f32::from(frame) / 100.0;
            let fov = if at < 1.945 { 90.0 } else { 20.0 };
            track.push(at, [0.0, yaw(at)], fov, 2.0);
        }
        let turn = track.turn_into(2.0).unwrap();
        assert!(near(turn.degrees, 22.5), "{turn:?}");
        // A shot before it was scoped is as it is.
        let turn = track.turn_into(1.94).unwrap();
        assert!(near(turn.degrees, 2.0), "{turn:?}");
    }

    #[test]
    fn each_window_holds_its_own_time() {
        // 40 degrees fast at `at`, then 5 slow ones into the shot at 2.0.
        let ending_slow = |at: f32| {
            let (fast, slow) = (swing(40.0, at, 0.1), swing(5.0, 2.0, 0.2));
            track(2.0, 90.0, move |t| fast(t) + slow(t))
                .turn_into(2.0)
                .unwrap()
        };
        // 0.4 s before the shot: only in the longer turn, and not its peak.
        let turn = ending_slow(1.6);
        assert!(near(turn.degrees, 5.0), "{turn:?}");
        assert!(near(turn.degrees_longer, 45.0), "{turn:?}");
        assert!(near(turn.peak, 25.0), "{turn:?}");
        // Before the longer turn too.
        let turn = ending_slow(1.38);
        assert!(near(turn.degrees_longer, 5.0), "{turn:?}");
    }

    #[test]
    fn a_clock_that_stands_still_keeps_no_more_than_the_most() {
        let mut track = ViewTrack::default();
        for _ in 0..MOST_VIEWS + 10 {
            track.push(1.0, [0.0, 0.0], 90.0, 1.0);
        }
        assert_eq!(track.0.len(), MOST_VIEWS);
        assert_eq!(track.turn_into(1.0), Some(ViewTurn::default()));
    }

    #[test]
    fn two_frames_at_one_time_are_no_speed() {
        let mut track = ViewTrack::default();
        for (at, yaw) in [(1.0, 0.0), (1.0, 30.0), (1.1, 30.0)] {
            track.push(at, [0.0, yaw], 90.0, 2.0);
        }
        let turn = track.turn_into(1.1).unwrap();
        assert_eq!((turn.degrees, turn.peak), (30.0, 0.0));
    }

    #[test]
    fn only_what_is_kept_counts() {
        assert!(ViewTrack::default().turn_into(1.0).is_none());
        let mut track = ViewTrack::default();
        track.push(5.0, [0.0, 0.0], 90.0, 1.0);
        track.push(5.5, [0.0, 10.0], 90.0, 1.0);
        track.push(6.2, [0.0, 10.0], 90.0, 1.0);
        assert_eq!(track.0.len(), 2);
        // A clock that steps back starts over, and nothing is before a shot
        // earlier than all of it.
        track.push(1.0, [0.0, 50.0], 90.0, 1.0);
        assert_eq!(track.0.len(), 1);
        assert!(track.turn_into(0.5).is_none());
    }
}
