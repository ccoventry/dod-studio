//! The client's stair smoothing, worked out again on a POV demo's recorded
//! view, for `ds_view_hide_screen_shake` (#1745).
//!
//! `V_CalcRefdef` (`client.dll+0x4fb65`..`+0x4fc32`, the Half-Life SDK's
//! code, the same file in both installs) lowers the eye after the body steps
//! up: while on the ground and below a body that went up, the eye's height
//! (`oldz`) climbs at 150 units a second, never more than 18 under the body;
//! anything else (in the air, level, going down) puts it back on the body.
//!
//! While a shake runs, `screen_effects::unshake` rebuilds the recorded eye
//! from the recorded body. It used to take the height from the live
//! `V_CalcRefdef`'s smoothing, but that one runs on the live body, which
//! steps, ducks and leaves the ground on other frames than the recorded
//! one, so a stair step showed as a jump or a slow glide and a duck tap's hop
//! was smoothed away. Run here on the recorded body instead, synced from the
//! recorded eye outside shakes, it gives the step the recorder saw.
//!
//! Checked against the recorded eye outside shakes, synced every 1.1 s (a
//! shake and its tail), over 38 POV demos from 25 players (the 36
//! `solifotw-*` demos, `ktps9w9-m00cat-clinic-m2-harr-allies` and
//! `wsod25_grp2_h1_stealth`, `analysis/examples/shake_step_probe.rs
//! --model`): a median error of 0-0.6 units and a p95 of 1-5 on frames where
//! either has a step offset, against the full step (12-18 units) the live
//! smoothing can be out by. The 1-2 units are a client frame the demo
//! didn't keep.

use crate::pov_live_bob::{NUDGE, View};

/// How fast the eye climbs after a step up, in units a second
/// (`client.dll+0x4fbbb`).
const SPEED: f32 = 150.0;
/// The most the eye trails the body by (`client.dll+0x4fbeb`).
const MAX: f32 = 18.0;

/// The smoothing's own state, as the recorder's client kept it: (`oldz`,
/// the client time it was last worked out at).
pub(crate) type Stair = (f32, f32);

/// The recorder's state read off a recorded view with no shake in it: the
/// eye's height under the body, when it is one the smoothing could give
/// (else on the body, as after a fall, a duck or a death).
pub(crate) fn read(recorded: &View) -> Stair {
    let below = recorded.vieworg[2] - recorded.simorg[2] - recorded.viewheight[2] - NUDGE;
    let below = if (-MAX..=0.0).contains(&below) {
        below
    } else {
        0.0
    };
    (recorded.simorg[2] + below, recorded.time)
}

/// One run of the smoothing on a recorded view: the new state and the eye's
/// offset from the body (0 or below).
pub(crate) fn step((oldz, last): Stair, recorded: &View) -> (Stair, f32) {
    let z = recorded.simorg[2];
    let time = recorded.time;
    // Written so a NaN takes the `else`: it would stay in the state for good.
    // The client also skips it under `ref_params_s.smoothing`, past the end
    // of `View`, which is 0 on every frame of the 38 demos above.
    if recorded.onground != 0 && z - oldz > 0.0 {
        let elapsed = (time - last).max(0.0);
        let oldz = (oldz + elapsed * SPEED).min(z).max(z - MAX);
        ((oldz, time), oldz - z)
    } else {
        ((z, time), 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded view with the body at height `z` and the eye `below` under
    /// where it would stand, at client time `time`.
    fn at(z: f32, below: f32, time: f32, onground: i32) -> View {
        View {
            vieworg: [0.0, 0.0, z + 22.0 + below + NUDGE],
            viewangles: [0.0; 3],
            forward: [1.0, 0.0, 0.0],
            right: [0.0, -1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            frametime: 0.01,
            time,
            intermission: 0,
            paused: 0,
            spectator: 0,
            onground,
            waterlevel: 0,
            simvel: [0.0; 3],
            simorg: [0.0, 0.0, z],
            viewheight: [0.0, 0.0, 22.0],
            idealpitch: 0.0,
            cl_viewangles: [0.0; 3],
            health: 100,
            crosshairangle: [0.0; 3],
            viewsize: 120.0,
            punchangle: [0.0; 3],
            maxclients: 32,
            viewentity: 3,
            playernum: 2,
        }
    }

    #[test]
    fn a_step_up_is_smoothed_as_the_client_smooths_it() {
        // Level at -348, then a 16-unit step (ktps9w9-m00cat-clinic-m2-harr-
        // allies, 5:13:35 on the viewdemo bar: -13.69, -9.69, -4.12, 0 there,
        // a frame each 0.03 s).
        let state = read(&at(-348.0, 0.0, 10.0, 1));
        let (state, a) = step(state, &at(-332.0, 0.0, 10.03, 1));
        let (state, b) = step(state, &at(-332.0, 0.0, 10.06, 1));
        let (state, c) = step(state, &at(-332.0, 0.0, 10.09, 1));
        let (_, d) = step(state, &at(-332.0, 0.0, 10.12, 1));
        for (got, want) in [(a, -11.5), (b, -7.0), (c, -2.5), (d, 0.0)] {
            assert!((got - want).abs() < 1e-3, "{got} {want}");
        }
    }

    #[test]
    fn a_big_step_trails_by_at_most_18() {
        let state = read(&at(0.0, 0.0, 1.0, 1));
        let (_, below) = step(state, &at(30.0, 0.0, 1.01, 1));
        assert!((below + 18.0).abs() < 1e-4, "{below}");
    }

    #[test]
    fn a_hop_off_the_ground_is_not_smoothed() {
        // A duck tap: the body goes up 18 and leaves the ground the same
        // frame (wsod25_grp2_h1_stealth, 30:48:43), so the eye goes with it.
        let state = read(&at(244.0, 0.0, 5.0, 1));
        let (state, below) = step(state, &at(262.0, 0.0, 5.02, 0));
        assert_eq!(below, 0.0);
        // And lands without any either: going down is never smoothed.
        let (_, below) = step(state, &at(244.0, 0.0, 5.3, 1));
        assert_eq!(below, 0.0);
    }

    #[test]
    fn the_state_is_read_off_a_recorded_step() {
        let (oldz, time) = read(&at(-332.0, -9.69, 7.0, 1));
        assert!((oldz - (-341.69)).abs() < 1e-3 && time == 7.0, "{oldz}");
        // Carries on from there.
        let (_, below) = step((oldz, time), &at(-332.0, 0.0, 7.03, 1));
        assert!((below + 5.19).abs() < 1e-3, "{below}");
        // An eye above the body, or further under it than a step leaves it,
        // is something else: the body.
        assert_eq!(read(&at(10.0, 5.0, 1.0, 1)).0, 10.0);
        assert_eq!(read(&at(10.0, -22.0, 1.0, 1)).0, 10.0);
    }

    #[test]
    fn a_clock_that_steps_back_or_a_nan_does_no_harm() {
        // The client clock settles back a little now and then.
        let (state, below) = step((-16.0, 3.0), &at(0.0, 0.0, 2.9, 1));
        assert!((below + 16.0).abs() < 1e-4 && state.1 == 2.9, "{below}");
        let mut broken = at(0.0, 0.0, 3.0, 1);
        broken.simorg[2] = f32::NAN;
        let (_, below) = step((-16.0, 2.99), &broken);
        assert_eq!(below, 0.0);
        let (state, below) = step((f32::NAN, 2.99), &at(0.0, 0.0, 3.0, 1));
        assert!(below == 0.0 && state.0 == 0.0);
    }
}
