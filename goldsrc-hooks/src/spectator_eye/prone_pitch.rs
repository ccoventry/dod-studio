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
//! look-ahead landing mid-crawl), or the end it had has passed with him
//! still crawling (the look-ahead's lookup runs up to a snapshot behind, so
//! on the first zeroed snapshot after a one-snapshot pause it can give the
//! pause itself), the line starts there, from the pitch the camera was
//! showing. Without the look-ahead (the first second or so of a demo, a file
//! it can't read, `playdemo`) it holds the last pitch sent.
//!
//! A snapshot counts as "sent as 0" by [`sent_as_zero`]: he is prone in it,
//! moving, and its pitch is exactly 0.0. Moving is his origin moving across
//! the ground since his last snapshot, his gait `prone_forward`, or his body
//! `get_down`: the first snapshots of a `get_down` from a standstill are
//! sent as 0 while his own view is off level, but a player lying still at
//! 0 looks level (the doc above has the numbers), so that is left as sent.
//!
//! ## Following the engine's interpolation
//!
//! The engine draws the body's angles interpolated between the entries of
//! its position history (`cl_entity_t::ph`, pushed by `CL_UpdatePositions`
//! with the snapshot's `curstate.animtime`, and skipped when the animtime
//! did not change), so the camera can't simply be given the filled-in
//! pitch: on the frames between a real snapshot and a zeroed one the drawn
//! pitch is part way between. This keeps the history entries the camera
//! saw, each with the pitch sent and the pitch to show, on the history's
//! own clock, finds the two either side of the time the engine draws (the
//! frame's clock less `ex_interp`) and shows the pitch part way between
//! theirs. Where the two were sent with different pitches (a crawl's first
//! or last snapshot) how far along comes from the engine's own drawn pitch,
//! and a drawn pitch outside that pair but between the pair before or after
//! is taken as drawn from that pair: the engine's draw time runs up to a
//! snapshot from that estimate. By the clock alone the camera dipped 0.8
//! degrees for two frames at a crawl's start (PRE, `wsod25_ply2_m1_h1_hltv`,
//! player 10 at 6:28) and 1.5 degrees for a frame each time a crawl's 0
//! flickered in at 100 updates a second (POST, `wsod25_ply2_m1_h1_m00cat`
//! with `dem_forcehltv 1`, player 11 at 12:05). Between two sent alike it
//! goes by the draw time on the `msg_time` clock the run's line is on, which
//! keeps it on the line. A zeroed snapshot's own filled-in pitch is its
//! line at its history entry's time, the draw time the engine draws it at,
//! so the pair on either side of a run picks up where the line is: read at
//! its message time (up to 0.041 s later) the camera stepped by the line's
//! slope over that gap on the frame a crawl resumed after a pause or ended
//! (#1895). Where no zeroed snapshot is involved the drawn pitch
//! is left exactly as the engine made it, so a misjudged draw time can only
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
/// An end this long past with him still crawling was not this run's: the
/// next one the look-ahead gives starts the line again. Longer than the
/// lookup's lag (up to a snapshot, 0.035 s seen at 100 updates a second).
const END_PASSED_SECONDS: f64 = 0.1;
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
/// An origin that moves less than this across the ground between two
/// snapshots stands still: the wire carries origins in 1/8 units.
const STILL_UNITS: f32 = 0.01;

/// Two snapshots whose sent pitches differ by more than this (body degrees)
/// are a step the engine's drawn pitch can be measured along; a drawn pitch
/// within this of a pitch sent is that pitch.
const SENT_STEP: f32 = 0.01;

/// What [`PronePitch::describe_line`] says outside a crawl.
pub(crate) const NO_CRAWL: &str = "no crawl";

/// Whether a snapshot's body pitch is the server's crawl 0 rather than a
/// pitch the player looks at: he is `lying` down (prone, or for the
/// look-ahead, which has no labels, in the small hull), `moving` (see the
/// module doc; the look-ahead only has his origin) and the pitch is exactly
/// 0.0. The one rule for the hook and the look-ahead's reader.
pub(crate) fn sent_as_zero(lying: bool, moving: bool, pitch: f32) -> bool {
    lying && moving && pitch == 0.0
}

/// Whether an origin moved across the ground between two snapshots.
pub(crate) fn moved_across(was: [f32; 2], now: [f32; 2]) -> bool {
    (now[0] - was[0]).abs() > STILL_UNITS || (now[1] - was[1]).abs() > STILL_UNITS
}

/// A body pitch as the in-eye camera shows it: view degrees, down positive
/// (`V_GetInEyePos` multiplies the body's by -3).
pub(crate) fn view_degrees(body: f32) -> f32 {
    -3.0 * wrap(body)
}

