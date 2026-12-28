//! Refuses `_restart`, the engine's restart of itself inside the running
//! `hl.exe` (#2353, #2354, #2355).
//!
//! By the strings in `GameUI.dll`, Options > Video ends in it when the player
//! picks another size or renderer: `_setvideomode`, `_setrenderer` and then
//! this. The engine shuts down and starts again in the same process, with
//! this DLL and HLAE's most likely still loaded but their changes gone. Seen
//! in the 2026-12-24 tests, which typed those three commands, every time:
//!
//! - **pre-Anniversary:** the game comes back with no `ds_` and no `mirv_`
//!   command, and nothing says so. `connect_guard` most likely goes with
//!   them, and then nothing of ours stops that game from joining a server
//!   (`docs/vac_safety.md`).
//! - **25th Anniversary:** it crashes in this DLL about 2 seconds later.
//! - **On a map (pre-Anniversary):** the engine saves the game, restarts and
//!   stops on its own save with `Host_Error: PF_precache_model_I`.
//!
//! Putting our changes back would not be enough: HLAE doesn't put its own
//! back, so the game could neither record nor be told apart from one that
//! can. So the command does nothing, and the player is told what to do
//! instead: a line in the console, which is brought up too, since a player in
//! the Options window doesn't see it. Starting the game again from DoD Studio
//! doesn't bring the picked size, because its launch line always carries
//! `-windowed`, `-w` and `-h`; the line says where those are set.
//! `_setvideomode` and `_setrenderer` still run.
//!
//! Wrapped through [`cmd_list`], so there is no address per engine build. The
//! engine's own commands are normally registered before `client.dll` loads;
//! [`poll`] looks again for a few seconds in case this one isn't.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::cmd_list;

/// The command this refuses.
const NAME: &str = "_restart";

/// The engine's handler. Kept only as `cmd_list::wrap`'s mark that the
/// command is wrapped: nothing calls it.
static REAL: AtomicUsize = AtomicUsize::new(0);

/// Frames [`poll`] goes on looking for the command.
static LOOKS_LEFT: AtomicU32 = AtomicU32::new(LOOKS);
const LOOKS: u32 = 300;

/// What a refused `_restart` prints to the console.
const NOTE: &str = "The game can't restart itself while DoD Studio runs in it: \
                    it would come back without DoD Studio and HLAE. DoD Studio always \
                    starts the game in a window, with the Width and Height set in its \
                    Configuration > Output Format: change the size there. For any other \
                    setting, quit the game and start it again.";

/// What the console and the hook log say when there is nothing to wrap.
const NOT_GUARDED: &str = "No _restart command in the engine's command list: \
                           if you change the video mode, start the game again yourself";

/// Wraps the command. Called once engfuncs are captured; [`poll`] retries.
pub fn install() {
    if try_wrap() {
        LOOKS_LEFT.store(0, Ordering::Relaxed);
        unsafe { crate::debug::report("restart_guard: wrapped _restart (#2354)") };
    }
}

fn try_wrap() -> bool {
    let mut wrapped = false;
    cmd_list::for_each(|found, entry| {
        if found.eq_ignore_ascii_case(NAME.as_bytes()) {
            wrapped = cmd_list::wrap(entry, &REAL, refused);
        }
    });
    wrapped
}

/// Looks for the command for a few seconds of frames until it is wrapped,
/// and says so once if it never turns up. Called every frame from
/// `commands::poll`.
pub fn poll() {
    if LOOKS_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    install();
    if LOOKS_LEFT.load(Ordering::Relaxed) != 0 && LOOKS_LEFT.fetch_sub(1, Ordering::Relaxed) == 1 {
        unsafe { crate::debug::report(&format!("restart_guard: {NOT_GUARDED} (#2354)")) };
        crate::commands::console_notice(&format!("{NOT_GUARDED}\n"));
    }
}

/// `_restart` runs this instead of the engine's handler.
unsafe extern "C" fn refused() {
    crate::commands::console_notice(&format!("{NOTE}\n"));
    unsafe { crate::debug::report("restart_guard: refused _restart (#2354)") };
    crate::studio_panel::show_console();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd_list::CmdFunction;
    use std::sync::atomic::AtomicBool;

    static ENGINE_RESTARTED: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" fn engine_restart() {
        ENGINE_RESTARTED.store(true, Ordering::Relaxed);
    }

    #[test]
    fn a_wrapped_restart_never_reaches_the_engine() {
        let mut node = CmdFunction {
            next: std::ptr::null_mut(),
            name: c"_restart".as_ptr(),
            function: Some(engine_restart),
            flags: 0,
        };
        // Through `REAL`, as `try_wrap` does, so `refused` calling it would show.
        assert!(cmd_list::wrap(&mut node, &REAL, refused));
        // As `poll` would: the wrap goes in once.
        assert!(cmd_list::wrap(&mut node, &REAL, refused));
        // No engine here: it prints nothing and must still be safe to run.
        unsafe { (node.function.unwrap())() };
        assert!(!ENGINE_RESTARTED.load(Ordering::Relaxed));
    }

    #[test]
    fn the_note_says_where_the_size_is_set_and_what_else_to_do() {
        for part in [
            "Width and Height",
            "Configuration > Output Format",
            "quit the game and start it again",
        ] {
            assert!(NOTE.contains(part), "{part}");
        }
    }
}
