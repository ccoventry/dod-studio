//! A POV demo's recorded `+map` and `+mapzoom` presses do nothing during
//! playback, so they can't change the viewer's `_cl_minimap` (#1441).
//!
//! ## What went wrong
//!
//! DoD's `+map` (`IN_MapDown`, client.dll `+0x3c110`) presses the `in_map`
//! button and calls `CHudDoDMap::HandleMapButton` (`+0x2f520`), which cycles
//! `_cl_minimap`: 0 → 1 (full map) → 2 (minimap, with `cl_dmsmallmap 1`) → 0.
//! It is the only code in client.dll that writes the cvar (`SetMinimapState`,
//! `+0x22910`). A POV demo records the recorder's presses as `ConsoleCommand`
//! frames and playback runs them again in the viewer's game, so the viewer's
//! `_cl_minimap` ends wherever the recorder's presses leave it, and stays
//! there for every later demo of the session: it is an ordinary cvar.
//!
//! In stock POV playback the map itself never draws (the engine cancels its
//! second render view, #897; `ds_hud_overview_in_pov 1` lets it through), so
//! nothing shows the change except its side effects.
//! At 1, the full map: `ShouldDrawCrossHair` returns false, and
//! `CObjectiveIcons::Draw` puts each flag at its spot on the (undrawn) map, so
//! the flag row is gone but for one icon in the corner. At 2 the kill feed
//! moves down under the minimap's place.
//!
//! A capture batch made it worse. A stepped seek drops the commands each step
//! replays but the engine still runs one a frame between polls
//! (`filtered_commands`), so of three presses the seek crosses, any number
//! may run. In the WSOD25 batch of 2026-11-14 (POST), seeking across
//! `wsod25_grp1_h2_dyelife`'s three `+map` presses (1:51:25-1:59:54) left
//! the full map on, and every clip from there to the end of the batch, eight
//! of them, had no crosshair and no flag row.
//!
//! ## The fix
//!
//! `+map` and `+mapzoom` are wrapped through the engine's command list
//! ([`crate::cmd_list`]); while a POV demo plays the wrapper drops them,
//! whoever pressed them: a press the demo replays and one of the viewer's own
//! run the same command. With `ds_hud_overview_in_pov 1` too, typing
//! `_cl_minimap` still picks the map.
//! `-map` and `-mapzoom` only let go of a button and pass as before. Live
//! play and HLTV demos, where the map draws, are unchanged. A `_cl_minimap`
//! the viewer set themselves stays as they set it.
//!
//! Its own switch, [`NAME`], off by default: a recorder's presses change the
//! HUD as they did in stock playback, and every change to a demo's picture is
//! opt-in (#1822). The wrappers are in either way and read the cvar at each
//! press, so it can be switched mid-demo. `GOLDSRC_HOOKS_POV_MAP_KEYS=0`
//! leaves the commands unwrapped for the session, whatever the cvar says.
//!
//! The cvar is archived, so a value left by an earlier session (or by live
//! play) comes back with config.cfg, and with `+map` dropped nothing in a POV
//! demo can cycle it back. The game's files are the user's, so the hook never
//! writes it: when a POV demo starts with `_cl_minimap` not 0, it says so in
//! the hook log and the console, naming `_cl_minimap 0` as the way out. With
//! `ds_hud_overview_in_pov 1` it says nothing: the map is there to see.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::cmd_list::{self, call_real, wrap};
use crate::names::console_name;
use crate::setting::Setting;

/// The switch: 1 ignores a POV demo's `+map` and `+mapzoom` presses.
pub const NAME: &str = console_name!("hud_ignore_pov_map_keys");

/// The cvar, or its default (off) when it could not be registered.
pub static SETTING: Setting = Setting::new(NAME, false);

/// Whether to wrap at all: `GOLDSRC_HOOKS_POV_MAP_KEYS=0` turns it off for
/// the session, whatever [`SETTING`] says.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// client.dll's own handlers, called by the wrappers outside POV playback.
static REAL_MAP: AtomicUsize = AtomicUsize::new(0);
static REAL_MAPZOOM: AtomicUsize = AtomicUsize::new(0);
static WRAPPED: AtomicBool = AtomicBool::new(false);

/// How many more frames `poll` looks for the commands: client.dll registers
/// them in its input setup, which can come after `commands::install`.
static RETRIES_LEFT: AtomicU32 = AtomicU32::new(600);

/// Presses dropped this session; only the first few are logged.
static DROPPED: AtomicU32 = AtomicU32::new(0);
const LOGGED_DROPS: u32 = 5;

/// Whether a POV demo was playing on the last poll, to see one start.
static WAS_POV: AtomicBool = AtomicBool::new(false);

/// Runs every frame on the engine's thread: warns when a POV demo starts
/// with the map left on, and wraps the commands once they exist.
pub fn poll() {
    warn_on_pov_start();
    poll_wrap();
}

fn warn_on_pov_start() {
    let pov = crate::anim_fix::pov_demo_playing();
    if WAS_POV.swap(pov, Ordering::Relaxed) || !pov {
        return;
    }
    let Some(engfuncs) = crate::engine::engfuncs() else {
        return;
    };
    let value = unsafe { (engfuncs.pfn_get_cvar_float)(c"_cl_minimap".as_ptr()) };
    if crate::overview_in_pov::SETTING.on() {
        return;
    }
    if let Some(line) = stuck_map_warning(value, SETTING.on()) {
        unsafe { crate::debug::report(&format!("pov_map_keys: {line}")) };
        crate::commands::console_notice(&format!("{line}\n"));
    }
}

