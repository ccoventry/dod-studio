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
//! step, a landing at the foot of one) never shows its low point, and the
//! step drew 8-10 units too high for 4 frames (`ktps9w9-m00cat-clinic-m2-
//! harr-allies`, 5:16:02 on the viewdemo bar). Until the demo has been read,
//! or where it can't be, [`carry`] runs the same code on the rendered frames
//! instead.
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
//!   30, 60, 120 and 300 a second), against the client's own run on the
//!   recorded frames: 0 misses of more than 4 units at any rate from
//!   [`RecordedFrames`], where the rendered frames alone miss 70, 21, 19 and
//!   23 times (in 9-12 demos), the respawns among them.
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

/// What a rendered frame does with the state when the recorded frames are
/// not to hand: the new state and the offset to draw. `same_demo` is false
/// after a seek, a restart or another demo; `shaking` is true while a shake
/// is being taken out (so the recorded eye is shaken).
///
/// Outside a shake the state is read off the recorded eye, which is the
/// recorder's; inside one it is carried on as the client carries it. A view
/// that is not the recorder's own living eye leaves it alone, as the
/// client's own smoothing stands still then: a respawn inside a shake then
/// sees the time since the death and draws no dip.
pub(crate) fn carry(state: Stair, sample: &Sample, same_demo: bool, shaking: bool) -> (Stair, f32) {
    if !same_demo {
        return (read(sample), 0.0);
    }
    if !sample.own_eye {
        return (state, 0.0);
    }
    if shaking {
        step(state, sample)
    } else {
        (read(sample), 0.0)
    }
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
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RecordedFrames {
    frames: Vec<Drawn>,
    /// `frames`' indices in the order of their time, for [`Self::at`]: the
    /// client clock is not in file order through a whole demo (it starts
    /// over in some, `solifotw-bewton`, where nearly every lookup by file
    /// order failed).
    by_time: Vec<u32>,
    /// The client's state after the last frame pushed; `None` before the
    /// first living one.
    state: Option<Stair>,
}

impl RecordedFrames {
    /// Runs the client's smoothing on the next recorded frame and keeps the
    /// result. A frame that is not the recorder's own living eye keeps 0 and
    /// leaves the state where it was, as the client does.
    ///
    /// Frames before the first living one are not kept: nothing is drawn
    /// from them, and an HLTV demo, whose views are never a living
    /// recorder's, keeps none (60,810 frames, 1.4 MB, in a 33-minute half).
    pub(crate) fn push(&mut self, sample: &Sample) {
        if self.frames.is_empty() && !sample.own_eye {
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
    /// on from frames the demo player never plays into it (the LOADING
    /// entry's last frame gave the first playback frame -18 in
    /// `solifotw-stamp2`).
    pub(crate) fn new_segment(&mut self) {
        self.state = None;
    }

    /// Sorts the frames by time for [`Self::at`], which finds nothing
    /// before, and gives back the room they were read into. A demo past
    /// `u32::MAX` frames (years of it) keeps only the frames that fit.
    pub(crate) fn finish(&mut self) {
        self.frames.truncate(u32::MAX as usize);
        self.frames.shrink_to_fit();
        let mut by_time: Vec<u32> = (0..self.frames.len())
            .filter_map(|i| u32::try_from(i).ok())
            .collect();
        by_time.sort_by(|a, b| self.time_of(*a).total_cmp(&self.time_of(*b)));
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
    /// the client time the demo player handed over (one recorded frame's
    /// under `viewdemo`, a time between two under `playdemo`), `body` the
    /// body it blended between that frame and a neighbour. Blends
    /// the two frames' offsets by how far along the body is, as the demo
    /// player blends the eye. `None` when the body is on no line between the
    /// recorded frames at that time, so the caller works it out itself.
    pub(crate) fn at(&self, time: f32, body: [f32; 3]) -> Option<f32> {
        let first = self.by_time.partition_point(|i| self.time_of(*i) < time);
        let mut best: Option<(f32, f32)> = None;
        for index in self.by_time.get(first..)? {
            let frame = self.frame(*index)?;
            // A NaN time ends the loop too.
            if frame.time != time {
                break;
            }
            let i = usize::try_from(*index).ok()?;
            let pairs = [
                i.checked_sub(1)
                    .and_then(|p| self.frames.get(p))
                    .map(|p| (p, frame)),
                self.frames.get(i + 1).map(|n| (frame, n)),
            ];
            for (a, b) in pairs.into_iter().flatten() {
                let (offset, stair) = blend(a, b, body);
                if offset <= OFF_THE_LINE && best.is_none_or(|(o, _)| offset < o) {
                    best = Some((offset, stair));
                }
            }
            if best.is_none() && distance(frame.body, body) <= OFF_THE_LINE {
                best = Some((0.0, frame.stair));
            }
        }
        if best.is_none() {
            best = self.between(first, time, body);
        }
        best.map(|(_, stair)| stair)
    }

    /// `playdemo`'s clock runs between recorded frames instead of landing
    /// on one: the recorded frame at `first` (the first at or after `time`)
    /// and the one recorded before it, when the clock sits between them.
    fn between(&self, first: usize, time: f32, body: [f32; 3]) -> Option<(f32, f32)> {
        let i = usize::try_from(*self.by_time.get(first)?).ok()?;
        let (a, b) = (self.frames.get(i.checked_sub(1)?)?, self.frames.get(i)?);
        let (offset, stair) = blend(a, b, body);
        (a.time <= time && offset <= OFF_THE_LINE).then_some((offset, stair))
    }
}

/// How far `body` sits off the line from `a` to `b`, and the offset blended
/// by how far along it is. Two bodies at one place give `b`'s, the frame the
/// demo player is moving to.
fn blend(a: &Drawn, b: &Drawn, body: [f32; 3]) -> (f32, f32) {
    let along = [0, 1, 2].map(|i| b.body[i] - a.body[i]);
    let length = dot(along, along);
    if !(length > STILL * STILL) {
        return (distance(b.body, body), b.stair);
    }
    let rel = [0, 1, 2].map(|i| body[i] - a.body[i]);
    let f = (dot(rel, along) / length).clamp(0.0, 1.0);
    let on_line = [0, 1, 2].map(|i| a.body[i] + along[i] * f);
    (distance(on_line, body), a.stair + (b.stair - a.stair) * f)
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
        let start = read(&at(0.0, 0.0, 1.0));
        // Outside: read off the recorded eye, nothing drawn.
        let (state, drawn) = carry(start, &at(16.0, -14.0, 1.01), true, false);
        assert_eq!(drawn, 0.0);
        close(state.oldz, 2.0, 1e-4);
        // Inside: carried on from there.
        let (state, drawn) = carry(state, &at(16.0, 0.0, 1.03), true, true);
        close(drawn, -14.0 + 0.02 * SPEED, 1e-3);
        close(state.oldz, 16.0 - 14.0 + 0.02 * SPEED, 1e-3);
        assert_eq!(state.time, 1.03);
    }

    #[test]
    fn carry_reads_the_frame_again_after_a_seek() {
        let old = Stair {
            oldz: -500.0,
            time: 90.0,
        };
        let (state, drawn) = carry(old, &at(40.0, -6.0, 3.0), false, true);
        assert_eq!(drawn, 0.0);
        close(state.oldz, 34.0, 1e-4);
        assert_eq!(state.time, 3.0);
    }

    #[test]
    fn a_respawn_inside_a_shake_is_not_smoothed() {
        // solifotw-m00cat1, 24:01:88: alive, dead for 2 s at -43.97 off the
        // ground inside a shake, then the spawn at 116.03 on the ground.
        let (mut state, _) = carry(
            read(&at(100.0, 0.0, 10.0)),
            &at(100.0, 0.0, 10.0),
            true,
            true,
        );
        for i in 1..200 {
            let (next, drawn) = carry(state, &dead(-43.97, 10.0 + i as f32 * 0.01), true, true);
            assert_eq!(drawn, 0.0);
            state = next;
        }
        let (_, drawn) = carry(state, &at(116.03, 0.0, 12.007), true, true);
        assert_eq!(drawn, 0.0, "the client's smoothing stood still for 2 s");
        // A death of 0.05 s and a spawn 30 higher is smoothed, as the client
        // does (35 of 1,081 respawns outside shakes start that low).
        let (state, _) = carry(read(&at(0.0, 0.0, 20.0)), &at(0.0, 0.0, 20.0), true, true);
        let (state, _) = carry(state, &dead(-40.0, 20.03), true, true);
        let (_, drawn) = carry(state, &at(30.0, 0.0, 20.05), true, true);
        close(drawn, -18.0, 1e-4);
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
        let stair = frames.at(316.0239, [0.0, 0.0, -124.97]).unwrap();
        close(stair, -10.32 / 3.0, 0.02);
        // On the step frame itself, all of it: what 60 rendered frames a
        // second miss when they work it out from the blended body alone.
        close(
            frames.at(316.0239, [0.0, 0.0, -116.97]).unwrap(),
            -10.32,
            0.02,
        );
        // A render that has the frame's time but sits on neither line
        // through it is not this moment.
        assert!(frames.at(316.0239, [0.0, 0.0, -90.0]).is_none());
        // Before the first recorded frame there is nothing to blend.
        assert!(frames.at(315.9, [0.0, 0.0, -110.97]).is_none());
    }

    #[test]
    fn a_playdemo_clock_between_two_recorded_frames_blends_them() {
        // playdemo hands over its own clock, a time between the low point
        // (316.0127) and the step frame (316.0239), with the body blended
        // a third of the way up.
        let frames = crouch_then_step();
        close(
            frames.at(316.016, [0.0, 0.0, -124.97]).unwrap(),
            -10.32 / 3.0,
            0.02,
        );
        // Between two frames on the step, standing still: the later one's.
        close(
            frames.at(316.03, [0.0, 0.0, -116.97]).unwrap(),
            -8.655,
            0.02,
        );
        // A body on no line between them is not this moment.
        assert!(frames.at(316.016, [0.0, 0.0, -90.0]).is_none());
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
        let a = frames.at(1.03, [0.0, 0.0, 18.0]).unwrap();
        let b = frames.at(1.03, [0.0, 0.0, 22.0]).unwrap();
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
        assert_eq!(frames.at(12.007, [0.0, 0.0, 116.03]), Some(0.0));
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
        assert!(frames.at(50.01, [0.0, 0.0, 16.0]).is_none());
        frames.finish();
        close(
            frames.at(50.01, [0.0, 0.0, 16.0]).unwrap(),
            -16.0 + 0.01 * SPEED,
            1e-3,
        );
        // The clock went back, so no time passed for the climb (as the
        // client clamps it): the 184-unit rise trails by 18, then climbs.
        close(
            frames.at(10.01, [0.0, 0.0, 200.0]).unwrap(),
            -18.0 + 0.01 * SPEED,
            1e-3,
        );
        // The same time later in the file, at the body there.
        assert!(frames.at(50.01, [0.0, 0.0, 300.0]).is_some());
        // A clock before the second stretch is not between its first frame
        // and the first stretch's last, even with the body on that line.
        assert!(frames.at(5.0, [0.0, 0.0, 108.0]).is_none());
        assert!(unsorted.at(10.01, [0.0, 0.0, 200.0]).is_none());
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
        assert_eq!(frames.at(1.0, [0.0, 0.0, 52.0]), Some(0.0));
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
            frames.at(1.02, [0.0, 0.0, 16.0]).unwrap(),
            -16.0 + 0.02 * SPEED,
            1e-3,
        );
        assert!(frames.at(f32::NAN, [0.0, 0.0, 16.0]).is_none());
    }
}
