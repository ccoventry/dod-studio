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
//! the player's own living view: while dead or spectating, both stand
//! still, so the first frame after a respawn sees seconds gone by and draws
//! no smoothing.
//!
//! First person on a teammate (`g_iUser1` 4) counts as a living view of the
//! recorder's own here: the client runs the same code on the body it follows, so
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
//! (#1765). It goes by the clock of the render that read each view, not by
//! the view's own time, so how far behind follows the frame rate: less
//! than 0.02 s plus one rendered frame (36.7 ms at 60 a second, 28.3 at 120).
//! That is from measuring, not read in the code that keeps the views: on both
//! builds, in `ktps9w9-m00cat-clinic-m2-harr-allies`, 95 % of the renders
//! of a moving body were at most 32.8 ms behind at 60 frames a second and
//! 23.1-24.5 ms at 120. The gaps between that demo's frames around 5:16,
//! played through this rule, give 33.6 and 24.7; by the views' own times it
//! would be 19.5 at both.
//!
//! Either way a body that stands doesn't tell where on its path it is, and
//! the eye may still be climbing: guessed from the time alone, the smoothing
//! was up to 5.9 units off for a render or two and could dip
//! (`ktps9w9-m00cat-clinic-m2-harr-allies`, 5:16.95). The recorded eye is
//! blended by the same factor as the body, and it moves with the climb and the
//! shake itself, so the two are looked up together ([`RecordedFrames::at`]).
//! That is read in the code for `playdemo` and taken to hold for `viewdemo`; a
//! render whose eye fits no line goes by the body alone, and
//! `ds_debug_log_view_bob 1` marks it `(body)`. Over `test-fixtures/`' two
//! whole demos, each counted as one shake (`shake_step_probe --hook`, with and
//! without `--playdemo`, `ALWAYS=1`), that leaves no render more than 0.02
//! units off at 30, 60, 120 or 300 frames a second.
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
//!   blends it under `viewdemo`), against this same code run on the recorded
//!   frames: 0 misses of more than 4 units at any rate from
//!   [`RecordedFrames`], which shows the lookup and the blend are right (the
//!   bullet above is what shows the code matches the recorder). [`carry`] on the rendered frames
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
/// The furthest a rendered body and eye may sit off the line together and
/// still tell the place, in units. Both are blended by one factor, so what is
/// left is rounding.
const TOGETHER: f32 = 0.05;
/// Two recorded views closer than this, body and eye, tell no blend.
const STILL: f32 = 1e-3;
/// How far `playdemo` draws behind its clock, in seconds (pre-Anniversary
/// `hw.dll+0xd43a`, 25th Anniversary `+0x199025`). The body is up to one
/// rendered frame further behind the time it names.
const PLAYDEMO_TRAILS_BY: f32 = 0.02;
/// How far the client time between two recorded frames may be from the demo's
/// own, in seconds. `playdemo` blends on the demo's clock and names the
/// client's; at seven recorded respawns the two were up to 3 ms apart.
const CLOCKS_APART: f32 = 0.008;
/// How many of the views it has read `playdemo` keeps to blend between
/// (`hw.dll+0xd45c`, `+0x199059`).
const PLAYDEMO_KEEPS: usize = 31;
/// Two places whose distances from the body are this close, in units, are
/// told apart by their time instead.
const AS_NEAR: f32 = 0.02;
/// [`AS_NEAR`] for the body and the eye together: rounding leaves about 0.001,
/// and a shaken eye's path can pass this close to itself.
const AS_NEAR_SEEN: f32 = 0.005;
/// The most recorded frames [`RecordedFrames`] keeps: 1,048,576 is 38 MB at
/// 36 bytes a frame, over 3 hours of demo at the 88 frames a second the 38
/// demos above average (they keep 107,893 to 149,791 each). A power of two,
/// so the doubling room of the list ends right there. Past it the
/// later frames are not kept and their lookups draw [`carry`]'s answer, so
/// a demo of days at 250 frames a second can't ask the 32-bit game for one
/// block of hundreds of MB.
const MAX_FRAMES: usize = 1 << 20;

