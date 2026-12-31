//! Drops `spec_mode` while no map is loaded (#1965).
//!
//! `spec_mode` is a command of `client.dll`. With no map loaded it could crash
//! the game before `map_name_guard`: `access violation at client.dll+0x888a9`,
//! writing past the top of the stack. The command updates the spectator
//! panel, which takes the map's base name without checking for an empty one
//! (`map_name_guard` stops that for every way in). Seen with the command typed
//! at the menu after a demo stopped loading (#1958) and after an HLTV demo and
//! `stopdemo`; at a fresh menu it doesn't crash.
//!
//! So this wraps the command's node through [`cmd_list`] and hands it on
//! only while the engine has a level name ([`crate::map_text::level_name`]).
//! Without one the command does nothing, with a console line and a hook log
//! line saying why: a camera has nothing to look at then.
//!
//! Every route goes through the node: typed, bound, a `.cfg`, a demo's own
//! commands, and the hook's and Studio's own camera lines. Those only run
//! once a demo is playing or a seek has landed (`demo_seek`, `review`, the
//! Streaks tab, the batch schedule); `forcehltv_now` also sends its line
//! again until the camera holds.
//!
//! The client registers the command when it starts, which can be after this
//! DLL installs its commands, so [`poll`] keeps looking for a while, as the
//! review lock's wrap does.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::cmd_list;

/// The command this guards.
pub const NAME: &str = "spec_mode";

/// The handler beneath the guard: the client's, or another wrapper's.
static REAL: AtomicUsize = AtomicUsize::new(0);
/// Frames until the next look for the command, while it isn't wrapped.
static NEXT_LOOK: AtomicU32 = AtomicU32::new(0);
/// Looks left before the wrap gives up and says so.
static LOOKS_LEFT: AtomicU32 = AtomicU32::new(LOOKS);
/// Every 30 frames for a few minutes, as `review_lock::console` looks.
const LOOK_EVERY: u32 = 30;
const LOOKS: u32 = 600;

/// What a dropped `spec_mode` prints to the console.
pub const NOTE: &str = "spec_mode does nothing until a map is loaded (there is nothing to look at)";

/// Whether `spec_mode` may run with the engine's level name `level`: only
/// with a map loaded. An empty name is no map.
pub fn allowed(level: Option<&str>) -> bool {
    level.is_some_and(|name| !name.trim().is_empty())
}

/// Wraps the command if the client has registered it. Called once engfuncs
/// are captured; [`poll`] retries.
pub fn install() {
    if try_wrap() {
        LOOKS_LEFT.store(0, Ordering::Relaxed);
        unsafe { crate::debug::report("spec_mode_guard: wrapped spec_mode (#1965)") };
    }
}

fn try_wrap() -> bool {
    let mut wrapped = false;
    cmd_list::for_each(|found, entry| {
        if found.eq_ignore_ascii_case(NAME.as_bytes()) {
            wrapped = cmd_list::wrap(entry, &REAL, guarded);
        }
    });
    wrapped && REAL.load(Ordering::Relaxed) != 0
}

/// Looks for the command every [`LOOK_EVERY`] frames until it is wrapped, and
/// says so once if it never turns up.
pub fn poll() {
    if LOOKS_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let next = NEXT_LOOK.load(Ordering::Relaxed);
    if next > 0 {
        NEXT_LOOK.store(next - 1, Ordering::Relaxed);
        return;
    }
    NEXT_LOOK.store(LOOK_EVERY, Ordering::Relaxed);
    if try_wrap() {
        LOOKS_LEFT.store(0, Ordering::Relaxed);
        unsafe { crate::debug::report("spec_mode_guard: wrapped spec_mode (#1965)") };
    } else if LOOKS_LEFT.fetch_sub(1, Ordering::Relaxed) == 1 {
        unsafe {
            crate::debug::report(
                "spec_mode_guard: spec_mode was never registered, so it is not guarded (#1965)",
            )
        };
    }
}

/// `spec_mode` runs through here.
unsafe extern "C" fn guarded() {
    let level = crate::map_text::level_name();
    if !allowed(level.as_deref()) {
        crate::commands::console_notice(&format!("{NOTE}\n"));
        unsafe {
            crate::debug::report(&format!(
                "spec_mode_guard: dropped \"{}\" with no map loaded (#1965)",
                cmd_list::argv().join(" ")
            ))
        };
        return;
    }
    unsafe { cmd_list::call_real(&REAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_mode_runs_only_with_a_map_loaded() {
        assert!(allowed(Some("maps/dod_solitude2.bsp")));
        assert!(!allowed(None));
        assert!(!allowed(Some("")));
        assert!(!allowed(Some("   ")));
    }

    #[test]
    fn the_note_names_the_command_and_why() {
        assert!(NOTE.starts_with(NAME));
        assert!(NOTE.contains("map"));
        assert!(!NOTE.contains("crash"), "map_name_guard stops that one");
    }
}
