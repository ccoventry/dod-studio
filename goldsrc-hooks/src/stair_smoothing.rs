//! The client's stair smoothing, worked out again on a POV demo's recorded
//! view, for `ds_view_hide_screen_shake` (#1745).
//!
//! `V_CalcRefdef` (`client.dll+0x4fb65`..`+0x4fc32`, the Half-Life SDK's
//! code, the same file in both installs) lowers the eye after the body steps
//! up: while on the ground and below a body that went up, the eye's height
//! (`oldz`) climbs at 150 units a second, never more than 18 under the body;
//! anything else (in the air, level, going down, `ref_params_s.smoothing`
//! set) puts it back on the body. It keeps `oldz` and the time it last ran
//! (`client.dll+0x197574`, `+0x196cc0`) only while it runs, which is only on
//! the player's own living view: while he is dead or spectates, both stand
//! still, so the first frame after a respawn sees seconds gone by and draws
//! no smoothing.
//!
//! First person on a teammate (`g_iUser1` 4) counts as his own living view
//! here: the client runs the same code on the body it follows, so
//! `ref_params_s` holds the watched player's body, health and view height,
//! and the eye stands on that body with this smoothing. Measured on 969
//! recorded frames of `solifotw-m00cat1` and `solifotw-bud` watched that way
//! outside shakes: the smoothing worked out on the watched body is a median 0
//! and at most 0.32 units off the recorded eye (#2456). The recorded frames
//! ([`RecordedFrames`], read out of the file) take a frame with `health > 0`,
//! not spectating and no intermission; the rendered frames ([`carry`]) also
//! leave out the other spectator cameras, whose mode is read live. The two
//! differ on real frames: 121,406 recorded frames outside shakes in the 38
//! demos below have `health > 0` with the eye more than 8 units off the body.
//! Measured at the 1,055 changes to a living view outside shakes, the
//! recorded path draws what the recorder's eye shows at 1,053; at 2
//! (`solifotw-gaul1` 6:30:02, `solifotw-purdy2` 21:40:10) it draws 7.7 under
//! an eye that does not dip.
//!
//! While a shake runs, `screen_effects::unshake` rebuilds the recorded eye
//! from the recorded body, and the height it needs is this smoothing. The
//! live `V_CalcRefdef`'s cannot stand in for it: it runs on the live body,
//! which steps, ducks and leaves the ground on other frames than the
//! recorded one, so a step would draw as a jump and a duck tap's hop as a
//! glide (#1745).
//!
//! The recorded eye already holds the recorder's smoothing on every frame,
//! but shaken; the body does not. So [`RecordedFrames`] runs the client's
//! own code on every recorded frame of the demo, as the recorder's client
//! did (`crate::lookahead` reads them out of the file), and a rendered frame
//! looks its two recorded frames up and blends them as the demo player
//! blends the body ([`RecordedFrames::at`]). Rendered frames alone are not
//! enough: the demo player hands over the body blended between two recorded
//! frames, with the later one's time and `onground`, so a body that drops
//! and steps up within one or two recorded frames (a crouch ending on a
//! step, a landing at the foot of one) never shows its low point: worked
//! out on the rendered frames, the step draws 8-10 units too high for 4
//! frames (`ktps9w9-m00cat-clinic-m2-harr-allies`, 5:16:02 on the viewdemo
//! bar). Until the demo has been read, or where it can't be, [`carry`] runs
//! the same code on the rendered frames instead.
//!
//! The two players hand over the frame differently ([`Player`]). Under
//! `viewdemo` the body is on the line to the frame whose time comes with it.
//! Under `playdemo` it trails: the engine (pre-Anniversary `hw.dll+0xd340`,
//! 25th Anniversary `+0x198eb0`) copies the newest view it has read, its time
//! and `onground` included, then blends the eye, the body and the view height
//! between the two views around its clock less 0.02 s, out of the last 31. So
//! the body is a few recorded frames behind the time beside it, and a lookup
//! next to that time alone missed many of the renders of a moving recorder
//! (#1765).
//!
//! Checked over 38 POV demos from 25 players (the 36 `solifotw-*` demos,
//! `ktps9w9-m00cat-clinic-m2-harr-allies` and `wsod25_grp2_h1_stealth`,
//! `analysis/examples/shake_step_probe.rs`, which builds this file in):
//! - against the recorded eye outside shakes, on the 251,070 recorded frames
//!   where either has an offset, a median error of 0-0.6 units a demo and a
//!   p95 of 0.9-4.8; 2,465 frames (1%) are more than 4 units off, which in
//!   the ones looked at (`solifotw-stamp2`) are landings and steps on a
//!   client frame the demo didn't keep (the client smoothed from a lower
//!   body than the last recorded one);
//! - as the hook draws it (`--hook`, rendered frames inside shake windows at
//!   30, 60, 120 and 300 a second, the body blended as the demo player
//!   blends it), against this same code run on the recorded frames: 0
//!   misses of more than 4 units at any rate from [`RecordedFrames`], which
//!   shows the lookup and the blend are right (the bullet above is what
//!   shows the code matches the recorder). [`carry`] on the rendered frames
//!   missed 66, 18, 19 and 23 times (in 9-12 demos), 1, 3, 6 and 7 respawns
//!   among them, before it drew the way into a spawn on the body (#1760).
//!
//! In water (`waterlevel` 2 or more) the client also moves the eye by a
//! water offset (`client.dll+0x4f545`..`+0x4f6a6`), which is not worked out
//! here: `screen_effects::correction` keeps the live view's height there,
//! which carries it. The 38 demos have 8 living frames in water, none inside
//! a shake, and the offset was 0 on all 8.

