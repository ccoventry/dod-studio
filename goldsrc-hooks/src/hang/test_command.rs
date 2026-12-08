//! `ds_debug_hang_test <seconds>`: stops the engine thread on purpose, to
//! check that the hang reporter writes its `HANG:` block (#1406).
//!
//! A real freeze can't be called up when wanted, so without this nobody can
//! see the report work on a given install, or check its function names. The
//! command sleeps inside its own handler on the engine thread, so the frames
//! stop with the engine inside `Cbuf_Execute`, which both builds' tables name.
//!
//! It runs only with nothing loaded (the main menu): a demo's console
//! commands and a server's `stufftext` reach registered commands too, and
//! neither may stop the viewer's game. It refuses a stall no report can
//! follow (the reporter off, a debugger attached, a stall under the
//! threshold), so it never freezes the game for nothing. While it sleeps,
//! [`super::TEST_STALL`] marks the report as made on purpose and its dump as
//! a test's, which never prunes a real freeze's dump.
//!
//! A stopped engine thread is not free of effects: after about 5 s Windows
//! shows the window as "Not Responding", and no sound is mixed until it runs
//! again.

use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::names::console_name;

pub const NAME: &str = console_name!("debug_hang_test");

/// The longest stall it makes: past the default threshold with room to
/// spare, and short enough that a mistyped number doesn't lose a session.
const MAX_SECONDS: f32 = 120.0;

/// How much longer than the threshold a stall must be for the watchdog,
/// which looks every [`super::WATCH_INTERVAL_MS`], to see it.
const REPORT_MARGIN: Duration = Duration::from_secs(1);

/// The stall `argument` asks for, or why it is refused.
fn stall(argument: Option<&str>) -> Result<Duration, String> {
    let Some(text) = argument else {
        return Err(format!(
            "usage: {NAME} <seconds>  (1 to {MAX_SECONDS}, at the main menu): stops the game \
             that long, to check the hang report"
        ));
    };
    let seconds: f32 = text
        .parse()
        .map_err(|_| format!("{NAME}: \"{text}\" is not a number of seconds"))?;
    if !(1.0..=MAX_SECONDS).contains(&seconds) {
        return Err(format!(
            "{NAME}: {seconds} s is outside 1 to {MAX_SECONDS} seconds"
        ));
    }
    Ok(Duration::from_secs_f32(seconds))
}

/// Why it can't run now, or `None` at the main menu: nothing loaded, so no
/// demo or server can have sent the command.
fn refusal(playing_demo: bool, level: Option<&str>) -> Option<String> {
    if playing_demo {
        return Some(format!(
            "{NAME}: refused while a demo plays (a demo's commands could freeze the game); \
             use it at the main menu"
        ));
    }
    level.map(|level| {
        format!(
            "{NAME}: refused while {level} is loaded (a server's commands could freeze the \
             game); disconnect and use it at the main menu"
        )
    })
}

/// Whether a `stall` long would be reported, or why not: the reporter's
/// `threshold` (`None` when it is off), and whether a debugger is attached
/// (no hang is reported then).
fn plan(stall: Duration, threshold: Option<Duration>, debugger: bool) -> Result<(), String> {
    let Some(threshold) = threshold else {
        return Err(format!(
            "{NAME}: the hang report is off ({} 0), so nothing would be logged; turn it on first",
            super::NAME
        ));
    };
    if debugger {
        return Err(format!(
            "{NAME}: a debugger is attached, and no hang is reported then"
        ));
    }
    if stall < threshold + REPORT_MARGIN {
        return Err(format!(
            "{NAME}: a {:.1} s stall would not be reported: {} is {:.1}; ask for at least \
             {:.1} s, or lower it first",
            stall.as_secs_f32(),
            super::NAME,
            threshold.as_secs_f32(),
            (threshold + REPORT_MARGIN).as_secs_f32()
        ));
    }
    Ok(())
}