/// One recorded view, as the smoothing reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sample {
    /// The client time (`ref_params_s.time`), in seconds.
    pub time: f32,
    /// Where the body is (`simorg`).
    pub body: [f32; 3],
    /// Where the eye is (`vieworg`), shake and all.
    pub eye: [f32; 3],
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
    /// Alive, with the way into the respawn over.
    Settled,
    /// Not the recorder's own living eye.
    Away,
    /// On the way into the first living recorded frame, whose client time
    /// this is ([`on_the_way`]).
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
    /// the next frame stands. Either player blends the body from the last
    /// dead frame to the first living one. `viewdemo` hands it over with the
    /// living one's time, so every render with that time is on the way;
    /// `playdemo` draws behind the time it names, so its renders are on the
    /// way for longer ([`on_the_way`]). The first render past the way has the
    /// spawn's height, and the state is still at the last blend's, so it
    /// counts as on it too.
    fn next(self, time: f32, player: Player) -> (bool, Self) {
        match self {
            Self::Settled => (false, Self::Settled),
            Self::Away => (true, Self::Spawning(time)),
            Self::Spawning(at) if on_the_way(at, time, player) => (true, self),
            Self::Spawning(_) => (true, Self::Settled),
        }
    }
}

/// Whether a render that names `time` may still be blended into the spawn at
/// client time `spawn`.
fn on_the_way(spawn: f32, time: f32, player: Player) -> bool {
    match player {
        Player::Viewdemo => time == spawn,
        // The last render on the way is less than that far past the render
        // that read the spawn, and the next one less than that again.
        Player::Playdemo => time - spawn < 2.0 * PLAYDEMO_TRAILS_BY + CLOCKS_APART,
    }
}

/// What [`carry`] is told about a rendered frame besides its view.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Render {
    pub player: Player,
    /// The clock carries on from the last frame: no seek, restart or other
    /// demo between.
    pub same_demo: bool,
    /// A shake is being taken out, so the recorded eye is shaken.
    pub shaking: bool,
}

/// What a rendered frame does with the state when the recorded frames are
/// not to hand: the new state and the offset to draw.
///
/// Outside a shake the state is read off the recorded eye, which is the
/// recorder's; inside one it is carried on as the client carries it. A view
/// that is not the recorder's own living eye leaves it alone, as the
/// client's own smoothing stands still then, and the way into the spawn
/// ([`Life::next`]) counts as on the body: worked out from there, a respawn
/// inside a shake started up to 18 units low (#1760).
pub(crate) fn carry(was: Carried, sample: &Sample, render: Render) -> (Carried, f32) {
    let Render {
        player,
        same_demo,
        shaking,
    } = render;
    if !sample.own_eye {
        let stair = if same_demo { was.stair } else { read(sample) };
        let life = Life::Away;
        return (Carried { stair, life }, 0.0);
    }
    if !same_demo {
        return (Carried::new(read(sample)), 0.0);
    }
    let (into_the_spawn, life) = was.life.next(sample.time, player);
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

/// What [`RecordedFrames::at`] found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Found {
    /// The offset the recorder's client drew.
    pub stair: f32,
    /// Whether the body and the eye were both on the recorded path, not the
    /// body alone.
    pub by_eye: bool,
}