/// How fast the eye climbs after a step up, in units a second
/// (`client.dll+0x4fbbb`).
const SPEED: f32 = 150.0;
/// The most the eye trails the body by (`client.dll+0x4fbeb`).
const MAX: f32 = 18.0;
/// The furthest a rendered body may sit off the line between its two
/// recorded frames and still be blended from them, in units: further is
/// another moment of the demo with the same time.
const OFF_THE_LINE: f32 = 1.0;
/// Two recorded bodies closer than this tell no blend.
const STILL: f32 = 1e-3;
/// How far `playdemo` draws behind its clock, in seconds (pre-Anniversary
/// `hw.dll+0xd43a`, 25th Anniversary `+0x199025`).
const PLAYDEMO_TRAILS_BY: f32 = 0.02;
/// How many of the views it has read `playdemo` keeps to blend between
/// (`hw.dll+0xd45c`, `+0x199059`).
const PLAYDEMO_KEEPS: usize = 31;
/// Two places whose distances from the body are this close, in units, are
/// told apart by their time instead.
const AS_NEAR: f32 = 0.02;
/// The most recorded frames [`RecordedFrames`] keeps: 2 million is 48 MB at
/// 24 bytes a frame, over 6 hours of demo at the 88 frames a second the 38
/// demos below average (they keep 107,893 to 149,791 each). Past it the
/// later frames are not kept and their lookups draw [`carry`]'s answer, so
/// a demo of days at 250 frames a second can't ask the 32-bit game for one
/// block of hundreds of MB.
const MAX_FRAMES: usize = 2_000_000;

/// One recorded view, as the smoothing reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sample {
    /// The client time (`ref_params_s.time`), in seconds.
    pub time: f32,
    /// Where the body is (`simorg`).
    pub body: [f32; 3],
    /// The recorded eye's height under where it would stand (`vieworg -
    /// simorg - viewheight - 1/32`, z): the smoothing, plus any shake.
    pub eye_below: f32,
    pub onground: bool,
    /// The view is the recorder's own living eye: not dead, spectating or
    /// in an intermission.
    pub own_eye: bool,
    /// `ref_params_s.smoothing`, which turns the smoothing off.
    pub smoothing: bool,
}

/// The smoothing's own state, as the recorder's client kept it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stair {
    /// The eye's height (`oldz`).
    pub oldz: f32,
    /// The client time it was last worked out at, in seconds.
    pub time: f32,
}

/// The recorder's state read off a recorded view with no shake in it: the
/// eye's height under the body, when it is one the smoothing could give
/// (else on the body, as after a fall, a duck or a death).
pub(crate) fn read(sample: &Sample) -> Stair {
    let below = if (-MAX..=0.0).contains(&sample.eye_below) {
        sample.eye_below
    } else {
        0.0
    };
    Stair {
        oldz: sample.body[2] + below,
        time: sample.time,
    }
}

/// One run of the client's smoothing on a view: the new state and the eye's
/// offset from the body (0 or below).
pub(crate) fn step(state: Stair, sample: &Sample) -> (Stair, f32) {
    let z = sample.body[2];
    let time = sample.time;
    // Written so a NaN takes the `else`: it would stay in the state for good.
    if !sample.smoothing && sample.onground && z - state.oldz > 0.0 {
        let elapsed = (time - state.time).max(0.0);
        let oldz = (state.oldz + elapsed * SPEED).min(z).max(z - MAX);
        (Stair { oldz, time }, oldz - z)
    } else {
        (Stair { oldz: z, time }, 0.0)
    }
}

/// Where a rendered frame stands against the recorder's last respawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Life {
    /// Alive, and at least two recorded frames past the respawn.
    Settled,
    /// Not the recorder's own living eye.
    Away,
    /// On the first living recorded frame, whose client time this is.
    Spawning(f32),
}

/// The smoothing as [`carry`] keeps it from one rendered frame to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Carried {
    pub stair: Stair,
    life: Life,
}

impl Carried {
    /// The smoothing at `stair`, with no respawn on its way.
    pub(crate) const fn new(stair: Stair) -> Self {
        let life = Life::Settled;
        Self { stair, life }
    }
}

impl Life {
    /// Whether this frame's body is still on its way to the spawn, and where
    /// the next frame stands. The demo player blends the body from the last
    /// dead frame to the first living one and hands it over with the living
    /// one's time, so every render with that time is on the way; the first
    /// render of the next recorded time has the spawn's height, and the state
    /// is still at the last blend's.
    fn next(self, time: f32) -> (bool, Self) {
        match self {
            Self::Settled => (false, Self::Settled),
            Self::Away => (true, Self::Spawning(time)),
            Self::Spawning(at) if at == time => (true, self),
            Self::Spawning(_) => (true, Self::Settled),
        }
    }
}

/// What a rendered frame does with the state when the recorded frames are
/// not to hand: the new state and the offset to draw. `same_demo` is false
/// after a seek, a restart or another demo; `shaking` is true while a shake
/// is being taken out (so the recorded eye is shaken).
///
/// Outside a shake the state is read off the recorded eye, which is the
/// recorder's; inside one it is carried on as the client carries it. A view
/// that is not the recorder's own living eye leaves it alone, as the
/// client's own smoothing stands still then, and the way into the spawn
/// ([`Life::next`]) counts as on the body: worked out from there, a respawn
/// inside a shake started up to 18 units low (#1760).
pub(crate) fn carry(
    was: Carried,
    sample: &Sample,
    same_demo: bool,
    shaking: bool,
) -> (Carried, f32) {
    if !sample.own_eye {
        let stair = if same_demo { was.stair } else { read(sample) };
        let life = Life::Away;
        return (Carried { stair, life }, 0.0);
    }
    if !same_demo {
        return (Carried::new(read(sample)), 0.0);
    }
    let (into_the_spawn, life) = was.life.next(sample.time);
    let (stair, drawn) = if into_the_spawn {
        let on_the_body = Stair {
            oldz: sample.body[2],
            time: sample.time,
        };
        (on_the_body, 0.0)
    } else if shaking {
        step(was.stair, sample)
    } else {
        (read(sample), 0.0)
    };
    (Carried { stair, life }, drawn)
}

