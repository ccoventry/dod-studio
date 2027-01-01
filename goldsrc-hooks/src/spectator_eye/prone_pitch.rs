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
//! (#1895). With `ex_interp` under about a message interval the draw time
//! passes each newest entry before the next arrives, and the engine does
//! not hold that entry meanwhile: it carries on along the newest two, to
//! [`PAST_NEWEST`] times their step, then stops (measured in game, not read
//! from the engine's code: see the constant). Mid-crawl a line is read on
//! past it. When the draw time has already passed the last pitch sent's
//! history entry as the crawl's first zeroed snapshot is seen, and the
//! look-ahead gave an end for it, even one already passed (on the first
//! zeroed snapshot after a one-snapshot pause the lookup, a snapshot behind,
//! can give the pause itself), the line starts at the draw time, from the
//! pitch the engine drew there, which the camera is showing: so the camera
//! turns a little faster than the line would from the message instead of
//! stepping by the time already gone, and where the player was turning just
//! before, it goes on from where the engine carried the view instead of
//! turning back to the pitch sent (#1922). That happens at the stock
//! `ex_interp 0.1` too where a snapshot comes late enough that the draw time
//! is past the last real one (a lag spike: a gap of about 0.06 s or more
//! before the crawl's first zeroed snapshot with history entries 0.041 s
//! early, 0.1 s with them on their messages). An end already passed gives the
//! line no end, so the camera holds the carry-on until the real end comes
//! into view, a snapshot later as a rule, and the line starts again from
//! there; were none to come, it would hold the carry-on, up to a fifth of
//! the pause's step past the pitch sent (a fifth at `ex_interp` 0.02 and
//! below), for the crawl. With no end given at all (a crawl longer than
//! [`RESUME_AHEAD_SECONDS`], or nothing in the
//! look-ahead for that stretch) the line holds the pitch sent from its
//! message, as it did before #1922: the carry-on is often an artifact of the
//! crawl before. Otherwise the line starts at the message and the camera
//! turns from the last real snapshot's history entry, as before. Where no
//! zeroed snapshot is involved the drawn pitch is left exactly as the engine
//! made it, so a misjudged draw time can only shift when a fill-in starts and
//! ends, never move the camera otherwise; the engine's carry-on past a
//! crawl's last snapshot is left as it draws it (#1921).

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

/// Past its newest history entry the engine does not hold it: it carries on
/// along the newest two, to this many times their step, then stops.
///
/// This is from one in-game measurement, not from the engine's code: one test
/// run on #2313 (PC step 5, PRE and POST, five crawl starts in
/// `wsod25_ply2_m1_h1_hltv`, `wsod25_grp2_h1_hltv` and `wsod25_grp4_h2_hltv`,
/// `ex_interp` 0.02 and 0.01, 11,351 frames drawn past the newest entry). The
/// drawn pitch was on the line up to 1.2 times the last step and stayed at
/// exactly 1.2 after that, for up to 7 frames in a row; at
/// `wsod25_grp2_h1_hltv` player 3 at 8:19:35 the last two pitches sent were 0
/// and -1.19 view degrees and the engine drew -1.42. `cvarlist ex_` listed
/// only `ex_interp` on both installs, so it is not a client setting under
/// the name `ex_extrapmax` there. The tests draw the engine with their own
/// copy of the measured value, so a change here alone fails them: change both
/// only with a new measurement.
const PAST_NEWEST: f64 = 1.2;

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
    /// The pitch the server sent, -180..180.
    sent: f32,
    /// The pitch the camera should take from it: `sent`, or for a snapshot
    /// sent as 0 its line at `time`, where the engine draws it.
    shown: f32,
    /// The line it was filled in along, for a snapshot sent as 0.
    line: Option<Run>,
    /// For a crawl's first zeroed snapshot whose line starts at the draw
    /// time, past the newest history entry: that draw time and the pitch the
    /// engine drew there, which the camera shows until then (#1922).
    turns_from: Option<(f64, f32)>,
}

impl Kept {
    /// Whether the camera puts a pitch of its own here: sent as 0, on a line
    /// that is not level all along. Its pitch at this entry can still be the
    /// 0 sent: a crawl from a level look whose line starts at the draw time
    /// (#1922).
    fn filled_in(&self) -> bool {
        self.line.is_some_and(|line| line.leaves_level())
    }
}

/// A slot of [`PronePitch::kept`] not in use yet.
const UNUSED: Kept = Kept {
    time: 0.0,
    sent: 0.0,
    shown: 0.0,
    line: None,
    turns_from: None,
};

/// The line one run of zeroed snapshots is filled in along, kept for the
/// run so the camera never jumps inside it. On the `msg_time` clock, but
/// for a start at the draw time (see `from`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    /// Where the line starts: the last pitch sent before the run, at its
    /// message; or, when the run was first seen with an end given (even one
    /// already passed) and the draw time past that pitch's history entry,
    /// the pitch the engine drew there, at the draw time (#1922); or the
    /// pitch shown, at its message, when the run's end came into view part
    /// way through.
    from: Option<(f64, f32)>,
    /// The end, once the look-ahead has given it.
    to: Option<Resume>,
}