/// The warning for a POV demo starting with `_cl_minimap` at `value`, or
/// None when the map is off. `ignoring` is [`SETTING`]: while it is off the
/// warning also names it, since the recorder's presses can set the map again.
fn stuck_map_warning(value: f32, ignoring: bool) -> Option<String> {
    if value == 0.0 {
        return None;
    }
    let which = if value == 1.0 {
        "the full map: no crosshair and no flag row"
    } else {
        "the minimap: the kill feed sits lower"
    };
    let keep = if ignoring {
        String::new()
    } else {
        format!(", and {NAME} 1 to stop the recorder's +map presses changing it")
    };
    Some(format!(
        "_cl_minimap is {value} ({which}), and the map doesn't draw in a POV demo. Type _cl_minimap 0 to put the HUD back{keep}, or {} 1 to show the map (#1441)",
        crate::overview_in_pov::NAME
    ))
}

/// Wraps the commands once they exist; a no-op once done or given up.
fn poll_wrap() {
    if RETRIES_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    if !ENABLED.load(Ordering::Relaxed) {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
        unsafe {
            crate::debug::report(
                "pov_map_keys: off (GOLDSRC_HOOKS_POV_MAP_KEYS=0) -- a POV demo's +map presses change _cl_minimap (#1441)",
            )
        };
        return;
    }
    if try_wrap() {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
        unsafe {
            crate::debug::report(
                "pov_map_keys: wrapped +map and +mapzoom -- with ds_hud_ignore_pov_map_keys 1 they do nothing while a POV demo plays, so a recorder's presses can't hide the crosshair and flags (#1441)",
            )
        };
    } else if RETRIES_LEFT.fetch_sub(1, Ordering::Relaxed) == 1 {
        unsafe {
            crate::debug::report(
                "pov_map_keys: no +map command in the engine's command list -- a POV demo's +map presses still change _cl_minimap",
            )
        };
    }
}

fn try_wrap() -> bool {
    if WRAPPED.load(Ordering::Relaxed) {
        return true;
    }
    let mut found_map = false;
    let mut found_zoom = false;
    let listed = cmd_list::for_each(|name, entry| {
        if name.eq_ignore_ascii_case(b"+map") {
            found_map |= wrap(entry, &REAL_MAP, wrapped_map);
        } else if name.eq_ignore_ascii_case(b"+mapzoom") {
            found_zoom |= wrap(entry, &REAL_MAPZOOM, wrapped_mapzoom);
        }
    });
    let done = listed && found_map && found_zoom;
    if done {
        WRAPPED.store(true, Ordering::Relaxed);
    }
    done
}

/// Whether a press goes through: anywhere but a POV demo's playback with
/// [`SETTING`] on.
fn lets_through(pov_demo_playing: bool, ignoring: bool) -> bool {
    !(pov_demo_playing && ignoring)
}

fn press(real: &AtomicUsize, name: &str) {
    if lets_through(crate::anim_fix::pov_demo_playing(), SETTING.on()) {
        unsafe { call_real(real) };
        return;
    }
    let n = DROPPED.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= LOGGED_DROPS {
        unsafe {
            crate::debug::report(&format!(
                "pov_map_keys: dropped {name} during POV playback ({n} so far{}); {NAME} is 1",
                if n == LOGGED_DROPS {
                    ", no more logged"
                } else {
                    ""
                }
            ))
        };
    }
}

unsafe extern "C" fn wrapped_map() {
    press(&REAL_MAP, "+map");
}

unsafe extern "C" fn wrapped_mapzoom() {
    press(&REAL_MAPZOOM, "+mapzoom");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_go_through_outside_pov_playback() {
        assert!(lets_through(false, true));
        assert!(lets_through(false, false));
    }

    #[test]
    fn presses_are_dropped_while_a_pov_demo_plays_with_the_setting_on() {
        assert!(!lets_through(true, true));
    }

    /// #1822: off, the default, a POV demo's presses go through as stock.
    #[test]
    fn presses_go_through_with_the_setting_off() {
        assert!(lets_through(true, false));
        assert!(!SETTING.fallback.load(Ordering::Relaxed), "off by default");
    }

    #[test]
    fn no_warning_while_the_map_is_off() {
        assert_eq!(stuck_map_warning(0.0, false), None);
        assert_eq!(stuck_map_warning(0.0, true), None);
    }

    #[test]
    fn a_map_left_on_is_named_with_the_way_out() {
        let full = stuck_map_warning(1.0, true).unwrap();
        assert!(full.contains("full map") && full.contains("_cl_minimap 0"));
        assert!(!full.contains(NAME));
        let mini = stuck_map_warning(2.0, true).unwrap();
        assert!(mini.contains("minimap") && mini.contains("_cl_minimap 0"));
        assert!(mini.contains("ds_hud_overview_in_pov 1 to show the map"));
        // With the setting off, the presses can set it again: name the switch.
        assert!(stuck_map_warning(1.0, false).unwrap().contains(NAME));
    }
}