/// The snapshot that will end a run of zeroed pitch, from the look-ahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Resume {
    /// When it will arrive, on the `msg_time` clock.
    pub time: f64,
    /// The body pitch it sends, 0..360 as decoded.
    pub pitch: f32,
}

/// One snapshot of the watched player: the newest entry of the engine's
/// position history, with what `curstate` says of him in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    /// The history entry's time (`curstate.animtime`): the clock the engine
    /// interpolates him on.
    pub time: f32,
    /// `curstate.msg_time`: the clock the look-ahead's ends are on.
    pub msg_time: f32,
    /// The history entry's body pitch as sent, a third of the view's with
    /// the sign flipped, 0..360 as decoded (`curstate.angles[PITCH]` has
    /// been divided by -3 by then, `engine/sdk.rs`).
    pub pitch: f32,
    /// Whether he is prone in it (`spectator_eye::is_prone` on this
    /// snapshot's own hull, body and gait).
    pub prone: bool,
    /// Whether his gait is `prone_forward` or his body `get_down`: moving
    /// whatever his origin does.
    pub crawl_body: bool,
    /// His origin across the ground (x, y).
    pub origin: [f32; 2],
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
    /// The history entry's time.
    time: f64,
    /// The snapshot's `msg_time`, the clock its filled-in pitch is on.
    msg_time: f64,
    /// The pitch the server sent, -180..180.
    sent: f32,
    /// The pitch the camera should take from it: `sent`, or for a snapshot
    /// sent as 0 its line at `time`, where the engine draws it.
    shown: f32,
    /// The line it was filled in along, for a snapshot sent as 0.
    line: Option<Run>,
}

impl Kept {
    fn filled_in(&self) -> bool {
        self.shown != self.sent
    }
}

/// A slot of [`PronePitch::kept`] not in use yet.
const UNUSED: Kept = Kept {
    time: 0.0,
    msg_time: 0.0,
    sent: 0.0,
    shown: 0.0,
    line: None,
};