/// Which of the engine's two demo players hands over the recorded view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Player {
    /// `viewdemo`: the body is between the frame its time names and a
    /// neighbour.
    Viewdemo,
    /// `playdemo`: the body trails that frame ([`PLAYDEMO_TRAILS_BY`]).
    Playdemo,
}

/// One recorded frame and the offset the recorder's client drew on it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    time: f32,
    body: [f32; 3],
    stair: f32,
}

/// A demo's recorded frames, in file order, each with the stair smoothing
/// the recorder's client drew on it. [`Self::finish`] once the last is in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecordedFrames {
    frames: Vec<Drawn>,
    /// `frames`' indices in the order of their time, for [`Self::at`]: the
    /// client clock is not in file order through a whole demo (it starts
    /// over in some, `solifotw-bewton`, where a lookup in file order misses
    /// nearly every frame).
    by_time: Vec<u32>,
    /// The client's state after the last frame pushed; `None` before the
    /// first living one.
    state: Option<Stair>,
    /// The most frames kept ([`MAX_FRAMES`]).
    ceiling: usize,
    /// Set once a frame could not be kept: the ceiling was reached or the
    /// room for it could not be had. No later frame is kept.
    full: bool,
}

impl Default for RecordedFrames {
    fn default() -> Self {
        Self::with_ceiling(MAX_FRAMES)
    }
}

impl RecordedFrames {
    fn with_ceiling(ceiling: usize) -> Self {
        Self {
            frames: Vec::new(),
            by_time: Vec::new(),
            state: None,
            ceiling,
            full: false,
        }
    }

    /// Runs the client's smoothing on the next recorded frame and keeps the
    /// result. A frame that is not the recorder's own living eye keeps 0 and
    /// leaves the state where it was, as the client does.
    ///
    /// Frames before the first living one are not kept: nothing is drawn
    /// from them, and an HLTV demo, whose views are never a living
    /// recorder's, keeps none (60,810 frames, 1.4 MB, in a 33-minute half).
    /// Nor is a frame whose time is not a number, which no lookup can find
    /// and which would sort among the others unpredictably.
    pub(crate) fn push(&mut self, sample: &Sample) {
        if self.full || !sample.time.is_finite() || (self.frames.is_empty() && !sample.own_eye) {
            return;
        }
        // The room is asked for before it is used: a failed allocation in
        // the game's process would end the game.
        let room = self.frames.len() < self.ceiling && self.frames.try_reserve(1).is_ok();
        self.keep(sample, room);
    }

    /// Keeps `sample` when there is `room` for it. Once a frame could not
    /// be kept no later one is, even when room is found again: a frame after
    /// the gap would be blended with one that is not its neighbour.
    fn keep(&mut self, sample: &Sample, room: bool) {
        if !room {
            self.full = true;
            return;
        }
        let stair = match (self.state, sample.own_eye) {
            (_, false) => 0.0,
            (None, true) => {
                let state = read(sample);
                self.state = Some(state);
                state.oldz - sample.body[2]
            }
            (Some(state), true) => {
                let (state, stair) = step(state, sample);
                self.state = Some(state);
                stair
            }
        };
        self.frames.push(Drawn {
            time: sample.time,
            body: sample.body,
            stair,
        });
    }

    /// The next frames start a directory entry of their own (the loading
    /// one's end, a new playback stretch): the first living one is read off
    /// its recorded eye, as the first of the demo is, rather than carried
    /// on from frames the demo player never plays into it (carried on from
    /// the LOADING entry's last frame, the first playback frame of
    /// `solifotw-stamp2` draws -18).
    pub(crate) fn new_segment(&mut self) {
        self.state = None;
    }

    /// Sorts the frames by time for [`Self::at`], which finds nothing
    /// before. When the room for the sort can't be had, keeps nothing, so
    /// every lookup draws [`carry`]'s answer.
    ///
    /// The frames keep the room they were read into (at most twice what
    /// they use, about 2 MB for the 38 demos above): giving it back
    /// (`shrink_to_fit`) may move them, and that allocation can't be asked
    /// for first, so a failure would end the game.
    pub(crate) fn finish(&mut self) {
        let mut by_time: Vec<u32> = Vec::new();
        if by_time.try_reserve_exact(self.frames.len()).is_err() {
            self.frames = Vec::new();
            return;
        }
        // The ceiling keeps the count far under `u32::MAX`.
        by_time.extend((0..self.frames.len()).filter_map(|i| u32::try_from(i).ok()));
        // Unstable needs no room of its own; the index keeps equal times in
        // file order.
        by_time
            .sort_unstable_by(|a, b| self.time_of(*a).total_cmp(&self.time_of(*b)).then(a.cmp(b)));
        self.by_time = by_time;
    }

    fn time_of(&self, index: u32) -> f32 {
        self.frame(index).map_or(f32::NAN, |f| f.time)
    }

    fn frame(&self, index: u32) -> Option<&Drawn> {
        self.frames.get(usize::try_from(index).ok()?)
    }

    pub(crate) fn len(&self) -> usize {
        self.frames.len()
    }

    /// The bytes it holds.
    pub(crate) fn bytes(&self) -> usize {
        self.frames.capacity() * std::mem::size_of::<Drawn>()
            + self.by_time.capacity() * std::mem::size_of::<u32>()
    }

    /// The offset the recorder's client drew at a rendered frame: `time` is
    /// the client time `player` handed over (one recorded frame's), `body`
    /// the body it blended between two recorded frames near that one. Blends
    /// the two frames' offsets by how far along the body is, as the demo
    /// player blends the eye. `None` when no recorded frame has that time or
    /// the body is on no line near it, so the caller works it out itself.
    pub(crate) fn at(&self, time: f32, body: [f32; 3], player: Player) -> Option<f32> {
        let first = self.by_time.partition_point(|i| self.time_of(*i) < time);
        let mut best: Option<Place> = None;
        for index in self.by_time.get(first..)? {
            // A NaN time ends the loop too.
            if self.time_of(*index) != time {
                break;
            }
            let i = usize::try_from(*index).ok()?;
            let found = match player {
                Player::Viewdemo => self.beside(i, body),
                Player::Playdemo => self.behind(i, body),
            };
            if let Some(place) = found
                && best.is_none_or(|b| place.off < b.off)
            {
                best = Some(place);
            }
        }
        best.map(|place| place.stair)
    }