/// One recorded frame and the offset the recorder's client drew on it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    time: f32,
    body: [f32; 3],
    eye: [f32; 3],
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
    /// recorder's, keeps none (60,810 frames in a 33-minute half).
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
            eye: sample.eye,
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
    /// they use, about 4 MB more for the 38 demos above): giving it back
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
    /// and `eye` the ones it blended between two recorded frames near that
    /// one. Blends the two frames' offsets by how far along both are. `None`
    /// when no recorded frame has that time or the body is on no line near
    /// it, so the caller works it out itself.
    ///
    /// The body alone doesn't tell the place when it stands, and the eye may
    /// still be climbing: the recorded eye does, as it moves with the climb
    /// and with the shake itself. Where the two are on no line together the
    /// body's own place counts, the time deciding for one that stands.
    ///
    /// Of several frames with that time, the first that is as near counts:
    /// only rounding tells them apart then.
    pub(crate) fn at(
        &self,
        time: f32,
        body: [f32; 3],
        eye: [f32; 3],
        player: Player,
    ) -> Option<Found> {
        let first = self.by_time.partition_point(|i| self.time_of(*i) < time);
        // A NaN time matches nothing.
        let same_time = || {
            self.by_time
                .iter()
                .skip(first)
                .take_while(|i| self.time_of(**i) == time)
                .filter_map(|i| usize::try_from(*i).ok())
        };
        let seen = same_time().filter_map(|i| self.seen(i, body, eye, player));
        if let Some(place) = first_nearest(seen, AS_NEAR_SEEN) {
            return Some(Found {
                stair: place.stair,
                by_eye: true,
            });
        }
        let stood = same_time().filter_map(|i| match player {
            Player::Viewdemo => self.beside(i, body),
            Player::Playdemo => self.behind(i, body),
        });
        Some(Found {
            stair: first_nearest(stood, AS_NEAR)?.stair,
            by_eye: false,
        })
    }

    /// The place on the recorded path near frame `i` where the body and the
    /// eye both are.
    fn seen(&self, i: usize, body: [f32; 3], eye: [f32; 3], player: Player) -> Option<Place> {
        let (lines, expected) = match player {
            Player::Viewdemo => (i.saturating_sub(1)..i, self.frames.get(i)?.time),
            Player::Playdemo => (
                i.saturating_sub(PLAYDEMO_KEEPS - 1)..i,
                self.playdemo_draws_at(i)?,
            ),
        };
        let places = || {
            lines
                .clone()
                .filter_map(|p| self.pair(p))
                .map(|(a, b)| blend_at(a, b, body, Some(eye), expected))
                .filter(|place| place.off <= TOGETHER)
        };
        nearest_in_time(places, AS_NEAR_SEEN)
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
                .map(|(a, b)| blend_at(a, b, body, None, drawn_at))
                .filter(|place| place.off <= OFF_THE_LINE)
        };
        nearest_in_time(places, AS_NEAR)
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
    /// How far the body, with the eye where it is asked about, sits off the
    /// path there, in units.
    off: f32,
    /// How far its time is from the one asked for, in seconds.
    away: f32,
    /// The offset the recorder's client drew there.
    stair: f32,
}

/// Where `body` sits on the line from `a` to `b`. Two bodies at one place
/// give `b`'s offset, the frame the demo player is moving to.
fn blend(a: &Drawn, b: &Drawn, body: [f32; 3]) -> Place {
    blend_at(a, b, body, None, b.time)
}

/// [`blend`], with `time` deciding where nothing moves. With an `eye`, both
/// are on the line at one place, and `off` is how far the two are off it.
fn blend_at(a: &Drawn, b: &Drawn, body: [f32; 3], eye: Option<[f32; 3]>, time: f32) -> Place {
    let minus = |x: [f32; 3], y: [f32; 3]| [0, 1, 2].map(|i| x[i] - y[i]);
    // Each as (where on the line it starts, how it moves, where it is).
    let of_body = (a.body, minus(b.body, a.body), body);
    let of_eye = eye.map_or(([0.0; 3], [0.0; 3], [0.0; 3]), |eye| {
        (a.eye, minus(b.eye, a.eye), eye)
    });
    let both = [of_body, of_eye];
    let length: f32 = both.iter().map(|(_, moves, _)| dot(*moves, *moves)).sum();
    let took = b.time - a.time;
    let f = if length > STILL * STILL {
        let along =
            |(from, moves, at): &([f32; 3], [f32; 3], [f32; 3])| dot(minus(*at, *from), *moves);
        both.iter().map(along).sum::<f32>() / length
    } else if took > 0.0 {
        (time - a.time) / took
    } else {
        1.0
    };
    let f = f.clamp(0.0, 1.0);
    let off = both.map(|(from, moves, at)| distance([0, 1, 2].map(|i| from[i] + moves[i] * f), at));
    Place {
        off: off[0].hypot(off[1]),
        away: (a.time + took * f - time).abs(),
        stair: a.stair + (b.stair - a.stair) * f,
    }
}

/// Of the places as near as the nearest, give or take `as_near`, the one
/// nearest the time asked for.
fn nearest_in_time<I: Iterator<Item = Place>>(
    places: impl Fn() -> I,
    as_near: f32,
) -> Option<Place> {
    let nearest = places().map(|place| place.off).min_by(f32::total_cmp)?;
    places()
        .filter(|place| place.off <= nearest + as_near)
        .min_by(|x, y| x.away.total_cmp(&y.away))
}

/// The first of the places as near as the nearest, give or take `as_near`.
fn first_nearest(places: impl Iterator<Item = Place>, as_near: f32) -> Option<Place> {
    places.reduce(|best, place| {
        if place.off + as_near < best.off {
            place
        } else {
            best
        }
    })
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [0, 1, 2].map(|i| a[i] - b[i]);
    dot(d, d).sqrt()
}

#[cfg(test)]
#[path = "stair_smoothing_tests.rs"]
mod tests;
