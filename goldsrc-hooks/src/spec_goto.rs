//! `ds_debug_spec_goto x y z [pitch yaw]`: holds the main view at a spot,
//! for matched screenshots of an HLTV demo.
//!
//! HLAE's `mirv_campath` moves only the drawn view: the engine still culls
//! entities from `cl.simorg`, the spectator's own spot, so water, brush
//! entities and players near the campath camera go missing (the culling is
//! described in `spectator_chase_pvs.rs`, #918). This writes the spot into
//! both `vieworg` and `simorg` after `V_CalcRefdef`, on every main-view frame
//! until `ds_debug_spec_goto off`, so the engine culls from where the camera
//! is. The engine copies `simorg` back into `cl.simorg`, so the next frame's
//! entities are linked from there.
//!
//! Nothing changes until the command is typed, so it is a debug tool, not a
//! setting.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::commands::console_print;
use crate::engine::RefParamsPartial;
use crate::names::console_name;

pub const NAME: &str = console_name!("debug_spec_goto");

/// Whether the view is held.
static HOLD: AtomicBool = AtomicBool::new(false);
/// Whether angles were given with the spot.
static HOLD_ANGLES: AtomicBool = AtomicBool::new(false);
/// x y z pitch yaw, as f32 bits.
static SPOT: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];

/// What a command line asks for.
#[derive(Debug, PartialEq)]
pub enum Request {
    Off,
    Hold([f32; 3], Option<[f32; 2]>),
    Usage,
}

pub fn parse(args: &[String]) -> Request {
    if args.len() == 1 && args[0].eq_ignore_ascii_case("off") {
        return Request::Off;
    }
    let numbers: Option<Vec<f32>> = args
        .iter()
        .map(|a| a.parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect();
    match numbers.as_deref() {
        Some([x, y, z]) => Request::Hold([*x, *y, *z], None),
        Some([x, y, z, pitch, yaw]) => Request::Hold([*x, *y, *z], Some([*pitch, *yaw])),
        _ => Request::Usage,
    }
}

/// `ds_debug_spec_goto`.
pub unsafe extern "C" fn command() {
    let line = match parse(&crate::cmd_list::args()) {
        Request::Off => {
            HOLD.store(false, Ordering::Relaxed);
            format!("{NAME}: off, the view is free again")
        }
        Request::Hold(origin, angles) => {
            for (slot, value) in SPOT.iter().zip(origin) {
                slot.store(value.to_bits(), Ordering::Relaxed);
            }
            if let Some([pitch, yaw]) = angles {
                SPOT[3].store(pitch.to_bits(), Ordering::Relaxed);
                SPOT[4].store(yaw.to_bits(), Ordering::Relaxed);
            }
            HOLD_ANGLES.store(angles.is_some(), Ordering::Relaxed);
            HOLD.store(true, Ordering::Relaxed);
            format!(
                "{NAME}: view held at {:.1} {:.1} {:.1}{}",
                origin[0],
                origin[1],
                origin[2],
                angles.map_or(String::new(), |[p, y]| format!(", pitch {p:.1} yaw {y:.1}"))
            )
        }
        Request::Usage => format!("{NAME} x y z [pitch yaw] | off"),
    };
    console_print(&format!("{line}\n"));
    unsafe { crate::debug::report(&line) };
}

/// Runs after `client.dll`'s own `V_CalcRefdef`, before the view is recorded.
///
/// Safety: `pparams` is the engine's `ref_params_s` for this view, valid for
/// the call, or null.
pub unsafe fn after_calc_refdef(pparams: *mut RefParamsPartial, main_view: bool) {
    if pparams.is_null() || !main_view || !HOLD.load(Ordering::Relaxed) {
        return;
    }
    let spot: Vec<f32> = SPOT
        .iter()
        .map(|a| f32::from_bits(a.load(Ordering::Relaxed)))
        .collect();
    let params = unsafe { &mut *pparams };
    params.vieworg = [spot[0], spot[1], spot[2]];
    params.simorg = params.vieworg;
    if HOLD_ANGLES.load(Ordering::Relaxed) {
        params.viewangles = [spot[3], spot[4], 0.0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_string()).collect()
    }

    #[test]
    fn reads_a_spot_with_or_without_angles() {
        assert_eq!(
            parse(&args(&["1", "-2.5", "3"])),
            Request::Hold([1.0, -2.5, 3.0], None)
        );
        assert_eq!(
            parse(&args(&["1", "2", "3", "25", "270"])),
            Request::Hold([1.0, 2.0, 3.0], Some([25.0, 270.0]))
        );
        assert_eq!(parse(&args(&["OFF"])), Request::Off);
        assert_eq!(parse(&args(&[])), Request::Usage);
        assert_eq!(parse(&args(&["1", "2"])), Request::Usage);
        assert_eq!(parse(&args(&["1", "x", "3"])), Request::Usage);
        assert_eq!(parse(&args(&["1", "nan", "3"])), Request::Usage);
    }
}