    /// `body`'s place on the line to frame `i` or from it.
    fn beside(&self, i: usize, body: [f32; 3]) -> Option<Place> {
        let to = i.checked_sub(1).and_then(|p| self.pair(p));
        [to, self.pair(i)]
            .into_iter()
            .flatten()
            .map(|(a, b)| blend(a, b, body))
            .filter(|place| place.off <= OFF_THE_LINE)
            .min_by(|x, y| x.off.total_cmp(&y.off))
    }

    /// `body`'s place on the recorded path up to frame `i`, the newest one
    /// `playdemo` had read. A body that stands still is on many lines at
    /// once, while the eye may still be climbing: then it is the place whose
    /// time is where `playdemo`'s clock draws.
    fn behind(&self, i: usize, body: [f32; 3]) -> Option<Place> {
        let drawn_at = self.playdemo_draws_at(i)?;
        let places = || {
            (i.saturating_sub(PLAYDEMO_KEEPS - 1)..i)
                .filter_map(|p| self.pair(p))
                .map(|(a, b)| blend_at(a, b, body, drawn_at))
                .filter(|place| place.off <= OFF_THE_LINE)
        };
        let nearest = places().map(|place| place.off).min_by(f32::total_cmp)?;
        places()
            .filter(|place| place.off <= nearest + AS_NEAR)
            .min_by(|x, y| x.away.total_cmp(&y.away))
    }

    /// The client time `playdemo` draws at while frame `i` is the newest it
    /// has read. Its clock is somewhere between that frame and the next,
    /// taken as half way.
    fn playdemo_draws_at(&self, i: usize) -> Option<f32> {
        let newest = self.frames.get(i)?.time;
        let gap = self
            .frames
            .get(i + 1)
            .map_or(0.0, |next| next.time - newest)
            .clamp(0.0, PLAYDEMO_TRAILS_BY);
        Some(newest + gap / 2.0 - PLAYDEMO_TRAILS_BY)
    }

    /// Frame `p` and the one after it.
    fn pair(&self, p: usize) -> Option<(&Drawn, &Drawn)> {
        Some((self.frames.get(p)?, self.frames.get(p + 1)?))
    }

    /// Every kept frame as (time, body, offset drawn), in file order.
    #[cfg(test)]
    pub(crate) fn drawn(&self) -> impl Iterator<Item = (f32, [f32; 3], f32)> + '_ {
        self.frames.iter().map(|f| (f.time, f.body, f.stair))
    }
}

/// A place on the recorded path a rendered body may be at.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// How far the body sits off the path there, in units.
    off: f32,
    /// How far its time is from the one asked for, in seconds.
    away: f32,
    /// The offset the recorder's client drew there.
    stair: f32,
}

/// Where `body` sits on the line from `a` to `b`. Two bodies at one place
/// give `b`'s offset, the frame the demo player is moving to.
fn blend(a: &Drawn, b: &Drawn, body: [f32; 3]) -> Place {
    blend_at(a, b, body, b.time)
}

