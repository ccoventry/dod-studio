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
//! `docs/goldsrc_spectator_camera.md` (#1892) for the numbers and the rule.
//!
//! ## What this does
//!
//! The real pitch while he crawls is in no snapshot. With the demo read
//! ahead (`crate::lookahead`, #1154) the camera turns, on the clock, from
//! the last pitch the server sent before he set off to the first one it
//! sends when he stops; a pause mid-crawl that sends one starts the next
//! stretch from it. Each run of zeroed snapshots keeps the line it started
//! with, so the camera never jumps mid-crawl: when the end only comes into
//! view part way (a crawl longer than [`RESUME_AHEAD_SECONDS`], or the
//! look-ahead landing mid-crawl) the line starts there, from the pitch the
//! camera was showing. Without the look-ahead (the first second or so of a
//! demo, a file it can't read) it holds the last pitch sent.
//!
//! A snapshot counts as "sent as 0" by [`sent_as_zero`]: he is prone in it
//! and its pitch is exactly 0.0, whether he moves or not. The still ones
//! are nearly all the first snapshots of a `get_down` from a standstill, and
//! the player's own view is off level there too (the doc above has the
//! numbers), so they are filled in like a crawl.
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

/// Snapshots kept at most: a POV demo forced to HLTV (`dem_forcehltv 1`)
/// updates its players about 100 times a second, and `ex_interp` can be
/// raised to 1 s (`ds_demo_ex_interp_max`).
const KEPT: usize = 128;
/// Kept snapshots this much older than the draw time are dropped (one older
/// than it always stays, to interpolate from).
const KEEP_BEHIND_SECONDS: f64 = 0.1;
/// How far ahead the look-ahead is asked for the end of a crawl. Most
/// crawls end well inside it; a longer one gets its end part way through.
pub(crate) const RESUME_AHEAD_SECONDS: f32 = 8.0;
/// A frame further than this from the last one, either way, is a seek: what
/// was kept says nothing about the camera after it (as `crouch.rs`).
const SEEK_SECONDS: f64 = 0.25;
/// A drawn origin that moves further than this in one frame is a seek or a
/// teleport.
const TELEPORT_UNITS: f32 = 64.0;
/// A change of the demo player's clock against the game's larger than this
/// is a seek: under `viewdemo` a seek moves the one and not the other. It
/// jitters by about a snapshot interval as read.
const CLOCK_JUMP_SECONDS: f64 = 0.25;

/// Whether a snapshot's body pitch is the server's crawl 0 rather than a
/// pitch the player looks at: he is `lying` down (prone, or for the
/// look-ahead, which has no labels, in the small hull) and the pitch is
/// exactly 0.0. The one rule for the hook and the look-ahead's reader.
pub(crate) fn sent_as_zero(lying: bool, pitch: f32) -> bool {
    lying && pitch == 0.0
}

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
    /// Whether he is prone in it (`spectator_eye::is_prone` on this
    /// snapshot's own hull, body and gait).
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
    /// His origin as the engine drew it this frame.
    pub drawn_origin: [f32; 3],
    /// The demo player's clock less the game's, when the look-ahead has it.
    pub clock_offset: Option<f64>,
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

/// The line one run of zeroed snapshots is filled in along, kept for the
/// run so the camera never jumps inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    /// Where the line starts: the last pitch sent before the run, or the
    /// pitch shown when the run's end came into view part way through.
    from: Option<(f64, f32)>,
    /// The end, once the look-ahead has given it.
    to: Option<Resume>,
}

impl Run {
    /// The pitch at `time`: on the way from `from` to `to`, by time; held at
    /// `from` without an end; the end's with nothing before it (the camera
    /// came onto him mid-crawl); `None` with neither.
    fn at(&self, time: f64) -> Option<f32> {
        match (self.from, self.to) {
            (Some((from, pitch)), Some(to)) if to.time > from => {
                let fraction = ((time - from) / (to.time - from)).clamp(0.0, 1.0) as f32;
                Some(pitch + (wrap(to.pitch) - pitch) * fraction)
            }
            (Some((_, pitch)), _) => Some(pitch),
            (None, Some(to)) => Some(wrap(to.pitch)),
            (None, None) => None,
        }
    }
}

