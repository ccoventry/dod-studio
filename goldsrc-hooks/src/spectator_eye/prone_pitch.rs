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
//! The engine draws the body's angles interpolated between the entries of its
//! position history (`cl_entity_t::ph`, pushed by `CL_UpdatePositions` with
//! the snapshot's `curstate.animtime`, and skipped when the animtime did not
//! change), so the camera can't simply be given the filled-in pitch: on the
//! frames between a real snapshot and a zeroed one the drawn pitch is part way
//! between. This keeps the history entries the camera saw, each with the pitch
//! sent and the pitch to show, on the history's own clock, finds the two
//! either side of the time the engine draws and shows the pitch part way
//! between theirs. That time is the frame's clock less `ex_interp`, give or
//! take a snapshot, and where the engine draws the player says exactly when
//! ([`PronePitch::draw_time`]). Where the two were sent with different pitches
//! (a crawl's first or last snapshot) how far along comes from the engine's
//! own drawn pitch, and a drawn pitch outside that pair but between the pair
//! before or after is taken as drawn from that pair. By the clock alone the
//! camera dipped 0.8 degrees for two frames at a crawl's start (PRE,
//! `wsod25_ply2_m1_h1_hltv`, player 10 at 6:28) and 1.5 degrees for a frame
//! each time a crawl's 0 flickered in at 100 updates a second (POST,
//! `wsod25_ply2_m1_h1_m00cat` with `dem_forcehltv 1`, player 11 at 12:05).
//! Between two sent alike it goes by the draw time, which keeps it on the
//! line.
//!
//! The line is on the history's clock from end to end ([`Run`]), the one the
//! engine draws on. The look-ahead gives a crawl's end on the messages'
//! clock, up to 0.041 s later, so a line first aims to be there a little
//! early ([`END_EARLY_SECONDS`]); when the snapshot that ends the crawl
//! arrives, about `ex_interp` before it is drawn, the rest of the line is
//! turned to where and when the engine will draw it
//! ([`PronePitch::end_run`]). So the camera neither turns the last of the
//! line in one snapshot (#1921) nor steps where a crawl resumes after a pause
//! (#1895).
//!
//! ## Drawn past the newest entry
//!
//! With `ex_interp` under about a message interval the draw time passes each
//! newest entry before the next arrives, and the engine does not hold that
//! entry meanwhile: it carries on along the newest two, to [`PAST_NEWEST`]
//! times their step, then stops (measured in game, not read from the
//! engine's code: see the constant). Three rules follow (#1922):
//!
//! - **Mid-crawl** a line is read on past the newest entry.
//! - **Past the snapshot that ended a crawl** its pitch is held: the
//!   engine's carry-on there is along the step from the crawl's 0, which the
//!   camera never showed.
//! - **At a crawl's start,** with the draw time already past the last pitch
//!   sent's entry, the line starts at the draw time, from the pitch the
//!   engine drew there, which the camera is showing. So the camera turns a
//!   little faster than from the entry instead of stepping by the time
//!   already gone, and where the player was turning just before, it goes on
//!   from there instead of turning back to the pitch sent. That happens at
//!   the stock `ex_interp 0.1` too where a snapshot comes late enough (a
//!   lag spike: a gap of about 0.06 s or more before the crawl's first
//!   zeroed snapshot with history entries 0.041 s early, 0.1 s with them on
//!   their messages).
//!
//! The last rule asks for an end from the look-ahead, but takes one already
//! passed: on the first zeroed snapshot after a one-snapshot pause the
//! lookup, a snapshot behind, can give the pause itself. Such an end gives
//! the line no end, so the camera holds the carry-on until the real end
//! comes into view, a snapshot later as a rule, and the line starts again
//! from there; were none to come, it would hold the carry-on, up to a fifth
//! of the pause's step past the pitch sent, for the crawl. With no end given
//! at all (a crawl longer than [`RESUME_AHEAD_SECONDS`], or nothing in the
//! look-ahead for that stretch) the line holds the pitch sent: the carry-on
//! is often an artifact of the crawl before.
//!
//! Where no zeroed snapshot is involved the drawn pitch is left exactly as
//! the engine made it, so a misjudged draw time can only shift when a fill-in
//! starts and ends, never move the camera otherwise.

