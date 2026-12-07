//! The in-eye camera's pitch while the watched player crawls prone
//! (issue #1892).
//!
//! ## What the two views do
//!
//! The game's in-eye camera looks along the watched player's replicated body
//! angles, pitch times -3 (`V_GetInEyePos`, `client.dll+0x50d06`..`+0x50d2d`
//! reads `cl_entity_t::angles`). While a player moves prone (crawling, or
//! creeping during `get_down`) the server sends his body's pitch as exactly
//! 0, and his model's pitch blend as neutral (`blending[1]` 127), so the body
//! lies flat; the moment he stops it sends his real pitch again. So the
//! in-eye camera swings level each time he starts to crawl and back to where
//! he looks each time he stops, while his own view keeps looking where he
//! points it. Yaw is not affected: DoD sways the player's own view angles
//! side to side while he crawls (the client's `cl_viewangles` carry it), the
//! body's yaw follows them to within 0.35 degrees, and the camera sways as
//! his own view does.
//!
//! Surveyed with `analysis/examples/prone_crawl_probe.rs` on POV demos, whose
//! recorder's own entity carries the same body angles an HLTV demo gets: see
//! `docs/goldsrc_spectator_camera.md` (#1892) for the numbers.
//!
//! ## What this does
//!
//! The real pitch while he crawls is in no snapshot. With the demo read
//! ahead (`crate::lookahead`, #1154) the camera turns, on the clock, from
//! the last pitch the server sent before he set off to the first one it
//! sends when he stops; a pause mid-crawl that sends one starts the next
//! stretch from it. Without the look-ahead (the first second or so of a
//! demo, a file it can't read, a stop more than [`RESUME_AHEAD_SECONDS`]
//! away) it holds the last pitch sent. Against the players' own views, the
//! turn is the closest of the ways tried, and the hold second; both beat the
//! game's level camera (the numbers are in the doc named above). A snapshot
//! counts as "sent as 0" when he is prone in it and its pitch is exactly
//! 0.0 (a 16-bit angle: a real pitch reads exactly 0 only when it is level
//! to within 0.006 degrees, and then filling it in changes nothing anyone
//! could see).
//!
//! The engine interpolates the body's angles between snapshots, so the
//! camera can't simply be given the filled-in pitch: on the frames between a real
//! snapshot and a zeroed one the drawn pitch is part way between. This keeps
//! the snapshots the camera saw, each with the pitch sent and the pitch to
//! show, interpolates both at the time the engine draws (the frame's clock
//! less `ex_interp`) and moves the drawn pitch by the difference. Where no
//! zeroed snapshot is involved the two are the same and the drawn pitch is
//! left exactly as the engine made it, so a misjudged draw time can only
//! shift when a fill-in starts and ends, never move the camera otherwise.

/// Snapshots kept: well over the interpolation time at any update rate.
const KEPT: usize = 16;
/// How far ahead the look-ahead is asked for the end of a crawl. The
/// crawls surveyed lasted up to 5 s.
pub(crate) const RESUME_AHEAD_SECONDS: f32 = 8.0;

/// The snapshot that will end a run of zeroed pitch, from the look-ahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Resume {
    /// When it will arrive, on the `msg_time` clock.
    pub time: f64,
    /// The body pitch it sends, 0..360 as decoded.
    pub pitch: f32,
}

/// One snapshot of the watched player, as `curstate` has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    /// `curstate.msg_time`.
    pub msg_time: f32,
    /// `curstate.angles[PITCH]`: the body's pitch, a third of the view's
    /// with the sign flipped, 0..360 as decoded.
    pub pitch: f32,
    /// Whether he is prone in it (`spectator_eye::is_prone`).
    pub prone: bool,
}

/// What the hold needs from one frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// `ref_params_s::time`, the clock the engine interpolates on.
    pub time: f64,
    /// How far behind `time` the engine draws: `ex_interp`.
    pub interp: f64,
    /// The watched player's entity index.
    pub target: i32,
    /// His newest snapshot.
    pub newest: Snapshot,
    /// When the look-ahead says the newest snapshot's run of zeroed pitch
    /// ends, if it is one and the look-ahead knows.
    pub resume: Option<Resume>,
    /// His body's pitch as the engine drew it this frame
    /// (`cl_entity_t::angles[PITCH]`).
    pub drawn: f32,
}

