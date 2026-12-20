//! `-ds_crash_test`: crashes the game on purpose at the main menu, so the
//! crash recorder's `CRASH:` block and its dump (`crash.rs`,
//! `crash_dump.rs`) can be seen working on an install.
//!
//! A real crash can't be called up when wanted. This is a launch option,
//! not a console command, because a demo's console commands and a server's
//! `stufftext` reach every registered command and neither may end the
//! viewer's game; neither can set a launch option. Studio never adds it, so
//! only a game started by hand with it (`goldsrc-hooks/README.md`'s HLAE
//! launch line) ever crashes this way. Even then it waits for the main menu
//! (no demo playing, no level loaded) for [`MENU_FRAMES`] frames, so the log
//! shows a normal start first, then writes one line saying the crash is on
//! purpose, then writes through a null pointer on the engine thread.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// The launch option that asks for the crash.
pub const LAUNCH_OPTION: &str = "-ds_crash_test";

/// Frames at the main menu before the crash: a few seconds of a normal
/// start in the log first.
const MENU_FRAMES: u32 = 300;

/// Frames counted at the menu so far; past [`MENU_FRAMES`] once it has run.
static FRAMES: AtomicU32 = AtomicU32::new(0);

/// Whether `command_line` holds [`LAUNCH_OPTION`] as a word of its own.
fn has_launch_option(command_line: &str) -> bool {
    command_line
        .split_whitespace()
        .any(|word| word.eq_ignore_ascii_case(LAUNCH_OPTION))
}

/// Whether the game was started with [`LAUNCH_OPTION`]. Read once.
fn launched_with_option() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let words: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        has_launch_option(&words.join(" "))
    })
}

/// Whether this frame is the one to crash on: started with the option, at
/// the menu, and the menu has been up for `frames` frames.
fn crash_now(launch_option: bool, at_menu: bool, frames: u32) -> bool {
    launch_option && at_menu && frames == MENU_FRAMES
}

/// Counts menu frames and crashes on the [`MENU_FRAMES`]th. Called every
/// frame on the engine thread by `commands::poll`; after the option is
/// found missing, one atomic load and one cached read.
pub fn poll() {
    let launch_option = launched_with_option();
    if FRAMES.load(Ordering::Relaxed) > MENU_FRAMES || !launch_option {
        return;
    }
    let at_menu = !crate::engine::playing_demo() && crate::map_text::level_name().is_none();
    let frames = if at_menu {
        FRAMES.fetch_add(1, Ordering::Relaxed) + 1
    } else {
        FRAMES.store(0, Ordering::Relaxed);
        0
    };
    if !crash_now(launch_option, at_menu, frames) {
        return;
    }
    unsafe {
        crate::debug::report(&format!(
            "{LAUNCH_OPTION}: crashing the game on purpose at the main menu, to check the crash \
             report and its dump"
        ))
    };
    // Safety: deliberately not. A write through null is the access violation
    // the crash recorder exists for; the game's own filter then ends it.
    unsafe { std::ptr::write_volatile(std::ptr::null_mut::<u32>(), 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_option_is_found_only_as_a_word_of_its_own() {
        assert!(has_launch_option("-game dod -ds_crash_test +map x"));
        assert!(has_launch_option("-DS_CRASH_TEST"));
        assert!(!has_launch_option("-game dod -ds_crash_tests"));
        assert!(!has_launch_option("+ds_crash_test_x"));
    }

    #[test]
    fn it_crashes_only_with_the_option_at_the_menu_once() {
        assert!(crash_now(true, true, MENU_FRAMES));
        assert!(!crash_now(false, true, MENU_FRAMES));
        assert!(!crash_now(true, false, MENU_FRAMES));
        assert!(!crash_now(true, true, MENU_FRAMES - 1));
        assert!(!crash_now(true, true, MENU_FRAMES + 1));
    }
}