use super::history::{History, PAST_NEWEST, between};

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
/// A line reaches its end this much before the end's snapshot is due. The
/// line is on the history's clock and the look-ahead gives the end on the
/// messages', whose history entries are up to 0.041 s earlier (0.007 at the
/// median), and places it to within about 0.02 s: a line that reached its
/// end after the engine did had the camera turn the rest in the last
/// snapshot, up to 3.6 times as fast (#1921). Reaching it early only holds
/// the end's pitch until the end is drawn.
const END_EARLY_SECONDS: f64 = 0.04;
/// The most of a line [`END_EARLY_SECONDS`] takes off, so a short crawl is
/// not turned through at once.
const END_EARLY_MOST: f64 = 0.15;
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
/// The drawn origin and pitch say when the engine draws at only where they lie
/// within this of the line between two entries...
const ON_THE_LINE_UNITS: f64 = 0.1;
/// ...and short of where the engine stops past the newest entry, by enough
/// for the rounding of an origin.
const STOPPED: f64 = PAST_NEWEST - 0.01;
/// How many units off the line a body degree off it counts as: a pitch as sent
/// is good to about a hundredth of one.
const UNITS_PER_DEGREE: f32 = 10.0;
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
    /// The history entry's origin across the ground (x, y).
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
    /// The engine's position history, its newest entry `newest`'s.
    pub history: History,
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
/// run so the camera never jumps inside it. On the position history's
/// clock, the one the engine draws on: with its ends on the messages' clock
/// the camera turned faster than the line over a crawl's last snapshot, by
/// the time between that snapshot's entry and its message (#1921).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    /// Where the line starts: the last pitch sent before the run, at its
    /// history entry; or, when the run was first seen with an end given (even
    /// one already passed) and the draw time past that entry, the pitch the
    /// camera showed there, at the draw time (#1922); or the pitch shown when
    /// the run's end came into view part way through, or arrived.
    from: Option<(f64, f32)>,
    /// The end, once the look-ahead has given it.
    to: Option<End>,
}

/// Where a line ends.
#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    /// When its snapshot arrives, on the `msg_time` clock.
    arrives: f64,
    /// When the line reaches it, on the history's clock.
    reached: f64,
    /// The body pitch it sends, -180..180.
    pitch: f32,
}

impl End {
    /// The end the look-ahead gives, for a line starting at `from`:
    /// [`END_EARLY_SECONDS`].
    fn ahead(resume: Resume, from: Option<f64>) -> Self {
        let most = from.map_or(f64::INFINITY, |from| {
            (resume.time - from).max(0.0) * END_EARLY_MOST
        });
        Self {
            arrives: resume.time,
            reached: resume.time - END_EARLY_SECONDS.min(most),
            pitch: wrap(resume.pitch),
        }
    }
}

impl Run {
    /// Whether the line reads anything but the 0 its snapshots were sent
    /// with.
    fn leaves_level(&self) -> bool {
        self.from.is_some_and(|(_, pitch)| pitch != 0.0)
            || self.to.is_some_and(|to| to.pitch != 0.0)
    }

    fn new(from: Option<(f64, f32)>, resume: Option<Resume>) -> Self {
        Self {
            from,
            to: resume.map(|resume| End::ahead(resume, from.map(|(time, _)| time))),
        }
    }