#[derive(Clone, Copy, Debug)]
struct Kept {
    time: f64,
    /// The pitch the server sent, -180..180.
    sent: f32,
    /// The pitch the camera should take from it: `sent`, or the filled-in
    /// pitch for a snapshot sent as 0.
    shown: f32,
}

/// A slot of [`PronePitch::kept`] not in use yet.
const UNUSED: Kept = Kept {
    time: 0.0,
    sent: 0.0,
    shown: 0.0,
};

/// The filled-in pitch and the snapshots it is worked out from.
#[derive(Debug)]
pub(crate) struct PronePitch {
    target: i32,
    /// Oldest first; the first `count` are in use.
    kept: [Kept; KEPT],
    count: usize,
    /// The newest pitch the server sent that was not a crawl's 0, and when.
    held: Option<(f64, f32)>,
}

impl Default for PronePitch {
    fn default() -> Self {
        Self::new()
    }
}

/// An angle in degrees, brought into -180..180.
fn wrap(degrees: f32) -> f32 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

impl PronePitch {
    pub(crate) const fn new() -> Self {
        Self {
            target: 0,
            kept: [UNUSED; KEPT],
            count: 0,
            held: None,
        }
    }

    /// The body pitch the in-eye camera should read this frame, or `None` to
    /// leave the engine's drawn pitch as it is. Notes the frame's newest
    /// snapshot first.
    pub(crate) fn body_pitch(&mut self, frame: &Frame) -> Option<f32> {
        if frame.target != self.target {
            *self = Self::new();
            self.target = frame.target;
        }
        self.note(frame.newest, frame.resume);
        let at = frame.time - frame.interp;
        let sent = self.at(at, |k| k.sent)?;
        let shown = self.at(at, |k| k.shown)?;
        let correction = shown - sent;
        (correction != 0.0).then_some(frame.drawn + correction)
    }

    /// Whether the camera is filling in a crawl's pitch right now: the
    /// newest snapshot was sent as 0 and there is a pitch to put there.
    pub(crate) fn filling(&self) -> bool {
        self.newest().is_some_and(|k| k.shown != k.sent)
    }

    fn newest(&self) -> Option<Kept> {
        self.kept[..self.count].last().copied()
    }

    /// Keeps a snapshot not seen before. A clock that goes back (a seek, a
    /// new demo) starts the history again.
    fn note(&mut self, snapshot: Snapshot, resume: Option<Resume>) {
        let time = f64::from(snapshot.msg_time);
        match self.newest() {
            Some(newest) if newest.time == time => return,
            Some(newest) if time < newest.time => {
                let target = self.target;
                *self = Self::new();
                self.target = target;
            }
            _ => {}
        }
        let sent = wrap(snapshot.pitch);
        let sent_as_zero = snapshot.prone && snapshot.pitch == 0.0;
        let shown = if sent_as_zero {
            fill_in(time, self.held, resume).unwrap_or(sent)
        } else {
            self.held = Some((time, sent));
            sent
        };
        if self.count == KEPT {
            self.kept.rotate_left(1);
            self.count -= 1;
        }
        self.kept[self.count] = Kept { time, sent, shown };
        self.count += 1;
    }

    /// One of the kept values interpolated at `time` the way the engine
    /// interpolates the body: linearly between the snapshots either side,
    /// held at the oldest before it and the newest after it.
    fn at(&self, time: f64, value: impl Fn(&Kept) -> f32) -> Option<f32> {
        let kept = &self.kept[..self.count];
        let first = kept.first()?;
        if time <= first.time {
            return Some(value(first));
        }
        for pair in kept.windows(2) {
            let [older, newer] = pair else { continue };
            if time < newer.time {
                let span = newer.time - older.time;
                let fraction = if span > 0.0 {
                    ((time - older.time) / span) as f32
                } else {
                    1.0
                };
                return Some(value(older) + (value(newer) - value(older)) * fraction);
            }
        }
        kept.last().map(value)
    }
}