fn playing_demo() -> bool {
    crate::engine::engfuncs().is_some_and(|engfuncs| {
        let api = engfuncs.p_demo_api;
        // Safety: the engine's own demo API table, for the session.
        !api.is_null() && unsafe { ((*api).is_playingback)() } != 0
    })
}

/// `ds_debug_hang_test`. Engine thread, inside the command buffer.
pub unsafe extern "C" fn command() {
    let args = crate::cmd_list::args();
    let checked = stall(args.first().map(String::as_str)).and_then(|stall| {
        if let Some(why) = refusal(playing_demo(), crate::map_text::level_name().as_deref()) {
            return Err(why);
        }
        // Safety: no arguments.
        let debugger =
            unsafe { windows_sys::Win32::System::Diagnostics::Debug::IsDebuggerPresent() } != 0;
        plan(stall, super::threshold(super::CVAR.value()), debugger).map(|()| stall)
    });
    let stall = match checked {
        Ok(stall) => stall,
        Err(why) => {
            crate::commands::console_print(&format!("{why}\n"));
            unsafe { crate::debug::report(&why) };
            return;
        }
    };
    crate::commands::console_print(&format!(
        "{NAME}: stopping the game for {:.1} s; the HANG: block goes to the hook log\n",
        stall.as_secs_f32()
    ));
    unsafe {
        crate::debug::report(&format!(
            "{NAME}: stopping the engine thread for {:.1} s",
            stall.as_secs_f32()
        ))
    };
    let started = std::time::Instant::now();
    super::TEST_STALL.store(true, Ordering::Relaxed);
    std::thread::sleep(stall);
    super::TEST_STALL.store(false, Ordering::Relaxed);
    unsafe {
        crate::debug::report(&format!(
            "{NAME}: the engine thread runs again after {:.1} s",
            started.elapsed().as_secs_f32()
        ))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn a_number_of_seconds_in_range_is_the_stall() {
        assert_eq!(stall(Some("5")), Ok(Duration::from_secs(5)));
        assert_eq!(stall(Some("1.5")), Ok(Duration::from_millis(1500)));
        assert_eq!(stall(Some("120")), Ok(Duration::from_secs(120)));
    }

    #[test]
    fn nothing_text_or_out_of_range_is_refused() {
        assert!(
            stall(None)
                .unwrap_err()
                .starts_with("usage: ds_debug_hang_test")
        );
        for bad in ["x", "0", "0.5", "-3", "121", "NaN", "inf"] {
            assert!(stall(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn it_runs_only_with_no_demo_and_no_level_loaded() {
        assert_eq!(refusal(false, None), None);
        assert!(refusal(true, None).unwrap().contains("demo plays"));
        assert!(
            refusal(true, Some("maps/dod_anzio.bsp"))
                .unwrap()
                .contains("demo plays")
        );
        assert!(
            refusal(false, Some("maps/dod_anzio.bsp"))
                .unwrap()
                .contains("maps/dod_anzio.bsp is loaded")
        );
    }

    #[test]
    fn it_refuses_a_stall_no_report_would_follow() {
        assert!(plan(secs(5), None, false).unwrap_err().contains("is off"));
        assert!(
            plan(secs(30), Some(secs(2)), true)
                .unwrap_err()
                .contains("debugger")
        );
        let short = plan(secs(5), Some(secs(20)), false).unwrap_err();
        assert!(short.contains("would not be reported"), "{short}");
        assert!(short.contains("at least 21.0 s"), "{short}");
        assert!(plan(secs(2), Some(secs(2)), false).is_err());
    }

    #[test]
    fn a_stall_past_the_threshold_and_the_margin_runs() {
        assert_eq!(plan(secs(3), Some(secs(2)), false), Ok(()));
        assert_eq!(plan(secs(6), Some(secs(2)), false), Ok(()));
        assert_eq!(plan(secs(21), Some(secs(20)), false), Ok(()));
    }

    #[test]
    fn the_name_starts_no_other() {
        assert_eq!(NAME, "ds_debug_hang_test");
        assert!(!super::super::NAME.starts_with(NAME));
    }
}