    /// The pitch at `time`: on the way from `from` to `to`, by time; held at
    /// `from` without an end; the end's with nothing before it (the camera
    /// came onto him mid-crawl); `None` with neither.
    fn at(&self, time: f64) -> Option<f32> {
        match (self.from, self.to) {
            (Some((from, pitch)), Some(to)) if to.reached > from => {
                let fraction = ((time - from) / (to.reached - from)).clamp(0.0, 1.0) as f32;
                Some(pitch + (to.pitch - pitch) * fraction)
            }
            (Some((_, pitch)), _) => Some(pitch),
            (None, Some(to)) => Some(to.pitch),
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
    /// The newest pitch the server sent that was not a crawl's 0, and its
    /// history entry's time.
    held: Option<(f64, f32)>,
    /// The run of zeroed snapshots the newest one belongs to.
    run: Option<Run>,
    /// The newest snapshot's origin across the ground.
    origin: Option<[f32; 2]>,
    /// How far the engine last drew off the frame's clock less `ex_interp`,
    /// by the drawn origin and pitch ([`Self::draw_time`]).
    off_the_clock: f64,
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
pub(super) fn wrap(degrees: f32) -> f32 {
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
            off_the_clock: 0.0,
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
        self.make_room_for(f64::from(frame.newest.time));
        let at = self.draw_time(frame);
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
                    format!("{:.2} at {:.3}", view_degrees(to.pitch), to.reached)
                });
                format!("from {from} to {to}")
            }
        }
    }

    fn newest(&self) -> Option<Kept> {
        self.kept[..self.count].last().copied()
    }

    /// The pitch the camera shows at `at` when that is past the newest
    /// history entry, a real one: what the engine draws there, on along the
    /// newest two as sent, to [`PAST_NEWEST`] times their step; or the newest
    /// alone with nothing before it, or with a crawl before it, which the
    /// camera holds ([`Self::shown_at`]). `None` short of the newest entry,
    /// where it draws between two.
    fn shown_past_newest(&self, at: f64) -> Option<f32> {
        let kept = &self.kept[..self.count];
        let newer = *kept.last()?;
        if at <= newer.time {
            return None;
        }
        let Some(&older) = kept.len().checked_sub(2).map(|i| &kept[i]) else {
            return Some(newer.sent);
        };
        let span = newer.time - older.time;
        if span <= 0.0 || older.filled_in() {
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

    /// Makes room for an entry at `time` where the history's clock went back.
    /// Animtimes are on a 0.01 s grid a few hundredths before the messages, so
    /// at 100 snapshots a second one often comes out before the last: it takes
    /// the place of those it is before, and the crawl goes on. Further back
    /// than [`SEEK_SECONDS`] is a new load, and everything starts again.
    fn make_room_for(&mut self, time: f64) {
        let Some(newest) = self.newest().filter(|newest| time < newest.time) else {
            return;
        };
        if newest.time - time > SEEK_SECONDS {
            let (target, restarts) = (self.target, self.restarts);
            *self = Self::new();
            self.target = target;
            self.restarts = restarts;
        }
        while self.newest().is_some_and(|kept| kept.time >= time) {
            self.count -= 1;
        }
    }

    /// When the engine draws this frame, on the history's clock: where the
    /// drawn origin and pitch lie between the history's entries, all of them
    /// moved by the same part of the way. Entries the clock has stepped back
    /// past count too, since the engine still draws through them. Where the
    /// player lies still, or the engine has stopped past the newest entry, that
    /// only says between which two: the frame's clock less `ex_interp`, as far
    /// off it as the engine last was, says the rest.
    fn draw_time(&mut self, frame: &Frame) -> f64 {
        let clock = frame.time - frame.interp;
        let expected = clock + self.off_the_clock;
        let entries = frame.history.entries();
        let place = |[x, y, z]: [f32; 3], pitch: f32| [x, y, z, pitch * UNITS_PER_DEGREE];
        let entry = |i: usize| {
            let pushed = entries[i];
            let place = place(pushed.entry.origin, pushed.pitch);
            (f64::from(pushed.entry.time), place)
        };
        let drawn = place(frame.drawn_origin, wrap(frame.drawn));
        let measured = between(entries.len(), entry, expected, drawn)
            .filter(|b| b.misses <= ON_THE_LINE_UNITS)
            // At the oldest entry it is drawn before anything known.
            .filter(|b| b.older > 0 || b.along > 0.0)
            .map(|b| {
                let (older, newer) = (entry(b.older).0, entry(b.older + 1).0);
                let at = older + (newer - older) * b.along;
                if b.along >= STOPPED {
                    at.max(expected)
                } else {
                    at
                }
            });
        if let Some(at) = measured {
            self.off_the_clock = at - clock;
        }
        measured.unwrap_or(expected)
    }

    /// Keeps a snapshot not seen before.
    fn note(&mut self, snapshot: Snapshot, resume: Option<Resume>, at: f64) {
        let time = f64::from(snapshot.time);
        if self.newest().is_some_and(|newest| newest.time == time) {
            return;
        }
        let msg_time = f64::from(snapshot.msg_time);
        let sent = wrap(snapshot.pitch);
        let mut line = None;
        let mut turns_from = None;
        let shown = if self.wants_resume(&snapshot) {
            // Whether the look-ahead gave an end at all, even one already
            // passed: it decides where a new line starts (below).
            let given = resume.is_some();
            // An end not after this snapshot has already arrived.
            let resume = resume.filter(|end| end.time > msg_time);
            let run = match self.run {
                // With the draw time `at` already past the last pitch sent's
                // history entry, the line starts there, from what the camera
                // shows: started at the entry, the camera would step by the
                // slope over the time gone (6 times the slope in one frame at
                // `ex_interp 0`), and started from the pitch sent it turned
                // back by up to a fifth of the last two's step where the
                // player had just turned (`PAST_NEWEST`, #1922). Only where
                // the look-ahead gave an end, even one already passed: its
                // lookup runs up to a snapshot behind, so on a crawl's first
                // zeroed snapshot after a one-snapshot pause it can give the
                // pause itself, which is dropped above, and the real end comes
                // a snapshot later and starts the line again from what the
                // camera shows. With no end given at all (a crawl longer than
                // the look-ahead, or nothing in it for that stretch) the line
                // holds its start for the whole crawl, so it holds the pitch
                // sent rather than the engine's carry-on.
                None => {
                    let past = given.then(|| self.shown_past_newest(at)).flatten();
                    let from = match past.filter(|_| self.held.is_some()) {
                        Some(shown) => {
                            turns_from = Some((at, shown));
                            turns_from
                        }
                        None => self.held,
                    };
                    Run::new(from, resume)
                }
                // The end came into view part way, or the one the line had
                // passed with the player still crawling: the line starts at
                // the newest snapshot, or at the draw time past it, from what
                // the camera shows there.
                Some(run)
                    if resume.is_some()
                        && run
                            .to
                            .is_none_or(|to| msg_time > to.arrives + END_PASSED_SECONDS) =>
                {
                    let from = self.newest().map(|k| (k.time.max(at), k.shown));
                    turns_from = from;
                    Run::new(from.or(run.from), resume)
                }
                Some(run) => run,
            };
            self.run = Some(run);
            line = Some(run);
            run.at(time).unwrap_or(sent)
        } else {
            turns_from = self.end_run(time, sent, at);
            self.held = Some((time, sent));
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

    /// Ends the run of zeroed snapshots with the real one just in, `sent` at
    /// history time `time`: it arrives about `ex_interp` before it is drawn,
    /// so the rest of the line is turned to where and when the engine will
    /// draw it, whatever the look-ahead had said. Gives where the camera
    /// turns to that snapshot from, when the draw time is already past every
    /// zeroed one.
    fn end_run(&mut self, time: f64, sent: f32, at: f64) -> Option<(f64, f32)> {
        let run = self.run.take()?;
        let start = run.from.map_or(at, |(from, _)| from.max(at));
        let shown = run.at(start)?;
        let rest = Run {
            from: Some((start, shown)),
            to: Some(End {
                arrives: time,
                reached: time,
                pitch: sent,
            }),
        };
        let mut turns_from = Some((start, shown));
        for kept in &mut self.kept[..self.count] {
            if kept.time > start && kept.line == Some(run) {
                kept.shown = rest.at(kept.time).unwrap_or(kept.shown);
                kept.line = Some(rest);
                kept.turns_from = turns_from.take();
            }
        }
        turns_from
    }

    /// Drops the snapshots too old to matter at the draw time `at`, keeping
    /// the newest one at or before it, and the newest two, which the engine
    /// draws on along past the newest ([`PAST_NEWEST`]).
    fn forget_before(&mut self, at: f64) {
        let keep_from = at - KEEP_BEHIND_SECONDS;
        let old = self.kept[..self.count.saturating_sub(1)]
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
        // Where the player lies still the origin can't say when to closer than an
        // entry or two (`draw_time`): a drawn pitch outside the clock's pair but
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
            // Past the snapshot that ended a crawl, until the next arrives,
            // the engine carries on along the step from the crawl's 0 to it:
            // its pitch is held instead (0.62 degrees out and back at a short
            // `ex_interp`, `wsod25_ply2_m1_h1_hltv` player 10 at 6:33:05,
            // #1922).
            let ended_a_crawl = index == last && last > 0 && kept[last - 1].filled_in();
            return ended_a_crawl.then_some(newer.sent);
        }
        let step = newer.sent - older.sent;
        if step.abs() <= SENT_STEP
            && let Some(line) = older.line.filter(|line| Some(*line) == newer.line)
        {
            // Two filled in along one line: the drawn pitch can't say where
            // the engine is, so the line at the draw time does, whichever
            // pair the clock picked.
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
        // the older one's entry turns from there, as the engine does.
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

#[cfg(test)]
#[path = "prone_pitch_sweep_tests.rs"]
mod sweep_tests;