/// The pitch for a snapshot sent as 0 at `time`: on the way from the last
/// one sent (`held`) to the one that ends the run (`resume`), by time; the
/// last one sent when the end isn't known; the end's when nothing was sent
/// before (the camera came onto him mid-crawl); `None` with neither.
fn fill_in(time: f64, held: Option<(f64, f32)>, resume: Option<Resume>) -> Option<f32> {
    match (held, resume) {
        (Some((from, pitch)), Some(resume)) if resume.time > from => {
            let fraction = ((time - from) / (resume.time - from)).clamp(0.0, 1.0) as f32;
            Some(pitch + (wrap(resume.pitch) - pitch) * fraction)
        }
        (Some((_, pitch)), _) => Some(pitch),
        (None, Some(resume)) => Some(wrap(resume.pitch)),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: i32 = 3;
    /// The body pitch of a player looking 8.6 degrees down.
    const LOOKING_DOWN: f32 = 357.13;
    const SNAPSHOT_SECONDS: f32 = 0.065;
    const INTERP: f64 = 0.1;

    fn snapshot(index: u32, pitch: f32, prone: bool) -> Snapshot {
        Snapshot {
            msg_time: 100.0 + index as f32 * SNAPSHOT_SECONDS,
            pitch,
            prone,
        }
    }

    /// A frame drawn exactly on a snapshot's interpolated time, with the
    /// pitch the engine would draw there.
    fn frame_at(newest: Snapshot, drawn: f32) -> Frame {
        Frame {
            time: f64::from(newest.msg_time) + INTERP,
            interp: INTERP,
            target: TARGET,
            newest,
            resume: None,
            drawn,
        }
    }

    fn eye(body: f32) -> f32 {
        wrap(-3.0 * wrap(body))
    }

    #[test]
    fn with_the_end_known_a_crawl_turns_toward_the_pitch_it_ends_on() {
        let mut hold = PronePitch::new();
        let before = snapshot(0, LOOKING_DOWN, true);
        hold.body_pitch(&frame_at(before, LOOKING_DOWN));
        let up = 1.0; // the body pitch of a player looking 3 degrees up
        let end = Resume {
            time: f64::from(snapshot(10, up, true).msg_time),
            pitch: up,
        };
        // Half-way through the crawl, on the clock.
        let halfway = snapshot(5, 0.0, true);
        let mut frame = frame_at(halfway, 0.0);
        frame.resume = Some(end);
        let pitch = hold.body_pitch(&frame).unwrap();
        let expected = (wrap(LOOKING_DOWN) + up) / 2.0;
        assert!(
            (pitch - expected).abs() < 0.01,
            "{pitch} against {expected}"
        );
    }

    #[test]
    fn the_turn_is_by_time_from_the_last_pitch_sent() {
        let held = Some((10.0, -2.0));
        let resume = Some(Resume {
            time: 12.0,
            pitch: 2.0,
        });
        assert_eq!(fill_in(10.0, held, resume), Some(-2.0));
        assert_eq!(fill_in(11.0, held, resume), Some(0.0));
        assert_eq!(fill_in(12.0, held, resume), Some(2.0));
        // Past the end it is the end's pitch, never beyond it.
        assert_eq!(fill_in(13.0, held, resume), Some(2.0));
    }

    #[test]
    fn without_the_end_the_last_pitch_is_held() {
        assert_eq!(fill_in(11.0, Some((10.0, -2.0)), None), Some(-2.0));
        // An end from before the last pitch sent is not this run's.
        let stale = Some(Resume {
            time: 9.0,
            pitch: 2.0,
        });
        assert_eq!(fill_in(11.0, Some((10.0, -2.0)), stale), Some(-2.0));
    }

    #[test]
    fn coming_onto_him_mid_crawl_takes_the_pitch_it_ends_on() {
        let resume = Some(Resume {
            time: 12.0,
            pitch: 358.0,
        });
        assert_eq!(fill_in(11.0, None, resume), Some(-2.0));
        assert_eq!(fill_in(11.0, None, None), None);
    }

    #[test]
    fn a_player_who_is_not_prone_is_left_alone() {
        let mut hold = PronePitch::new();
        for i in 0..10 {
            let pitch = if i < 5 { LOOKING_DOWN } else { 0.0 };
            let s = snapshot(i, pitch, false);
            assert_eq!(hold.body_pitch(&frame_at(s, pitch)), None);
        }
    }

    #[test]
    fn a_crawl_keeps_the_pitch_from_before_he_set_off() {
        let mut hold = PronePitch::new();
        for i in 0..4 {
            let s = snapshot(i, LOOKING_DOWN, true);
            assert_eq!(hold.body_pitch(&frame_at(s, LOOKING_DOWN)), None);
        }
        for i in 4..12 {
            let s = snapshot(i, 0.0, true);
            let pitch = hold.body_pitch(&frame_at(s, 0.0)).unwrap();
            assert!(
                (eye(pitch) - eye(LOOKING_DOWN)).abs() < 0.01,
                "{i}: {pitch}"
            );
        }
        assert!(hold.filling());
    }

    #[test]
    fn a_pause_mid_crawl_refreshes_the_held_pitch() {
        let mut hold = PronePitch::new();
        let up = 1.0; // looking 3 degrees up
        let snapshots = [
            snapshot(0, LOOKING_DOWN, true),
            snapshot(1, 0.0, true),
            snapshot(2, up, true),
            snapshot(3, 0.0, true),
            snapshot(4, 0.0, true),
        ];
        let mut last = None;
        for s in snapshots {
            last = hold.body_pitch(&frame_at(s, s.pitch));
        }
        assert!((last.unwrap() - up).abs() < 0.001);
    }

    #[test]
    fn between_a_real_snapshot_and_a_zeroed_one_the_drawn_pitch_is_moved_back() {
        let mut hold = PronePitch::new();
        let real = snapshot(0, LOOKING_DOWN, true);
        hold.body_pitch(&frame_at(real, LOOKING_DOWN));
        let zeroed = snapshot(1, 0.0, true);
        // Drawn a third of the way from the real snapshot to the zeroed one:
        // the engine lerps -2.87 toward 0.
        let fraction = 1.0 / 3.0;
        let mut frame = frame_at(zeroed, wrap(LOOKING_DOWN) * (1.0 - fraction));
        frame.time = f64::from(real.msg_time) + f64::from(SNAPSHOT_SECONDS * fraction) + INTERP;
        let pitch = hold.body_pitch(&frame).unwrap();
        assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{pitch}");
    }

    #[test]
    fn after_the_crawl_the_engine_pitch_comes_back_untouched() {
        let mut hold = PronePitch::new();
        let snapshots = [
            snapshot(0, LOOKING_DOWN, true),
            snapshot(1, 0.0, true),
            snapshot(2, 0.0, true),
            snapshot(3, LOOKING_DOWN, true),
            snapshot(4, LOOKING_DOWN, true),
            snapshot(5, LOOKING_DOWN, true),
        ];
        let mut last = Some(0.0);
        for s in snapshots {
            last = hold.body_pitch(&frame_at(s, s.pitch));
        }
        // Drawn on the newest snapshot, whose neighbours were all real.
        assert_eq!(last, None);
        assert!(!hold.filling());
    }

    #[test]
    fn a_new_player_starts_with_nothing_to_hold() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN));
        let mut other = frame_at(snapshot(1, 0.0, true), 0.0);
        other.target = TARGET + 1;
        // Set off before the camera was on him: no pitch of his was seen.
        assert_eq!(hold.body_pitch(&other), None);
    }

    #[test]
    fn a_clock_going_back_forgets_the_held_pitch() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(5, LOOKING_DOWN, true), LOOKING_DOWN));
        // A seek back to before that snapshot, landing mid-crawl.
        assert_eq!(
            hold.body_pitch(&frame_at(snapshot(1, 0.0, true), 0.0)),
            None
        );
    }

    #[test]
    fn a_pitch_of_zero_while_standing_is_real() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
        let level = snapshot(1, 0.0, false);
        hold.body_pitch(&frame_at(level, 0.0));
        // Then prone and moving: the pitch filled in is the level one.
        let pitch = hold.body_pitch(&frame_at(snapshot(2, 0.0, true), 0.0));
        assert_eq!(pitch, None);
    }

    #[test]
    fn only_the_last_snapshots_are_kept() {
        let mut hold = PronePitch::new();
        for i in 0..(KEPT as u32 * 3) {
            hold.body_pitch(&frame_at(snapshot(i, LOOKING_DOWN, true), LOOKING_DOWN));
        }
        assert_eq!(hold.count, KEPT);
        let oldest = hold.kept[0].time;
        let newest = hold.newest().unwrap().time;
        assert!(oldest < newest);
    }
}