/// The line one run of zeroed snapshots is filled in along, kept for the
/// run so the camera never jumps inside it. On the `msg_time` clock.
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
    /// The newest pitch the server sent that was not a crawl's 0, and when
    /// (`msg_time`).
    held: Option<(f64, f32)>,
    /// The run of zeroed snapshots the newest one belongs to.
    run: Option<Run>,
    /// The newest snapshot's origin across the ground.
    origin: Option<[f32; 2]>,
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
            origin: None,
            last_frame: None,
            clock_offset: None,
            restarts: 0,
        }
    }

    /// Starts over for another player, a seek or a teleport, and notes the
    /// frame's clock, his drawn origin and the clock difference. The hook
    /// calls it before [`Self::is_new`], so a seek on a frame that brings no
    /// new snapshot still has the one it holds looked at afresh;
    /// [`Self::body_pitch`] calls it again, which changes nothing.
    pub(crate) fn begin_frame(
        &mut self,
        target: i32,
        time: f64,
        drawn_origin: [f32; 3],
        clock_offset: Option<f64>,
    ) {
        // Another player is not a seek, though his origin is elsewhere.
        let seek = target == self.target && self.starts_over(time, drawn_origin, clock_offset);
        if target != self.target || seek {
            let restarts = self.restarts + u32::from(seek);
            *self = Self::new();
            self.target = target;
            self.restarts = restarts;
        }
        self.last_frame = Some((time, drawn_origin));
        if clock_offset.is_some() {
            self.clock_offset = clock_offset;
        }
    }

    /// The body pitch the in-eye camera should read this frame, or `None` to
    /// leave the engine's drawn pitch as it is. Notes the frame's newest
    /// snapshot first.
    pub(crate) fn body_pitch(&mut self, frame: &Frame) -> Option<f32> {
        self.begin_frame(
            frame.target,
            frame.time,
            frame.drawn_origin,
            frame.clock_offset,
        );
        self.note(frame.newest, frame.resume);
        let at = frame.time - frame.interp;
        self.forget_before(at);
        self.shown_at(at, frame.drawn)
    }

    /// Whether the snapshot of `target` whose history entry is from `time`
    /// is one not noted yet, so worth working out whether he is prone in it.
    pub(crate) fn is_new(&self, target: i32, time: f32) -> bool {
        target != self.target || self.newest().is_none_or(|k| k.time != f64::from(time))
    }

    /// Whether `snapshot`, the one after those noted, was sent as 0, so the
    /// look-ahead is asked for its end only then.
    pub(crate) fn wants_resume(&self, snapshot: &Snapshot) -> bool {
        let moved = self
            .origin
            .is_some_and(|was| moved_across(was, snapshot.origin));
        sent_as_zero(snapshot.prone, moved || snapshot.crawl_body, snapshot.pitch)
    }

    /// Whether the camera is filling in a crawl's pitch right now: the
    /// newest snapshot was sent as 0 and there is a pitch to put there.
    pub(crate) fn filling(&self) -> bool {
        self.newest().is_some_and(|k| k.filled_in())
    }

    /// Forgets everything but the restart count: nobody is watched in eye.
    pub(crate) fn forget(&mut self) {
        let restarts = self.restarts;
        *self = Self::new();
        self.restarts = restarts;
    }

    /// How many times a seek or a teleport started it over.
    pub(crate) fn restarts(&self) -> u32 {
        self.restarts
    }

    /// The run's line in view degrees (down positive, as the camera shows
    /// it), for the log: where it starts and ends, and when.
    pub(crate) fn describe_line(&self) -> String {
        match self.run {
            None => NO_CRAWL.to_string(),
            Some(run) => {
                let from = run
                    .from
                    .map_or("nothing seen".to_string(), |(time, pitch)| {
                        format!("{:.2} at {time:.3}", view_degrees(pitch))
                    });
                let to = run.to.map_or("no end in view".to_string(), |to| {
                    format!("{:.2} at {:.3}", view_degrees(to.pitch), to.time)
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
    fn starts_over(&self, time: f64, drawn_origin: [f32; 3], clock_offset: Option<f64>) -> bool {
        let jumped = self.last_frame.is_some_and(|(last, origin)| {
            let gap = time - last;
            let distance = (0..3)
                .map(|i| (drawn_origin[i] - origin[i]).powi(2))
                .sum::<f32>()
                .sqrt();
            !(-SEEK_SECONDS..=SEEK_SECONDS).contains(&gap) || distance > TELEPORT_UNITS
        });
        let clock_moved = matches!(
            (self.clock_offset, clock_offset),
            (Some(was), Some(now)) if (now - was).abs() > CLOCK_JUMP_SECONDS
        );
        jumped || clock_moved
    }

    /// Keeps a snapshot not seen before. A clock that goes back (only a new
    /// load does that) starts the history again.
    fn note(&mut self, snapshot: Snapshot, resume: Option<Resume>) {
        let time = f64::from(snapshot.time);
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
        let msg_time = f64::from(snapshot.msg_time);
        let sent = wrap(snapshot.pitch);
        let mut line = None;
        let shown = if self.wants_resume(&snapshot) {
            let before = self.newest().map(|k| k.shown);
            // An end not after this snapshot has already arrived.
            let resume = resume.filter(|end| end.time > msg_time);
            let run = match self.run {
                None => Run {
                    from: self.held,
                    to: resume,
                },
                // The end came into view part way, or the one the line had
                // passed with him still crawling: the line starts here, from
                // what the camera shows now.
                Some(run)
                    if resume.is_some()
                        && run
                            .to
                            .is_none_or(|to| msg_time > to.time + END_PASSED_SECONDS) =>
                {
                    Run {
                        from: before.map(|pitch| (msg_time, pitch)).or(run.from),
                        to: resume,
                    }
                }
                Some(run) => run,
            };
            self.run = Some(run);
            line = Some(run);
            // Read at the history entry's time, where the engine draws this
            // snapshot, as two zeroed ones read the line at the draw time:
            // read at its message time, the camera stepped by the line's
            // slope times the gap between the two (0.23 degrees in one frame
            // where a crawl resumes after a pause, #1895).
            run.at(time).unwrap_or(sent)
        } else {
            self.held = Some((msg_time, sent));
            self.run = None;
            sent
        };
        self.origin = Some(snapshot.origin);
        if self.count == KEPT {
            self.kept.copy_within(1.., 0);
            self.count -= 1;
        }
        self.kept[self.count] = Kept {
            time,
            msg_time,
            sent,
            shown,
            line,
        };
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

    /// The body pitch to show at the draw time `at`, or `None` to leave the
    /// engine's `drawn` pitch alone wherever neither snapshot around it was
    /// filled in. Before the oldest kept (a seek or a switch of player keeps
    /// only the newest) the engine is drawing from snapshots this never saw,
    /// unless its drawn pitch is held by the first two kept (its clock runs
    /// ahead of the draw time just after a seek or a switch): left alone
    /// then, unless the first is filled in and the engine already draws what
    /// it sent. Held at the newest after it. See the module doc for how far
    /// between two snapshots it goes.
    fn shown_at(&self, at: f64, drawn: f32) -> Option<f32> {
        let kept = &self.kept[..self.count];
        let drawn = wrap(drawn);
        let first = kept.first()?;
        let before_first = at < first.time;
        let last = kept.len() - 1;
        // Pair `i` is the snapshots `i` and `i + 1`; the last is the newest
        // alone.
        let pair = |i: usize| (kept[i], kept[(i + 1).min(last)]);
        let clock = kept
            .windows(2)
            .position(|pair| at < pair[1].time)
            .unwrap_or(last);
        // Whether the engine can be drawing from a pair: one sent with
        // different pitches has the drawn pitch between them, one sent alike
        // has it equal to what they sent (a crawl's two zeroed snapshots
        // draw exactly 0, which a real-to-zero pair beside them only
        // touches at its end).
        let holds_drawn = |(older, newer): (Kept, Kept)| {
            if (newer.sent - older.sent).abs() > SENT_STEP {
                (drawn - older.sent) * (drawn - newer.sent) <= 0.0
            } else {
                (drawn - older.sent).abs() <= SENT_STEP
            }
        };
        // The engine draws up to a snapshot either side of this clock (100
        // updates a second): a drawn pitch outside the clock's pair but
        // held by the next or the last pair is drawn from that pair.
        let engine = [Some(clock), Some(clock + 1), clock.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter(|&i| i <= last)
            .find(|&i| holds_drawn(pair(i)));
        let Some(index) = engine.or((!before_first).then_some(clock)) else {
            return (first.filled_in() && (drawn - first.sent).abs() <= SENT_STEP)
                .then_some(first.shown);
        };
        let (older, newer) = pair(index);
        if !older.filled_in() && !newer.filled_in() {
            return None;
        }
        let step = newer.sent - older.sent;
        if step.abs() <= SENT_STEP
            && let Some(line) = older.line.filter(|line| Some(*line) == newer.line)
        {
            // Two filled in along one line: the drawn pitch can't say where
            // the engine is, so the line at the draw time does, on the
            // `msg_time` clock the line is on, whichever pair the history
            // clock picked. Going by the history clock stepped the camera
            // up to 2.6 times the line's slope between frames (its entries
            // are 0.01 s apart where the messages are 0.033).
            return line.at(at);
        }
        let fraction = if step.abs() > SENT_STEP {
            ((drawn - older.sent) / step).clamp(0.0, 1.0)
        } else {
            // Two sent alike across a line's restart, or a filled-in one
            // and a real one: by the draw time, between the two.
            let span = newer.msg_time - older.msg_time;
            if span > 0.0 {
                (((at - older.msg_time) / span) as f32).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        Some(older.shown + (newer.shown - older.shown) * fraction)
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

    /// A snapshot of a player moving across the ground a unit a snapshot;
    /// a prone one crawls (`prone_forward`).
    fn snapshot(index: u32, pitch: f32, prone: bool) -> Snapshot {
        let time = 100.0 + index as f32 * SNAPSHOT_SECONDS;
        Snapshot {
            time,
            msg_time: time,
            pitch,
            prone,
            crawl_body: prone,
            origin: [index as f32, 0.0],
        }
    }

    /// A snapshot of a prone player whose origin stays put: lying still
    /// (`prone_idle`), or on his way down (`get_down`).
    fn lying_still(index: u32, pitch: f32, getting_down: bool) -> Snapshot {
        Snapshot {
            crawl_body: getting_down,
            origin: [0.0, 0.0],
            ..snapshot(index, pitch, true)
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
                (view_degrees(pitch) - view_degrees(LOOKING_DOWN)).abs() < 0.01,
                "{i}: {pitch}"
            );
        }
        assert!(hold.filling());
    }

    #[test]
    fn a_get_down_from_a_standstill_sent_at_0_is_filled_in_too() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(lying_still(0, LOOKING_DOWN, false), LOOKING_DOWN));
        // The first snapshots of `get_down` send 0 before he moves at all:
        // his own view is off level there (docs/goldsrc_spectator_camera.md).
        let s = lying_still(1, 0.0, true);
        assert!(hold.wants_resume(&s));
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
    fn at_a_crawl_s_first_snapshot_the_engine_s_drawn_pitch_says_how_far_along_it_is() {
        let mut hold = PronePitch::new();
        let real = snapshot(0, LOOKING_DOWN, true);
        hold.body_pitch(&frame_at(real, LOOKING_DOWN));
        let zeroed = snapshot(1, 0.0, true);
        // By the clock three quarters of the way to the zeroed snapshot, but
        // the engine has only drawn a quarter of the way: the camera keeps
        // the pitch the engine was leaving, not a dip toward level.
        let mut frame = frame_at(zeroed, wrap(LOOKING_DOWN) * 0.75);
        frame.resume = Some(resume_at(10, 1.0));
        frame.time = f64::from(real.msg_time) + f64::from(SNAPSHOT_SECONDS * 0.75) + INTERP;
        let pitch = hold.body_pitch(&frame).unwrap();
        let shown_at_zeroed = hold.newest().unwrap().shown;
        let expected = wrap(LOOKING_DOWN) + (shown_at_zeroed - wrap(LOOKING_DOWN)) * 0.25;
        assert!((pitch - expected).abs() < 0.001, "{pitch} vs {expected}");
    }

    #[test]
    fn the_engine_drawing_a_snapshot_ahead_of_the_clock_still_gets_the_fill_in() {
        let mut hold = PronePitch::new();
        let real = snapshot(0, LOOKING_DOWN, true);
        hold.body_pitch(&frame_at(real, LOOKING_DOWN));
        // He looks a little further down on the next one.
        let lower = snapshot(1, LOOKING_DOWN - 0.5, true);
        hold.body_pitch(&frame_at(lower, lower.pitch));
        let zeroed = snapshot(2, 0.0, true);
        // The clock says between the two real snapshots, but the engine has
        // drawn half way from the second toward the zeroed one: without the
        // fill-in the camera would dip half way to level for that frame.
        let mut frame = frame_at(zeroed, wrap(lower.pitch) * 0.5);
        frame.resume = Some(resume_at(10, 1.0));
        frame.time = f64::from(real.msg_time) + f64::from(SNAPSHOT_SECONDS * 0.5) + INTERP;
        let pitch = hold.body_pitch(&frame).unwrap();
        let shown_at_zeroed = hold.newest().unwrap().shown;
        let expected = wrap(lower.pitch) + (shown_at_zeroed - wrap(lower.pitch)) * 0.5;
        assert!((pitch - expected).abs() < 0.001, "{pitch} vs {expected}");
    }

    #[test]
    fn switching_players_is_not_counted_as_a_seek() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
        let mut other = frame_at(snapshot(1, LOOKING_DOWN, false), LOOKING_DOWN);
        other.target = TARGET + 1;
        other.drawn_origin = [1000.0, 0.0, 0.0];
        hold.body_pitch(&other);
        assert_eq!(hold.restarts(), 0);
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
                    time: (100.0 + f64::from(i) * step) as f32,
                    msg_time: (100.0 + f64::from(i) * step) as f32,
                    pitch,
                    prone: true,
                    crawl_body: true,
                    origin: [i as f32, 0.0],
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
        assert!(sent_as_zero(true, true, 0.0));
        assert!(!sent_as_zero(false, true, 0.0));
        assert!(!sent_as_zero(true, false, 0.0));
        assert!(!sent_as_zero(true, true, 359.1));
        assert!(moved_across([0.0, 0.0], [0.125, 0.0]));
        assert!(!moved_across([3.0, 4.0], [3.0, 4.0]));
    }

    #[test]
    fn lying_still_at_0_is_left_as_sent() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(lying_still(0, LOOKING_DOWN, false), LOOKING_DOWN));
        // He lies still with his mouse untouched and the server sends 0
        // (`wsod25_ply2_m1_h1_hltv`, player 10 at 6:05): nothing to fill in,
        // the camera shows what was sent, as his own view would.
        for i in 1..=5 {
            let s = lying_still(i, 0.0, false);
            assert!(!hold.wants_resume(&s));
            let mut frame = frame_at(s, 0.0);
            frame.resume = Some(resume_at(40, 1.0));
            assert_eq!(hold.body_pitch(&frame), None, "{i}");
        }
        assert!(!hold.filling());
    }

    /// The filled-in pitch of the kept snapshot whose message is `index`'s.
    fn shown(hold: &PronePitch, index: u32) -> f32 {
        let time = f64::from(snapshot(index, 0.0, true).msg_time);
        hold.kept[..hold.count]
            .iter()
            .find(|k| k.msg_time == time)
            .unwrap()
            .shown
    }

    /// Snapshots 1..=`newest` after a real one at 0, zeroed until `end`
    /// arrives; the last frame drawn half way between `between` and the one
    /// after, where the engine draws `drawn`. Gives the pitch shown and the
    /// one half way between the two snapshots' filled-in pitches.
    fn half_way(drawn: f32, newest: u32, between: u32, end: Resume) -> (f32, f32) {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, true), LOOKING_DOWN));
        let mut got = None;
        for i in 1..=newest {
            let arrived = f64::from(snapshot(i, 0.0, true).msg_time) >= end.time;
            let pitch = if arrived { end.pitch } else { 0.0 };
            let mut frame = frame_at(snapshot(i, pitch, true), 0.0);
            frame.resume = (!arrived).then_some(end);
            if i == newest {
                frame.time = f64::from(snapshot(between, 0.0, true).time)
                    + f64::from(SNAPSHOT_SECONDS) * 0.5
                    + INTERP;
                frame.drawn = drawn;
            }
            got = hold.body_pitch(&frame);
        }
        let expected = (shown(&hold, between) + shown(&hold, between + 1)) / 2.0;
        (got.unwrap(), expected)
    }

    #[test]
    fn half_way_between_a_crawl_s_first_two_zeroed_snapshots_the_pitch_is_half_way() {
        let (got, expected) = half_way(0.0, 2, 1, resume_at(10, 1.0));
        assert!((got - expected).abs() < 0.001, "{got} vs {expected}");
    }

    #[test]
    fn half_way_between_a_crawl_s_last_two_zeroed_snapshots_the_pitch_is_half_way() {
        let (got, expected) = half_way(0.0, 6, 4, resume_at(6, 1.0));
        assert!((got - expected).abs() < 0.001, "{got} vs {expected}");
    }

    #[test]
    fn mid_crawl_the_pitch_goes_by_the_clock() {
        let (got, expected) = half_way(0.0, 5, 3, resume_at(10, 1.0));
        assert!((got - expected).abs() < 0.001, "{got} vs {expected}");
    }

    #[test]
    fn between_zeroed_snapshots_the_pitch_follows_the_line_whatever_the_history_clock() {
        // Messages 0.033 s apart; the history's entries on a 0.01 s grid
        // and jittering by one step, as the engine's animtime does.
        let at = |i: u32, pitch: f32| {
            let msg_time = 100.0 + f64::from(i) * 0.033;
            let history = (msg_time * 100.0).floor() / 100.0 - 0.01 * f64::from(i % 2);
            Snapshot {
                time: history as f32,
                msg_time: msg_time as f32,
                ..snapshot(i, pitch, true)
            }
        };
        let end = Resume {
            time: f64::from(at(30, 0.0).msg_time),
            pitch: 1.0,
        };
        let slope = f64::from(wrap(end.pitch) - wrap(LOOKING_DOWN))
            / (end.time - f64::from(at(0, 0.0).msg_time));
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(at(0, LOOKING_DOWN), LOOKING_DOWN));
        let mut last: Option<(f64, f32)> = None;
        for i in 1..29 {
            let newest = at(i, 0.0);
            let mut time = f64::from(newest.msg_time);
            while time < f64::from(newest.msg_time) + 0.033 {
                let frame = Frame {
                    time,
                    resume: Some(end),
                    ..frame_at(newest, 0.0)
                };
                let shown = hold.body_pitch(&frame);
                // Once the draw time is between two zeroed snapshots.
                if i > 3 {
                    let shown = shown.unwrap();
                    if let Some((t0, p0)) = last {
                        let allowed = (slope * (time - t0)).abs() as f32 * 1.01 + 1e-4;
                        assert!(
                            (shown - p0).abs() <= allowed,
                            "{time}: {p0} -> {shown}, allowed {allowed}"
                        );
                    }
                    last = Some((time, shown));
                }
                time += 0.006;
            }
        }
    }

    #[test]
    fn where_a_new_line_starts_the_pitch_stays_between_the_two_snapshots() {
        // The history's entries 0.02 s before their messages.
        let at = |i: u32, pitch: f32| Snapshot {
            time: snapshot(i, pitch, true).time - 0.02,
            ..snapshot(i, pitch, true)
        };
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(at(0, LOOKING_DOWN), LOOKING_DOWN));
        // No end in view for two snapshots (held), then the end comes in.
        hold.body_pitch(&frame_at(at(1, 0.0), 0.0));
        hold.body_pitch(&frame_at(at(2, 0.0), 0.0));
        let mut frame = frame_at(at(3, 0.0), 0.0);
        frame.resume = Some(resume_at(10, 1.0));
        // Drawn just after the second's history entry, before its message.
        frame.time = f64::from(at(2, 0.0).time) + 0.005 + INTERP;
        let pitch = hold.body_pitch(&frame).unwrap();
        let (held, lined) = (shown(&hold, 2), shown(&hold, 3));
        assert!(
            pitch >= held.min(lined) - 1e-5 && pitch <= held.max(lined) + 1e-5,
            "{pitch} outside {held}..{lined}"
        );
    }

    #[test]
    fn before_a_line_starts_the_pitch_does_not_run_back_past_its_start() {
        let at = |i: u32, pitch: f32| Snapshot {
            time: snapshot(i, pitch, true).time - 0.02,
            ..snapshot(i, pitch, true)
        };
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(at(0, LOOKING_DOWN), LOOKING_DOWN));
        hold.body_pitch(&frame_at(at(1, 0.0), 0.0));
        // The end comes into view on the second zeroed snapshot: its line
        // starts there, at its message time.
        let mut second = frame_at(at(2, 0.0), 0.0);
        second.resume = Some(resume_at(10, 1.0));
        hold.body_pitch(&second);
        let mut frame = frame_at(at(3, 0.0), 0.0);
        frame.resume = Some(resume_at(10, 1.0));
        // Drawn after the second's history entry but before its message.
        frame.time = f64::from(at(2, 0.0).time) + 0.005 + INTERP;
        let pitch = hold.body_pitch(&frame).unwrap();
        assert!(pitch >= wrap(LOOKING_DOWN) - 1e-5, "{pitch}");
    }

    #[test]
    fn switching_onto_a_crawl_takes_its_end_before_the_draw_time_reaches_it() {
        let mut hold = PronePitch::new();
        hold.body_pitch(&frame_at(snapshot(0, LOOKING_DOWN, false), LOOKING_DOWN));
        // Drawn `ex_interp` behind the only snapshot kept of the new player,
        // which the engine already draws: its end at once, not a level
        // camera for `ex_interp` and then a jump.
        let mut other = frame_at(snapshot(1, 0.0, true), 0.0);
        other.target = TARGET + 1;
        other.resume = Some(resume_at(10, 1.0));
        other.time = f64::from(other.newest.msg_time);
        assert_eq!(hold.body_pitch(&other), Some(1.0));
        // Still drawing the real pitch from before it: left alone.
        let mut hold = PronePitch::new();
        let mut early = frame_at(snapshot(1, 0.0, true), LOOKING_DOWN);
        early.resume = Some(resume_at(10, 1.0));
        early.time = f64::from(early.newest.msg_time);
        assert_eq!(hold.body_pitch(&early), None);
    }

    #[test]
    fn just_after_a_switch_a_get_down_drawn_ahead_of_the_draw_time_is_filled_in() {
        // `wsod25_ply2_m1_h1_hltv`, player 10 at 6:04: switched onto him as
        // he gets down from a standstill. The engine's clock runs ahead of
        // the draw time just after the switch, so it already draws the
        // zeroed snapshots while the draw time is still before the first
        // one kept: they hold the pitch he had, not a level camera for
        // `ex_interp`.
        let mut hold = PronePitch::new();
        let mut real = frame_at(lying_still(0, LOOKING_DOWN, false), LOOKING_DOWN);
        real.target = TARGET + 1;
        hold.body_pitch(&real);
        let mut ahead = |index: u32| {
            let mut frame = frame_at(lying_still(index, 0.0, true), 0.0);
            frame.target = TARGET + 1;
            frame.time = f64::from(real.newest.time);
            hold.body_pitch(&frame)
        };
        assert_eq!(ahead(1), Some(wrap(LOOKING_DOWN)));
        assert_eq!(ahead(2), Some(wrap(LOOKING_DOWN)));
    }

    #[test]
    fn a_seek_on_a_frame_without_a_new_snapshot_looks_at_that_snapshot_afresh() {
        let mut hold = PronePitch::new();
        let mut before = frame_at(snapshot(0, 0.0, true), 0.0);
        before.clock_offset = Some(1000.0);
        hold.body_pitch(&before);
        assert!(!hold.is_new(TARGET, before.newest.time));
        // The demo player's clock jumped: the hook starts the frame first,
        // so the snapshot it holds counts as new and is judged again.
        let mut seek = before;
        seek.clock_offset = Some(1012.0);
        seek.time += 0.01;
        hold.begin_frame(seek.target, seek.time, seek.drawn_origin, seek.clock_offset);
        assert!(hold.is_new(TARGET, seek.newest.time));
        seek.resume = Some(resume_at(10, 1.0));
        seek.interp = seek.time - f64::from(seek.newest.time);
        assert_eq!(hold.body_pitch(&seek), Some(1.0));
        assert_eq!(hold.restarts(), 1);
    }

    /// A one-snapshot pause mid-crawl, then a crawl whose end comes at
    /// snapshot `end_at`, where the look-ahead gives `stale` as the end on
    /// the first `stale_for` zeroed snapshots. Gives the pitch shown one
    /// snapshot before the end.
    fn after_a_pause(seconds: f32, stale_late: f64, stale_for: u32, end_at: u32) -> f32 {
        let at = |index: u32, pitch: f32| Snapshot {
            time: 100.0 + index as f32 * seconds,
            msg_time: 100.0 + index as f32 * seconds,
            ..snapshot(index, pitch, true)
        };
        let frame = |newest: Snapshot, resume: Option<Resume>| Frame {
            resume,
            time: f64::from(newest.time) + INTERP,
            ..frame_at(newest, newest.pitch)
        };
        let mut hold = PronePitch::new();
        let pause = at(0, LOOKING_DOWN);
        hold.body_pitch(&frame(pause, None));
        let stale = Resume {
            time: f64::from(pause.msg_time) + stale_late,
            pitch: LOOKING_DOWN,
        };
        let real_end = Resume {
            time: f64::from(at(end_at, 0.0).msg_time),
            pitch: 2.0,
        };
        for i in 1..end_at {
            let resume = if i <= stale_for { stale } else { real_end };
            hold.body_pitch(&frame(at(i, 0.0), Some(resume)));
        }
        hold.newest().unwrap().shown
    }

    #[test]
    fn an_end_that_has_already_arrived_does_not_stand_for_the_run() {
        // The look-ahead's lookup runs about a snapshot behind: on the first
        // zeroed snapshot after the pause it gives the pause itself.
        let shown = after_a_pause(0.033, -0.006, 1, 31);
        assert!(shown > 1.5, "{shown}");
    }

    #[test]
    fn an_end_given_a_little_late_is_replaced_once_it_has_passed() {
        // At 100 updates a second (POST) the pause came back placed 0.035 s
        // after it arrived ("from -2.32 at 19.621 to -2.32 at 19.656").
        let shown = after_a_pause(0.01, 0.035, 3, 101);
        assert!(shown > 1.5, "{shown}");
    }

    /// A crawl from a real snapshot at 0 to a one-snapshot pause at
    /// `pause`, then crawling on, drawn every 6 ms as the engine draws
    /// (between the history entries either side of the draw time, by the
    /// pitches sent), with each history entry `history_early` s before its
    /// message. Gives each frame's time and the pitch the camera shows, and
    /// the line's slope (body degrees a second).
    fn drawn_through_a_pause(history_early: f64) -> (Vec<(f64, f32)>, f64) {
        const MESSAGES: f64 = 0.033;
        let pause = 10;
        let message = |i: u32| 100.0 + f64::from(i) * MESSAGES;
        let pitch_at = |i: u32| match i {
            0 => LOOKING_DOWN,
            i if i == pause => 1.0,
            _ => 0.0,
        };
        let snapshots: Vec<Snapshot> = (0..pause + 4)
            .map(|i| Snapshot {
                time: (message(i) - history_early) as f32,
                msg_time: message(i) as f32,
                ..snapshot(i, pitch_at(i), true)
            })
            .collect();
        let end = Resume {
            time: message(pause),
            pitch: 1.0,
        };
        let slope = f64::from(wrap(end.pitch) - wrap(LOOKING_DOWN)) / (end.time - message(0));
        let mut hold = PronePitch::new();
        let mut shown = Vec::new();
        let mut time = message(0);
        while time < message(pause + 2) + INTERP {
            // The newest message in, and the engine's pitch at the draw time.
            let newest = snapshots
                .iter()
                .rposition(|s| f64::from(s.msg_time) <= time)
                .unwrap();
            let at = time - INTERP;
            let history = &snapshots[..=newest];
            let after = history
                .iter()
                .position(|s| f64::from(s.time) > at)
                .unwrap_or(newest);
            let before = after.saturating_sub(1);
            let (older, newer) = (history[before], history[after]);
            let span = f64::from(newer.time - older.time);
            let fraction = if span > 0.0 {
                ((at - f64::from(older.time)) / span).clamp(0.0, 1.0) as f32
            } else {
                1.0
            };
            let drawn = wrap(older.pitch) + (wrap(newer.pitch) - wrap(older.pitch)) * fraction;
            let frame = Frame {
                time,
                // The run after the pause has no end in view: held.
                resume: (newest < pause as usize).then_some(end),
                drawn,
                ..frame_at(snapshots[newest], drawn)
            };
            shown.push((time, hold.body_pitch(&frame).unwrap_or(drawn)));
            time += 0.006;
        }
        (shown, slope)
    }

    #[test]
    fn a_crawl_resuming_after_a_pause_turns_no_faster_than_the_line_then_holds() {
        // POST, `wsod25_grp2_h1_hltv`, player 3 at 8:18.5: history entries
        // up to 0.017 s before their messages, a one-snapshot pause after a
        // line, then a crawl with no end in view yet.
        for history_early in [0.0, 0.007, 0.017] {
            let (shown, slope) = drawn_through_a_pause(history_early);
            for pair in shown.windows(2) {
                let [(t0, p0), (t1, p1)] = pair else { continue };
                // What is left over the slope is spread over the one
                // snapshot before the pause: the line reaches the pause at
                // its message, the engine draws it at its history entry.
                let allowed = (slope * (t1 - t0) * (1.0 + history_early / 0.033)) as f32 + 1e-4;
                assert!(
                    (p1 - p0).abs() <= allowed,
                    "{history_early}: {t0:.4}: {p0} -> {p1}, allowed {allowed}"
                );
                // Never back against the line, which turns upward here.
                assert!(*p1 >= *p0 - 1e-4, "{history_early}: {t0:.4}: {p0} -> {p1}");
            }
            // After the pause it holds the pitch the pause sent.
            let last = shown.last().unwrap().1;
            assert!((last - 1.0).abs() < 1e-4, "{history_early}: {last}");
        }
    }
}