impl Run {
    /// Whether the line reads anything but the 0 its snapshots were sent
    /// with.
    fn leaves_level(&self) -> bool {
        self.from.is_some_and(|(_, pitch)| pitch != 0.0)
            || self.to.is_some_and(|to| wrap(to.pitch) != 0.0)
    }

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
        let at = frame.time - frame.interp;
        self.note(frame.newest, frame.resume, at);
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
    /// it), for the log: where it starts and ends, and when (a start's time
    /// is the draw time where the line started there, #1922).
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

    /// The pitch the engine draws at `at` when that is past the newest
    /// history entry: on along the newest two as sent, to [`PAST_NEWEST`]
    /// times their step, or the newest alone with nothing before it. `None`
    /// short of the newest entry, where it draws between two.
    fn drawn_past_newest(&self, at: f64) -> Option<f32> {
        let kept = &self.kept[..self.count];
        let newer = *kept.last()?;
        if at <= newer.time {
            return None;
        }
        let Some(&older) = kept.len().checked_sub(2).map(|i| &kept[i]) else {
            return Some(newer.sent);
        };
        let span = newer.time - older.time;
        if span <= 0.0 {
            return Some(newer.sent);
        }
        let along = ((at - older.time) / span).min(PAST_NEWEST) as f32;
        Some(older.sent + wrap(newer.sent - older.sent) * along)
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
    fn note(&mut self, snapshot: Snapshot, resume: Option<Resume>, at: f64) {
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
        let mut turns_from = None;
        let shown = if self.wants_resume(&snapshot) {
            let before = self.newest().map(|k| k.shown);
            // Whether the look-ahead gave an end at all, even one already
            // passed: it decides where a new line starts (below).
            let given = resume.is_some();
            // An end not after this snapshot has already arrived.
            let resume = resume.filter(|end| end.time > msg_time);
            let run = match self.run {
                // With the draw time `at` already past the last pitch sent's
                // history entry, the engine is drawing past its newest entry
                // (`PAST_NEWEST`) and the camera shows what it draws: the
                // line starts from that there, not back at the message, where
                // the camera would step by the slope over the time gone (6
                // times the slope in one frame at `ex_interp 0`), nor from
                // the pitch sent, which turned it back by up to a fifth of
                // the last two's step (0.237 degrees where the player had just
                // looked up, #1922). Only where the look-ahead gave an end,
                // even one already passed: its lookup runs up to a snapshot
                // behind, so on a crawl's first zeroed snapshot after a
                // one-snapshot pause it can give the pause itself, which is
                // dropped above, and the real end comes a snapshot later and
                // starts the line again from what the camera shows, with no
                // step. Holding the pitch sent there stepped the camera back a
                // fifth of the pause's step in one frame (0.60 view degrees at
                // `wsod25_grp2_h1_hltv` 8:19:55); with no end after it the
                // carry-on is held, an offset of up to that fifth (a fifth at
                // `ex_interp` 0.02 and below). With no end given at all (a
                // crawl longer than the look-ahead, or nothing in it for
                // that stretch) the line holds its start for the
                // whole crawl, so it holds the pitch sent, as it always did,
                // rather than the engine's carry-on, which is often an
                // artifact of the crawl before (a step from its 0 to the
                // pause's pitch: 18 view degrees held for 15 sent at
                // `ex_interp 0.02`). The camera steps back to it in one frame,
                // as before #1922, and an end coming into view later starts
                // the line from there. Short of that entry it starts at the
                // message, as it always did.
                None => {
                    let past = given.then(|| self.drawn_past_newest(at)).flatten();
                    let from = self.held.map(|(sent_at, pitch)| match past {
                        Some(drawn) => {
                            turns_from = Some((at, drawn));
                            (at, drawn)
                        }
                        None => (sent_at, pitch),
                    });
                    Run { from, to: resume }
                }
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
            // slope times the gap between the two (0.20 degrees in one frame
            // on PRE where a crawl went on after a pause, #1895).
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
            sent,
            shown,
            line,
            turns_from,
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
        // Where the engine draws between the two, on the history's clock:
        // by its drawn pitch where they were sent with different pitches;
        // by the draw time where sent alike (across a line's restart, or a
        // filled-in one and a real one), the clock their filled-in pitches
        // are read at (#1895).
        let engine_at = if step.abs() > SENT_STEP {
            let along = ((drawn - older.sent) / step).clamp(0.0, 1.0);
            older.time + f64::from(along) * (newer.time - older.time)
        } else {
            at
        };
        // The camera turns from the older one, or from the draw time and the
        // pitch the newer one's line started at if that is later: a line
        // started past the older one's history entry has the camera showing
        // what the engine drew there until then (#1922). A line started at
        // its message turns from the older one's history entry, as the
        // engine does.
        let (start, from) = newer
            .turns_from
            .filter(|&(time, _)| time > older.time)
            .unwrap_or((older.time, older.shown));
        let span = newer.time - start;
        let fraction = if span > 0.0 {
            (((engine_at - start) / span) as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(from + (newer.shown - from) * fraction)
    }
}

#[cfg(test)]
#[path = "prone_pitch_tests.rs"]
mod tests;