/// [`blend`], with `time` deciding between two bodies at one place.
fn blend_at(a: &Drawn, b: &Drawn, body: [f32; 3], time: f32) -> Place {
    let along = [0, 1, 2].map(|i| b.body[i] - a.body[i]);
    let length = dot(along, along);
    let took = b.time - a.time;
    let f = if length > STILL * STILL {
        let rel = [0, 1, 2].map(|i| body[i] - a.body[i]);
        dot(rel, along) / length
    } else if took > 0.0 {
        (time - a.time) / took
    } else {
        1.0
    };
    let f = f.clamp(0.0, 1.0);
    let on_line = [0, 1, 2].map(|i| a.body[i] + along[i] * f);
    Place {
        off: distance(on_line, body),
        away: (a.time + took * f - time).abs(),
        stair: a.stair + (b.stair - a.stair) * f,
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [0, 1, 2].map(|i| a[i] - b[i]);
    dot(d, d).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A living recorder on the ground with the body at height `z` and the
    /// eye `below` under where it would stand, at client time `time`.
    fn at(z: f32, below: f32, time: f32) -> Sample {
        Sample {
            time,
            body: [0.0, 0.0, z],
            eye_below: below,
            onground: true,
            own_eye: true,
            smoothing: false,
        }
    }

    fn in_the_air(z: f32, time: f32) -> Sample {
        Sample {
            onground: false,
            ..at(z, 0.0, time)
        }
    }

    fn dead(z: f32, time: f32) -> Sample {
        Sample {
            own_eye: false,
            onground: false,
            ..at(z, 0.0, time)
        }
    }

    fn close(got: f32, want: f32, within: f32) {
        assert!((got - want).abs() <= within, "{got} {want}");
    }

    #[test]
    fn a_step_up_is_smoothed_as_the_recorders_client_smoothed_it() {
        // ktps9w9-m00cat-clinic-m2-harr-allies, 5:13:35 on the viewdemo bar:
        // level at -347.97, then a 16-unit step; the recorded client times
        // and the recorded eye under the body on each frame after the step.
        let times = [
            313.3286, 313.3427, 313.3549, 313.365, 313.3711, 313.3862, 313.3973, 313.4074,
            313.4135, 313.4276, 313.4398,
        ];
        let recorded = [
            -13.69, -12.12, -10.56, -9.69, -7.43, -5.69, -4.12, -3.31, -1.15, 0.0,
        ];
        let mut state = read(&at(-347.97, 0.0, times[0]));
        for (time, want) in times[1..].iter().zip(recorded) {
            let (next, below) = step(state, &at(-331.97, 0.0, *time));
            close(below, want, 0.25);
            state = next;
        }
    }

    #[test]
    fn a_big_step_trails_by_at_most_18() {
        let state = read(&at(0.0, 0.0, 1.0));
        let (_, below) = step(state, &at(30.0, 0.0, 1.01));
        close(below, -18.0, 1e-4);
    }

    #[test]
    fn a_hop_off_the_ground_is_not_smoothed() {
        // A duck tap: the body goes up 18 and leaves the ground the same
        // frame (wsod25_grp2_h1_stealth, 30:48:43), so the eye goes with it.
        let state = read(&at(244.0, 0.0, 5.0));
        let (state, below) = step(state, &in_the_air(262.0, 5.02));
        assert_eq!(below, 0.0);
        // And lands without any either: going down is never smoothed.
        let (_, below) = step(state, &at(244.0, 0.0, 5.3));
        assert_eq!(below, 0.0);
    }

    #[test]
    fn the_smoothing_flag_turns_it_off() {
        let state = read(&at(0.0, 0.0, 1.0));
        let flagged = Sample {
            smoothing: true,
            ..at(16.0, 0.0, 1.01)
        };
        let (state, below) = step(state, &flagged);
        assert!(below == 0.0 && state.oldz == 16.0, "{below} {state:?}");
    }

    #[test]
    fn a_step_after_standing_still_counts_only_the_last_frame() {
        // Level for 5 s: every frame stores its time, so the step a frame
        // later trails by the full step less one frame's climb, not by 0.
        let mut state = read(&at(0.0, 0.0, 0.0));
        for i in 1..=500 {
            (state, _) = step(state, &at(0.0, 0.0, i as f32 * 0.01));
        }
        let (_, below) = step(state, &at(16.0, 0.0, 5.01));
        close(below, -16.0 + 0.01 * SPEED, 1e-3);
    }

    #[test]
    fn the_state_is_read_off_a_recorded_step() {
        let state = read(&at(-332.0, -9.69, 7.0));
        close(state.oldz, -341.69, 1e-3);
        assert_eq!(state.time, 7.0);
        // Carries on from there.
        let (_, below) = step(state, &at(-332.0, 0.0, 7.03));
        close(below, -5.19, 1e-3);
        // An eye above the body, or further under it than a step leaves it,
        // is something else: the body.
        assert_eq!(read(&at(10.0, 5.0, 1.0)).oldz, 10.0);
        assert_eq!(read(&at(10.0, -22.0, 1.0)).oldz, 10.0);
    }

    #[test]
    fn a_clock_that_steps_back_or_a_nan_does_no_harm() {
        // The client clock settles back a little now and then.
        let state = Stair {
            oldz: -16.0,
            time: 3.0,
        };
        let (state, below) = step(state, &at(0.0, 0.0, 2.9));
        close(below, -16.0, 1e-4);
        assert_eq!(state.time, 2.9);
        let mut broken = at(0.0, 0.0, 3.0);
        broken.body[2] = f32::NAN;
        let (_, below) = step(state, &broken);
        assert_eq!(below, 0.0);
        let nan = Stair {
            oldz: f32::NAN,
            time: 2.99,
        };
        let (state, below) = step(nan, &at(0.0, 0.0, 3.0));
        assert!(below == 0.0 && state.oldz == 0.0);
    }

    #[test]
    fn carry_follows_the_recorded_eye_outside_a_shake_and_works_it_out_inside() {
        let start = Carried::new(read(&at(0.0, 0.0, 1.0)));
        // Outside: read off the recorded eye, nothing drawn.
        let (state, drawn) = carry(start, &at(16.0, -14.0, 1.01), true, false);
        assert_eq!(drawn, 0.0);
        close(state.stair.oldz, 2.0, 1e-4);
        // Inside: carried on from there.
        let (state, drawn) = carry(state, &at(16.0, 0.0, 1.03), true, true);
        close(drawn, -14.0 + 0.02 * SPEED, 1e-3);
        close(state.stair.oldz, 16.0 - 14.0 + 0.02 * SPEED, 1e-3);
        assert_eq!(state.stair.time, 1.03);
    }

    #[test]
    fn carry_reads_the_frame_again_after_a_seek() {
        let old = Stair {
            oldz: -500.0,
            time: 90.0,
        };
        let (state, drawn) = carry(Carried::new(old), &at(40.0, -6.0, 3.0), false, true);
        assert_eq!(drawn, 0.0);
        close(state.stair.oldz, 34.0, 1e-4);
        assert_eq!(state.stair.time, 3.0);
    }

    #[test]
    fn a_respawn_inside_a_shake_is_not_smoothed() {
        // solifotw-m00cat1, 24:01:88: alive, dead for 2 s at -43.97 off the
        // ground inside a shake, then the spawn at 116.03 on the ground.
        let alive = at(100.0, 0.0, 10.0);
        let (mut state, _) = carry(Carried::new(read(&alive)), &alive, true, true);
        for i in 1..200 {
            let (next, drawn) = carry(state, &dead(-43.97, 10.0 + i as f32 * 0.01), true, true);
            assert_eq!(drawn, 0.0);
            state = next;
        }
        let (_, drawn) = carry(state, &at(116.03, 0.0, 12.007), true, true);
        assert_eq!(drawn, 0.0, "the client's smoothing stood still for 2 s");
    }

    #[test]
    fn the_blend_into_a_respawn_is_not_smoothed() {
        // The demo player's renders between the last dead frame (-43.97) and
        // the first living one (116.03), all with the living one's time and
        // `onground`, then between that and the next recorded frame.
        let (mut state, _) = carry(
            Carried::new(read(&at(-43.97, 0.0, 12.0))),
            &dead(-43.97, 12.0),
            true,
            true,
        );
        for z in [-20.0, 36.0, 90.0, 110.0] {
            let (next, drawn) = carry(state, &at(z, 0.0, 12.007), true, true);
            assert_eq!(drawn, 0.0, "{z}");
            state = next;
        }
        let (state, drawn) = carry(state, &at(116.03, 0.0, 12.02), true, true);
        assert_eq!(drawn, 0.0, "the first render past the spawn frame");
        let (state, drawn) = carry(state, &at(116.03, 0.0, 12.02), true, true);
        assert_eq!(drawn, 0.0);
        // From there a step up is a step up again.
        let (_, drawn) = carry(state, &at(132.03, 0.0, 12.03), true, true);
        close(drawn, -16.0 + 0.01 * SPEED, 1e-3);
    }

    #[test]
    fn a_respawn_just_before_a_shake_is_not_smoothed_either() {
        let (state, _) = carry(
            Carried::new(read(&at(0.0, 0.0, 5.0))),
            &dead(0.0, 5.0),
            true,
            false,
        );
        let (state, _) = carry(state, &at(40.0, -9.0, 5.01), true, false);
        let (_, drawn) = carry(state, &at(100.0, 0.0, 5.01), true, true);
        assert_eq!(drawn, 0.0);
    }

    /// The crouch that ends on a step (ktps9w9-m00cat-clinic-m2-harr-allies,
    /// 5:16:02 on the viewdemo bar): the body drops 18 as the crouch ends,
    /// then steps up 12 on the next recorded frame, then stands.
    fn crouch_then_step() -> RecordedFrames {
        let mut frames = RecordedFrames::default();
        for (time, z) in [
            (315.9926, -110.97),
            (315.9986, -110.97),
            (316.0127, -128.97),
            (316.0239, -116.97),
            (316.035, -116.97),
            (316.041, -116.97),
            (316.0552, -116.97),
            (316.0663, -116.97),
            (316.0775, -116.97),
            (316.0836, -116.97),
            (316.0977, -116.97),
            (316.1088, -116.97),
        ] {
            frames.push(&at(z, 0.0, time));
        }
        frames.finish();
        frames
    }

    #[test]
    fn every_recorded_frame_gets_the_clients_smoothing() {
        let frames = crouch_then_step();
        let drawn: Vec<f32> = frames.frames.iter().map(|f| f.stair).collect();
        let want = [
            0.0, 0.0, 0.0, -10.32, -8.655, -7.755, -5.625, -3.96, -2.28, -1.365, 0.0, 0.0,
        ];
        for (got, want) in drawn.iter().zip(want) {
            close(*got, want, 0.02);
        }
    }

    #[test]
    fn a_rendered_frame_between_the_drop_and_the_step_blends_them() {
        // The demo player hands over the step frame's time with the body a
        // third of the way up from the low point.
        let frames = crouch_then_step();
        let stair = frames
            .at(316.0239, [0.0, 0.0, -124.97], Player::Viewdemo)
            .unwrap();
        close(stair, -10.32 / 3.0, 0.02);
        // On the step frame itself, all of it: what 60 rendered frames a
        // second miss when they work it out from the blended body alone.
        close(
            frames
                .at(316.0239, [0.0, 0.0, -116.97], Player::Viewdemo)
                .unwrap(),
            -10.32,
            0.02,
        );
        // A render that has the frame's time but sits on neither line
        // through it is not this moment.
        assert!(
            frames
                .at(316.0239, [0.0, 0.0, -90.0], Player::Viewdemo)
                .is_none()
        );
        // A time no recorded frame has.
        assert!(
            frames
                .at(316.024, [0.0, 0.0, -116.97], Player::Viewdemo)
                .is_none()
        );
    }

    /// What `playdemo` hands over at clock `clock` (client time): the newest
    /// frame's time, and the body and the client's offset blended between the
    /// two frames around `clock` less [`PLAYDEMO_TRAILS_BY`].
    fn playdemo_view(frames: &RecordedFrames, clock: f32) -> (f32, [f32; 3], f32) {
        let newest = frames.frames.iter().rfind(|f| f.time <= clock).unwrap();
        let target = clock - PLAYDEMO_TRAILS_BY;
        let after = frames.frames.iter().position(|f| f.time >= target).unwrap();
        let (a, b) = (&frames.frames[after - 1], &frames.frames[after]);
        let f = (target - a.time) / (b.time - a.time);
        let lerp = |x: f32, y: f32| x + (y - x) * f;
        let body = [0, 1, 2].map(|i| lerp(a.body[i], b.body[i]));
        (newest.time, body, lerp(a.stair, b.stair))
    }

    #[test]
    fn a_playdemo_body_behind_its_time_is_found() {
        // Running at 300 units a second along a curve, 88 frames a second,
        // over a 12-unit step.
        let mut frames = RecordedFrames::default();
        for i in 0..60 {
            let time = 5.0 + i as f32 / 88.0;
            let angle = i as f32 * 0.05;
            frames.push(&Sample {
                body: [
                    68.0 * angle.cos(),
                    68.0 * angle.sin(),
                    if i < 30 { 0.0 } else { 12.0 },
                ],
                ..at(0.0, 0.0, time)
            });
        }
        frames.finish();
        let mut missed_beside = 0;
        for render in 0..30 {
            let clock = 5.1 + render as f32 / 60.0;
            let (time, body, want) = playdemo_view(&frames, clock);
            close(frames.at(time, body, Player::Playdemo).unwrap(), want, 0.05);
            missed_beside += usize::from(frames.at(time, body, Player::Viewdemo).is_none());
        }
        // Next to the time alone, about half are not found: the flicker.
        assert!(missed_beside > 10, "{missed_beside}");
    }

    #[test]
    fn a_playdemo_body_that_stands_is_placed_by_its_time() {
        // The crouch that ends on a step: the body stands from 316.0239 on
        // while the eye climbs. Placed by the newest frame it would be up to
        // 5 units too high.
        let frames = crouch_then_step();
        for clock in [316.056, 316.066, 316.072, 316.083] {
            let (time, body, want) = playdemo_view(&frames, clock);
            close(frames.at(time, body, Player::Playdemo).unwrap(), want, 1.0);
        }
    }

    #[test]
    fn a_playdemo_body_too_far_from_its_time_is_not_found() {
        let mut frames = RecordedFrames::default();
        for i in 0..80 {
            frames.push(&Sample {
                body: [i as f32 * 4.0, 0.0, 0.0],
                ..at(0.0, 0.0, 1.0 + i as f32 * 0.01)
            });
        }
        frames.finish();
        let newest = frames.frames[60].time;
        let there = |i: f32| frames.at(newest, [i * 4.0, 0.0, 0.0], Player::Playdemo);
        assert!(there(30.0).is_some() && there(60.0).is_some());
        // Older than the views `playdemo` keeps, or not read yet.
        assert!(there(28.0).is_none() && there(62.0).is_none());
    }

    #[test]
    fn the_glide_moves_on_every_rendered_frame() {
        // Two renders handed the same recorded time, the body blended a
        // little further along each: two offsets, not one.
        let mut frames = RecordedFrames::default();
        frames.push(&at(0.0, 0.0, 1.0));
        frames.push(&at(16.0, 0.0, 1.01));
        frames.push(&at(16.0, 0.0, 1.02));
        frames.push(&in_the_air(26.0, 1.03));
        frames.finish();
        let a = frames.at(1.03, [0.0, 0.0, 18.0], Player::Viewdemo).unwrap();
        let b = frames.at(1.03, [0.0, 0.0, 22.0], Player::Viewdemo).unwrap();
        assert!(b > a, "{a} {b}");
    }

    #[test]
    fn frames_before_the_first_living_one_are_not_kept() {
        let mut frames = RecordedFrames::default();
        frames.push(&dead(0.0, 1.0));
        frames.push(&dead(0.0, 1.01));
        assert_eq!(frames.len(), 0);
        frames.push(&at(0.0, 0.0, 1.02));
        frames.push(&dead(0.0, 1.03));
        assert_eq!(frames.len(), 2);
    }

    #[test]
    fn a_respawn_in_the_recorded_frames_is_not_smoothed() {
        let mut frames = RecordedFrames::default();
        frames.push(&at(100.0, 0.0, 10.0));
        for i in 1..200 {
            frames.push(&dead(-43.97, 10.0 + i as f32 * 0.01));
        }
        frames.push(&at(116.03, 0.0, 12.007));
        frames.finish();
        assert_eq!(
            frames.at(12.007, [0.0, 0.0, 116.03], Player::Viewdemo),
            Some(0.0)
        );
        assert_eq!(frames.len(), 201);
    }

    #[test]
    fn a_clock_that_starts_over_is_still_found() {
        // Two stretches whose clocks overlap, as in solifotw-bewton.
        let mut frames = RecordedFrames::default();
        for (time, z) in [(50.0, 0.0), (50.01, 16.0), (50.02, 16.0)] {
            frames.push(&at(z, 0.0, time));
        }
        for (time, z) in [(10.0, 200.0), (10.01, 200.0), (50.01, 300.0)] {
            frames.push(&at(z, 0.0, time));
        }
        // Before `finish`, nothing: the caller works it out itself.
        let unsorted = frames.clone();
        assert!(
            frames
                .at(50.01, [0.0, 0.0, 16.0], Player::Viewdemo)
                .is_none()
        );
        frames.finish();
        close(
            frames
                .at(50.01, [0.0, 0.0, 16.0], Player::Viewdemo)
                .unwrap(),
            -16.0 + 0.01 * SPEED,
            1e-3,
        );
        // The clock went back, so no time passed for the climb (as the
        // client clamps it): the 184-unit rise trails by 18, then climbs.
        close(
            frames
                .at(10.01, [0.0, 0.0, 200.0], Player::Viewdemo)
                .unwrap(),
            -18.0 + 0.01 * SPEED,
            1e-3,
        );
        // The same time later in the file, at the body there.
        assert!(
            frames
                .at(50.01, [0.0, 0.0, 300.0], Player::Viewdemo)
                .is_some()
        );
        assert!(
            unsorted
                .at(10.01, [0.0, 0.0, 200.0], Player::Viewdemo)
                .is_none()
        );
    }

    #[test]
    fn a_new_segment_starts_from_its_own_recorded_eye() {
        let mut frames = RecordedFrames::default();
        frames.push(&at(0.0, 0.0, 1.0));
        frames.new_segment();
        // The next entry's clock starts where the last one's ended: carried
        // on, the 52-unit rise with no time passed would trail by 18.
        frames.push(&at(52.0, 0.0, 1.0));
        frames.push(&at(52.0, -7.0, 1.01));
        frames.finish();
        assert_eq!(
            frames.at(1.0, [0.0, 0.0, 52.0], Player::Viewdemo),
            Some(0.0)
        );
    }

    #[test]
    fn a_frame_with_no_moving_neighbour_gives_its_own() {
        let mut frames = RecordedFrames::default();
        frames.push(&at(0.0, 0.0, 1.0));
        frames.push(&at(16.0, 0.0, 1.01));
        frames.push(&at(16.0, 0.0, 1.02));
        frames.push(&at(16.0, 0.0, 1.03));
        frames.finish();
        close(
            frames.at(1.02, [0.0, 0.0, 16.0], Player::Viewdemo).unwrap(),
            -16.0 + 0.02 * SPEED,
            1e-3,
        );
        assert!(
            frames
                .at(f32::NAN, [0.0, 0.0, 16.0], Player::Viewdemo)
                .is_none()
        );
    }

    #[test]
    fn a_table_past_its_ceiling_keeps_no_more_frames() {
        let mut frames = RecordedFrames::with_ceiling(3);
        for i in 0..6 {
            frames.push(&at(i as f32 * 16.0, 0.0, 1.0 + i as f32 * 0.01));
        }
        assert_eq!(frames.len(), 3);
        frames.finish();
        // The kept frames are still found, the ones past them are not.
        close(
            frames.at(1.01, [0.0, 0.0, 16.0], Player::Viewdemo).unwrap(),
            -16.0 + 0.01 * SPEED,
            1e-3,
        );
        assert!(
            frames
                .at(1.04, [0.0, 0.0, 64.0], Player::Viewdemo)
                .is_none()
        );
        // The default ceiling is the one the module documents.
        assert_eq!(RecordedFrames::default().ceiling, MAX_FRAMES);
        assert_eq!(MAX_FRAMES, 2_000_000);
    }

    #[test]
    fn after_one_frame_could_not_be_kept_no_later_one_is() {
        let mut frames = RecordedFrames::default();
        for i in 0..3 {
            frames.push(&at(0.0, 0.0, 1.0 + i as f32 * 0.01));
        }
        // The room for the fourth could not be had; for the fifth it could.
        frames.keep(&at(0.0, 0.0, 1.03), false);
        frames.push(&at(0.0, 0.0, 1.04));
        assert_eq!(frames.len(), 3);
    }

    #[test]
    fn finish_does_not_move_the_frames() {
        let mut frames = RecordedFrames::default();
        for i in 0..5 {
            frames.push(&at(0.0, 0.0, 1.0 + i as f32 * 0.01));
        }
        let room = frames.frames.capacity();
        assert!(room > frames.len(), "the test needs room to spare");
        frames.finish();
        assert_eq!(frames.frames.capacity(), room);
    }

    #[test]
    fn of_two_equally_near_frames_with_one_time_the_earlier_in_the_file_wins() {
        // Stretches whose clocks all repeat 1.01 on a 16-unit step: the
        // first climbed for 0.01 s to it, every later one's clock went back,
        // so it trails by the whole step. Enough of them that an unstable
        // sort without the file-order tie-break mixes them up.
        let mut frames = RecordedFrames::default();
        frames.push(&at(0.0, 0.0, 1.0));
        frames.push(&at(16.0, 0.0, 1.01));
        for k in 0..60 {
            frames.new_segment();
            frames.push(&at(0.0, 0.0, 2.0 + k as f32));
            frames.push(&at(16.0, 0.0, 1.01));
        }
        frames.finish();
        close(
            frames.at(1.01, [0.0, 0.0, 16.0], Player::Viewdemo).unwrap(),
            -16.0 + 0.01 * SPEED,
            1e-3,
        );
    }

    #[test]
    fn a_frame_with_no_time_is_not_kept_and_hides_no_other() {
        for nan in [f32::NAN, -f32::NAN] {
            let mut frames = RecordedFrames::default();
            frames.push(&at(0.0, 0.0, 1.0));
            frames.push(&at(0.0, 0.0, nan));
            frames.push(&at(16.0, 0.0, 1.01));
            frames.push(&at(16.0, 0.0, 1.02));
            assert_eq!(frames.len(), 3);
            frames.finish();
            for (time, z) in [(1.0, 0.0), (1.01, 16.0), (1.02, 16.0)] {
                assert!(
                    frames.at(time, [0.0, 0.0, z], Player::Viewdemo).is_some(),
                    "{nan} {time}"
                );
            }
        }
    }

    #[test]
    fn a_short_death_then_a_spawn_higher_up_is_smoothed_in_the_recorded_frames() {
        // As `carry` does: dead for 0.05 s, the state stands still, and the
        // spawn 30 higher trails by the most.
        let mut frames = RecordedFrames::default();
        frames.push(&at(0.0, 0.0, 20.0));
        frames.push(&dead(-40.0, 20.03));
        frames.push(&at(30.0, 0.0, 20.05));
        frames.finish();
        close(
            frames
                .at(20.05, [0.0, 0.0, 30.0], Player::Viewdemo)
                .unwrap(),
            -18.0,
            1e-4,
        );
    }

    #[test]
    fn the_first_living_frame_draws_its_own_recorded_eye() {
        let mut frames = RecordedFrames::default();
        frames.push(&dead(0.0, 0.99));
        frames.push(&at(50.0, -7.0, 1.0));
        // The next a step sideways, so the two lines through it differ.
        let mut next = at(50.0, 0.0, 1.01);
        next.body[0] = 10.0;
        frames.push(&next);
        frames.finish();
        // With no frame before it, found through the pair with the next.
        close(
            frames.at(1.0, [0.0, 0.0, 50.0], Player::Viewdemo).unwrap(),
            -7.0,
            1e-4,
        );
        // And the next climbs on from there.
        close(
            frames
                .at(1.01, [10.0, 0.0, 50.0], Player::Viewdemo)
                .unwrap(),
            -7.0 + 0.01 * SPEED,
            1e-3,
        );
    }

    #[test]
    fn a_lone_frame_gives_nothing() {
        // No neighbour to blend with: the caller works it out itself.
        let mut frames = RecordedFrames::default();
        frames.push(&at(0.0, -5.0, 1.0));
        frames.finish();
        assert!(frames.at(1.0, [0.0, 0.0, 0.0], Player::Viewdemo).is_none());
    }

    #[test]
    fn of_two_frames_with_one_time_the_nearer_line_wins() {
        let mut frames = RecordedFrames::default();
        // The first stretch: a 16-unit step at 1.01.
        for (time, z) in [(1.0, 0.0), (1.01, 16.0), (1.02, 16.0)] {
            frames.push(&at(z, 0.0, time));
        }
        // A later stretch whose clock repeats 1.01 standing at 16.6, level.
        frames.new_segment();
        for (time, z) in [(2.0, 16.6), (1.01, 16.6)] {
            frames.push(&at(z, 0.0, time));
        }
        frames.finish();
        // 0.5 off the first stretch's lines, 0.1 off the second's: the
        // second's level 0, not the first's step.
        assert_eq!(
            frames.at(1.01, [0.0, 0.0, 16.5], Player::Viewdemo),
            Some(0.0)
        );
        // Half a unit off the only line through it is still that moment.
        close(
            frames.at(1.02, [0.5, 0.0, 16.0], Player::Viewdemo).unwrap(),
            -16.0 + 0.02 * SPEED,
            1e-3,
        );
    }
}