/// The filled-in pitch and the snapshots it is worked out from.
#[derive(Debug)]
pub(crate) struct PronePitch {
    target: i32,
    /// Oldest first; the first `count` are in use.
    kept: [Kept; KEPT],
    count: usize,
    /// The newest pitch the server sent that was not a crawl's 0, and when.
    held: Option<(f64, f32)>,
    /// The run of zeroed snapshots the newest one belongs to.
    run: Option<Run>,
    /// The last frame's clock and drawn origin.
    last_frame: Option<(f64, [f32; 3])>,
    /// The last clock difference the look-ahead gave.
    clock_offset: Option<f64>,
    /// How many times a seek or a teleport started it over, for the log.
    restarts: u32,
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
            run: None,
            last_frame: None,
            clock_offset: None,
            restarts: 0,
        }
    }

    /// The body pitch the in-eye camera should read this frame, or `None` to
    /// leave the engine's drawn pitch as it is. Notes the frame's newest
    /// snapshot first.
    pub(crate) fn body_pitch(&mut self, frame: &Frame) -> Option<f32> {
        let seek = self.starts_over(frame);
        if frame.target != self.target || seek {
            let restarts = self.restarts + u32::from(seek);
            *self = Self::new();
            self.target = frame.target;
            self.restarts = restarts;
        }
        self.last_frame = Some((frame.time, frame.drawn_origin));
        if frame.clock_offset.is_some() {
            self.clock_offset = frame.clock_offset;
        }
        self.note(frame.newest, frame.resume);
        let at = frame.time - frame.interp;
        self.forget_before(at);
        let sent = self.at(at, |k| k.sent)?;
        let shown = self.at(at, |k| k.shown)?;
        let correction = shown - sent;
        (correction != 0.0).then_some(frame.drawn + correction)
    }

    /// Whether `snapshot` of `target` is one not noted yet, so worth
    /// working out whether he is prone in it.
    pub(crate) fn is_new(&self, target: i32, msg_time: f32) -> bool {
        target != self.target || self.newest().is_none_or(|k| k.time != f64::from(msg_time))
    }

    /// Whether `snapshot` was sent as 0, so the look-ahead is asked for its
    /// end only then.
    pub(crate) fn wants_resume(snapshot: &Snapshot) -> bool {
        sent_as_zero(snapshot.prone, snapshot.pitch)
    }

    /// Whether the camera is filling in a crawl's pitch right now: the
    /// newest snapshot was sent as 0 and there is a pitch to put there.
    pub(crate) fn filling(&self) -> bool {
        self.newest().is_some_and(|k| k.shown != k.sent)
    }

    /// How many times a seek or a teleport started it over.
    pub(crate) fn restarts(&self) -> u32 {
        self.restarts
    }

    /// The run's line in view degrees (down positive, as the camera shows
    /// it), for the log: where it starts and ends, and when.
    pub(crate) fn describe_line(&self) -> String {
        let view = |body: f32| -3.0 * wrap(body);
        match self.run {
            None => "no crawl".to_string(),
            Some(run) => {
                let from = run
                    .from
                    .map_or("nothing seen".to_string(), |(time, pitch)| {
                        format!("{:.2} at {time:.3}", view(pitch))
                    });
                let to = run.to.map_or("no end in view".to_string(), |to| {
                    format!("{:.2} at {:.3}", view(to.pitch), to.time)
                });
                format!("from {from} to {to}")
            }
        }
    }

    fn newest(&self) -> Option<Kept> {
        self.kept[..self.count].last().copied()
    }

    /// A seek or a teleport: nothing kept says anything about the camera
    /// now.
    fn starts_over(&self, frame: &Frame) -> bool {
        let jumped = self.last_frame.is_some_and(|(time, origin)| {
            let gap = frame.time - time;
            let distance = (0..3)
                .map(|i| (frame.drawn_origin[i] - origin[i]).powi(2))
                .sum::<f32>()
                .sqrt();
            !(-SEEK_SECONDS..=SEEK_SECONDS).contains(&gap) || distance > TELEPORT_UNITS
        });
        let clock_moved = matches!(
            (self.clock_offset, frame.clock_offset),
            (Some(was), Some(now)) if (now - was).abs() > CLOCK_JUMP_SECONDS
        );
        jumped || clock_moved
    }

    /// Keeps a snapshot not seen before. A clock that goes back (only a new
    /// load does that) starts the history again.
    fn note(&mut self, snapshot: Snapshot, resume: Option<Resume>) {
        let time = f64::from(snapshot.msg_time);
        match self.newest() {
            Some(newest) if newest.time == time => return,
            Some(newest) if time < newest.time => {
                let (target, restarts) = (self.target, self.restarts);
                *self = Self::new();
                self.target = target;
                self.restarts = restarts;
            }
            _ => {}
        }
        let sent = wrap(snapshot.pitch);
        let shown = if Self::wants_resume(&snapshot) {
            let before = self.newest().map(|k| k.shown);
            let run = match self.run {
                None => Run {
                    from: self.held,
                    to: resume,
                },
                // The end came into view part way: the line starts here,
                // from what the camera shows now.
                Some(run) if run.to.is_none() && resume.is_some() => Run {
                    from: before.map(|pitch| (time, pitch)).or(run.from),
                    to: resume,
                },
                Some(run) => run,
            };
            self.run = Some(run);
            run.at(time).unwrap_or(sent)
        } else {
            self.held = Some((time, sent));
            self.run = None;
            sent
        };
        if self.count == KEPT {
            self.kept.copy_within(1.., 0);
            self.count -= 1;
        }
        self.kept[self.count] = Kept { time, sent, shown };
        self.count += 1;
    }

    /// Drops the snapshots too old to matter at the draw time `at`, keeping
    /// the newest one at or before it.
    fn forget_before(&mut self, at: f64) {
        let keep_from = at - KEEP_BEHIND_SECONDS;
        let old = self.kept[..self.count]
            .iter()
            .skip(1)
            .take_while(|k| k.time <= keep_from)
            .count();
        if old > 0 {
            self.kept.copy_within(old..self.count, 0);
            self.count -= old;
        }
    }

    /// One of the kept values interpolated at `time` the way the engine
    /// interpolates the body: linearly between the snapshots either side,
    /// held at the newest after it. `None` before the oldest kept: the
    /// engine is drawing from snapshots this never saw.
    fn at(&self, time: f64, value: impl Fn(&Kept) -> f32) -> Option<f32> {
        let kept = &self.kept[..self.count];
        let first = kept.first()?;
        if time < first.time {
            return None;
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
            drawn_origin: [0.0; 3],
            clock_offset: None,
        }
    }

    fn resume_at(index: u32, pitch: f32) -> Resume {
        Resume {
            time: f64::from(snapshot(index, pitch, true).msg_time),
            pitch,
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
        let end = resume_at(10, up);
        let mut last = None;
        for i in 1..=5 {
            // Half-way through the crawl, on the clock, at the fifth.
            let mut frame = frame_at(snapshot(i, 0.0, true), 0.0);
            frame.resume = Some(end);
            last = hold.body_pitch(&frame);
        }
        let expected = (wrap(LOOKING_DOWN) + up) / 2.0;
        let pitch = last.unwrap();
        assert!(
            (pitch - expected).abs() < 0.01,
            "{pitch} against {expected}"
        );
    }

    #[test]
    fn the_turn_is_by_time_from_the_last_pitch_sent() {
        let run = Run {
            from: Some((10.0, -2.0)),
            to: Some(Resume {
                time: 12.0,
                pitch: 2.0,
            }),
        };
        assert_eq!(run.at(10.0), Some(-2.0));
        assert_eq!(run.at(11.0), Some(0.0));
        assert_eq!(run.at(12.0), Some(2.0));
        // Past the end it is the end's pitch, never beyond it.
        assert_eq!(run.at(13.0), Some(2.0));
    }

    #[test]
    fn without_the_end_the_last_pitch_is_held() {
        let held = Run {
            from: Some((10.0, -2.0)),
            to: None,
        };
        assert_eq!(held.at(11.0), Some(-2.0));
        // An end from before the last pitch sent is not this run's.
        let stale = Run {
            from: Some((10.0, -2.0)),
            to: Some(Resume {
                time: 9.0,
                pitch: 2.0,
            }),
        };
        assert_eq!(stale.at(11.0), Some(-2.0));
    }

    #[test]
    fn coming_onto_him_mid_crawl_takes_the_pitch_it_ends_on() {
        let to = Some(Resume {
            time: 12.0,
            pitch: 358.0,
        });
        assert_eq!(Run { from: None, to }.at(11.0), Some(-2.0));
        assert_eq!(
            Run {
                from: None,
                to: None
            }
            .at(11.0),
            None
        );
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
    fn a_get_down_from_a_standstill_sent_at_0_is_filled_in_too() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
        // The first snapshots of `get_down` send 0 before he moves at all:
        // his own view is off level there (docs/goldsrc_spectator_camera.md).
        let s = snapshot(1, 0.0, true);
        assert!(PronePitch::wants_resume(&s));
        let pitch = hold.body_pitch(&frame_at(s, 0.0)).unwrap();
        assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{pitch}");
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
    fn switching_from_a_standing_player_onto_a_crawl_takes_its_end() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
        // The next player is mid-crawl.
        let mut other = frame_at(snapshot(1, 0.0, true), 0.0);
        other.target = TARGET + 1;
        other.resume = Some(resume_at(10, 1.0));
        assert_eq!(hold.body_pitch(&other), Some(1.0));
    }

    #[test]
    fn a_crawl_starting_from_standing_holds_the_standing_pitch() {
        let mut hold = PronePitch::new();
        for i in 0..3 {
            let s = snapshot(i, LOOKING_DOWN, false);
            hold.body_pitch(&frame_at(s, LOOKING_DOWN));
        }
        // The first snapshot he is prone in is already at 0 (`get_down`
        // while he walks on): `PRONE` from the frame before says standing.
        let pitch = hold.body_pitch(&frame_at(snapshot(3, 0.0, true), 0.0));
        assert!(
            (pitch.unwrap() - wrap(LOOKING_DOWN)).abs() < 0.01,
            "{pitch:?}"
        );
    }

    #[test]
    fn a_new_load_turning_the_clock_back_forgets_the_held_pitch() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(5, LOOKING_DOWN, true), LOOKING_DOWN));
        // A demo loaded again, landing mid-crawl.
        let frame = frame_at(snapshot(1, 0.0, true), 0.0);
        assert_eq!(hold.body_pitch(&frame), None);
    }

    /// A seek under `viewdemo`: `msg_time` runs on, the demo jumps.
    fn seek_lands_mid_crawl(signal: impl Fn(&mut Frame), resume: Option<Resume>) -> Option<f32> {
        let mut hold = PronePitch::new();
        let mut before = frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN);
        before.clock_offset = Some(1000.0);
        hold.body_pitch(&before);
        let mut after = frame_at(snapshot(1, 0.0, true), 0.0);
        after.clock_offset = Some(1000.0);
        after.resume = resume;
        signal(&mut after);
        hold.body_pitch(&after)
    }

    #[test]
    fn a_seek_into_a_crawl_starts_from_its_end_not_the_pitch_before() {
        let end = Some(resume_at(10, 1.0));
        let signals: [(&str, fn(&mut Frame)); 3] = [
            ("the clock difference moved", |f| {
                f.clock_offset = Some(1012.0);
            }),
            ("a frame-time gap", |f| f.time += 1.0),
            ("a teleport", |f| f.drawn_origin = [900.0, 0.0, 0.0]),
        ];
        for (name, signal) in signals {
            // Drawn at the newest snapshot: the only one kept after the
            // seek.
            let pitch = seek_lands_mid_crawl(
                |f| {
                    signal(f);
                    f.interp = f.time - f64::from(f.newest.msg_time);
                },
                end,
            );
            assert_eq!(pitch, Some(1.0), "{name}");
            // Without the end there is nothing to show but what was sent.
            let pitch = seek_lands_mid_crawl(
                |f| {
                    signal(f);
                    f.interp = f.time - f64::from(f.newest.msg_time);
                },
                None,
            );
            assert_eq!(pitch, None, "{name}");
        }
    }

    #[test]
    fn without_a_seek_the_pitch_before_is_kept() {
        let pitch = seek_lands_mid_crawl(|_| {}, None).unwrap();
        assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{pitch}");
    }

    #[test]
    fn an_end_seen_part_way_starts_its_line_without_a_jump() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN));
        let end = resume_at(40, 1.0);
        let mut shown = Vec::new();
        for i in 1..40 {
            let mut frame = frame_at(snapshot(i, 0.0, true), 0.0);
            // The end comes into view at the 10th, is missed once at the 20th.
            frame.resume = (i >= 10 && i != 20).then_some(end);
            hold.body_pitch(&frame);
            shown.push((
                f64::from(frame.newest.msg_time),
                hold.newest().unwrap().shown,
            ));
        }
        // No step between two snapshots is more than the change still to
        // come spread over the time still to go.
        for pair in shown.windows(2) {
            let [(t0, p0), (t1, p1)] = pair else { continue };
            let left = (wrap(end.pitch) - p0).abs();
            let allowed = left * ((t1 - t0) / (end.time - t0)) as f32 + 1e-4;
            assert!(
                (p1 - p0).abs() <= allowed,
                "{t0}: {p0} -> {p1}, allowed {allowed}"
            );
        }
        // Up to the end coming into view it held.
        assert!((shown[8].1 - wrap(LOOKING_DOWN)).abs() < 1e-4);
        let last = shown.last().unwrap().1;
        assert!(last > wrap(LOOKING_DOWN) && last < 1.0, "{last}");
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
    fn a_hundred_updates_a_second_and_a_long_interp_keep_enough() {
        let mut hold = PronePitch::new();
        let interp = 0.2;
        let step = 0.01;
        let frame = |i: u32, pitch: f32, drawn: f32| {
            // Drawn `interp` behind the snapshot that just came in.
            Frame {
                time: 100.0 + f64::from(i) * step,
                interp,
                target: TARGET,
                newest: Snapshot {
                    msg_time: (100.0 + f64::from(i) * step) as f32,
                    pitch,
                    prone: true,
                },
                resume: None,
                drawn,
                drawn_origin: [0.0; 3],
                clock_offset: None,
            }
        };
        for i in 0..50 {
            hold.body_pitch(&frame(i, LOOKING_DOWN, LOOKING_DOWN));
        }
        // Twenty snapshots into the crawl the engine still draws the real
        // pitch from before it (0.2 s behind): nothing to move.
        for i in 50..69 {
            let drawn_at = hold.body_pitch(&frame(i, 0.0, wrap(LOOKING_DOWN)));
            assert_eq!(drawn_at, None, "{i}");
        }
        // Once it draws the zeroed ones, the pitch is the one held, not
        // twice it.
        for i in 71..90 {
            let pitch = hold.body_pitch(&frame(i, 0.0, 0.0)).unwrap();
            assert!((pitch - wrap(LOOKING_DOWN)).abs() < 0.01, "{i}: {pitch}");
        }
        assert!(hold.count < KEPT);
    }

    #[test]
    fn a_draw_time_older_than_anything_kept_is_left_alone() {
        let mut hold = PronePitch::new();
        let mut frame = frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN);
        frame.interp = INTERP * 2.0;
        frame.time = f64::from(frame.newest.msg_time) + INTERP;
        assert_eq!(hold.body_pitch(&frame), None);
    }

    #[test]
    fn only_the_snapshots_near_the_draw_time_are_kept() {
        let mut hold = PronePitch::new();
        for i in 0..(KEPT as u32 * 3) {
            hold.body_pitch(&frame_at(snapshot(i, LOOKING_DOWN, true), LOOKING_DOWN));
        }
        // 0.1 s behind the draw time at 0.065 s a snapshot, and the draw time
        // itself sits on a snapshot.
        assert!(hold.count <= 4, "{}", hold.count);
        let oldest = hold.kept[0].time;
        let newest = hold.newest().unwrap().time;
        assert!(oldest < newest);
    }

    #[test]
    fn the_look_ahead_and_the_hook_read_one_rule() {
        assert!(sent_as_zero(true, 0.0));
        assert!(!sent_as_zero(false, 0.0));
        assert!(!sent_as_zero(true, 359.1));
    }
}
