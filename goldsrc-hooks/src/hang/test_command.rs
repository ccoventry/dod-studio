//! `ds_debug_hang_test <seconds>`: stops the engine thread on purpose, to
//! check that the hang reporter writes its `HANG:` block (#1406).
//!
//! A real freeze can't be called up when wanted, so without this nobody can
//! see the report work on a given install, or check its function names. The
//! command sleeps inside its own handler on the engine thread, so the frames
//! stop with the engine inside `Cbuf_Execute`, which both builds' tables name.
//!
//! A demo's console commands and a server's `stufftext` reach registered
//! commands too, and neither may stop the viewer's game, so it runs only
//! when the game was started with the launch option [`LAUNCH_OPTION`], which
//! neither can set. A demo's commands can still be waiting in the engine's
//! buffer after its playback ends (one runs a frame), so the state at the
//! moment the command runs proves nothing on its own; it still also refuses
//! while a demo plays or a level is loaded. It refuses a stall no report can
//! follow (the reporter off, a debugger attached, a stall under the
//! threshold), so it never freezes the game for nothing. While it sleeps,
//! [`super::TEST_STALL`] marks the report as made on purpose and its dump as
//! a test's, which never prunes a real freeze's dump.
//!
//! A stopped engine thread is not free of effects: after about 5 s Windows
//! shows the window as "Not Responding".

use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use lock_recover::lock_or_recover;

use crate::names::console_name;

pub const NAME: &str = console_name!("debug_hang_test");

/// The launch option that allows the command: on the game's command line,
/// where no demo or server can put it.
pub const LAUNCH_OPTION: &str = "-ds_hang_test";

/// The longest stall it makes: past the default threshold with room to
/// spare, and short enough that a mistyped number doesn't lose a session.
const MAX_SECONDS: f32 = 120.0;

/// How much longer than the threshold a stall must be for the watchdog to
/// see it: it counts from the first look after the last frame and looks
/// every [`super::WATCH_INTERVAL_MS`], each look a little late, so a report
/// can come up to about a second after the threshold. Two looks and slack.
const REPORT_MARGIN: Duration = Duration::from_secs(2);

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
        // The process's own command line (`GetCommandLineW`), so `hl.exe`'s.
        let words: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        has_launch_option(&words.join(" "))
    })
}

/// Why it can't run now, or `None` when it may: started with
/// [`LAUNCH_OPTION`], at the main menu with nothing loaded.
fn refusal(launch_option: bool, playing_demo: bool, level: Option<&str>) -> Option<String> {
    if !launch_option {
        return Some(format!(
            "{NAME}: off unless the game is started with the launch option {LAUNCH_OPTION} \
             (no demo or server can set it); add it to the launch options and use it at the \
             main menu"
        ));
    }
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
    let needed = threshold + REPORT_MARGIN;
    if needed > Duration::from_secs_f32(MAX_SECONDS) {
        return Err(format!(
            "{NAME}: {} is {:.1}, past the longest stall this makes ({MAX_SECONDS} s); lower it \
             below {:.1} first",
            super::NAME,
            threshold.as_secs_f32(),
            (Duration::from_secs_f32(MAX_SECONDS) - REPORT_MARGIN).as_secs_f32()
        ));
    }
    if stall < needed {
        return Err(format!(
            "{NAME}: a {:.1} s stall would not be reported: {} is {:.1}; ask for at least \
             {:.1} s, or lower it first",
            stall.as_secs_f32(),
            super::NAME,
            threshold.as_secs_f32(),
            needed.as_secs_f32()
        ));
    }
    Ok(())
}

/// Refusals in a row with the same reason, so a demo that carries the
/// command on every frame, or a held bind, logs one line and a count rather
/// than a line a frame.
#[derive(Default)]
struct Refusals {
    last: Option<String>,
    repeats: u32,
}

impl Refusals {
    /// The hook log line for refusal `why`, or `None` when it repeats the
    /// last one (counted instead).
    fn refused(&mut self, why: &str) -> Option<String> {
        if self.last.as_deref() == Some(why) {
            self.repeats += 1;
            return None;
        }
        let line = match self.flush() {
            Some(count) => format!("{count}; {why}"),
            None => why.to_owned(),
        };
        self.last = Some(why.to_owned());
        line.into()
    }

    /// The count of repeats not yet logged, if any, and a fresh start.
    fn flush(&mut self) -> Option<String> {
        self.last = None;
        let repeats = std::mem::take(&mut self.repeats);
        (repeats > 0).then(|| format!("{NAME}: the last refusal repeated {repeats} more times"))
    }
}

static REFUSALS: Mutex<Refusals> = Mutex::new(Refusals {
    last: None,
    repeats: 0,
});

/// `ds_debug_hang_test`. Engine thread, inside the command buffer.
pub unsafe extern "C" fn command() {
    let args = crate::cmd_list::args();
    let checked = stall(args.first().map(String::as_str)).and_then(|stall| {
        if let Some(why) = refusal(
            launched_with_option(),
            crate::engine::playing_demo(),
            crate::map_text::level_name().as_deref(),
        ) {
            return Err(why);
        }
        // Safety: no arguments.
        let debugger =
            unsafe { windows_sys::Win32::System::Diagnostics::Debug::IsDebuggerPresent() } != 0;
        // This runs before the frame's `beat`, and the watchdog must count
        // with the threshold `plan` checks, one set on the line before too.
        super::copy_seconds(&super::CVAR, &super::SECONDS);
        plan(stall, super::watched_threshold(&super::SECONDS), debugger).map(|()| stall)
    });
    let stall = match checked {
        Ok(stall) => stall,
        Err(why) => {
            crate::commands::console_print(&format!("{why}\n"));
            // Engine thread only: never waits.
            if let Some(line) = lock_or_recover(&REFUSALS).refused(&why) {
                unsafe { crate::debug::report(&line) };
            }
            return;
        }
    };
    if let Some(count) = lock_or_recover(&REFUSALS).flush() {
        unsafe { crate::debug::report(&count) };
    }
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
        assert_eq!(refusal(true, false, None), None);
        assert!(refusal(true, true, None).unwrap().contains("demo plays"));
        assert!(
            refusal(true, true, Some("maps/dod_anzio.bsp"))
                .unwrap()
                .contains("demo plays")
        );
        assert!(
            refusal(true, false, Some("maps/dod_anzio.bsp"))
                .unwrap()
                .contains("maps/dod_anzio.bsp is loaded")
        );
    }

    #[test]
    fn without_the_launch_option_it_never_runs_even_at_the_menu() {
        // A demo's commands left in the buffer run at the menu after playback
        // ends, with nothing loaded: only the launch option tells them apart.
        for (demo, level) in [
            (false, None),
            (true, None),
            (false, Some("maps/dod_avalanche.bsp")),
        ] {
            let why = refusal(false, demo, level).unwrap();
            assert!(why.contains(LAUNCH_OPTION), "{why}");
        }
    }

    #[test]
    fn the_launch_option_is_a_word_of_its_own_on_the_command_line() {
        assert!(has_launch_option(
            r#""C:\Games\hl.exe" -game dod -ds_hang_test -console"#
        ));
        assert!(has_launch_option("hl.exe -game dod -DS_HANG_TEST"));
        assert!(!has_launch_option("hl.exe -game dod"));
        assert!(!has_launch_option("hl.exe -ds_hang_testing"));
        assert!(!has_launch_option("hl.exe +ds_hang_test"));
        assert!(!has_launch_option(""));
    }

    #[test]
    fn a_refusal_repeated_every_frame_logs_once_and_then_a_count() {
        let mut refusals = Refusals::default();
        assert_eq!(refusals.refused("a").as_deref(), Some("a"));
        for _ in 0..500 {
            assert_eq!(refusals.refused("a"), None);
        }
        let changed = refusals.refused("b").unwrap();
        assert!(changed.contains("repeated 500 more times"), "{changed}");
        assert!(changed.ends_with("; b"), "{changed}");
        assert_eq!(refusals.refused("b"), None);
        let flushed = refusals.flush().unwrap();
        assert!(flushed.contains("repeated 1 more times"), "{flushed}");
        assert_eq!(refusals.flush(), None);
        assert_eq!(refusals.refused("b").as_deref(), Some("b"));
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
        assert!(short.contains("at least 22.0 s"), "{short}");
        assert!(plan(secs(2), Some(secs(2)), false).is_err());
        assert!(plan(secs(21), Some(secs(20)), false).is_err());
    }

    #[test]
    fn a_threshold_no_stall_can_pass_asks_only_to_lower_it() {
        for threshold in [119, 300] {
            let why = plan(secs(120), Some(secs(threshold)), false).unwrap_err();
            assert!(why.contains("lower it below 118.0"), "{why}");
            assert!(!why.contains("at least"), "{why}");
        }
    }

    #[test]
    fn a_stall_of_threshold_and_margin_is_seen_by_the_watchdog_inside_it() {
        // A threshold that is not a multiple of the look interval, and every
        // look late by the default timer's worst 15 ms.
        let threshold = Duration::from_millis(20_400);
        let look = Duration::from_millis(super::super::WATCH_INTERVAL_MS + 15);
        let stall_ends = threshold + REPORT_MARGIN;
        let mut watch = super::super::Watch::new(Duration::ZERO);
        // The last frame comes just after a look; the next look sees it.
        let mut now = look;
        watch.step(1, 0, now, Some(threshold));
        loop {
            now += look;
            assert!(
                now < stall_ends,
                "no report before the stall ended at {stall_ends:?}"
            );
            if let super::super::Event::Hung(_) = watch.step(1, 0, now, Some(threshold)) {
                break;
            }
        }
    }

    #[test]
    fn a_stall_past_the_threshold_and_the_margin_runs() {
        assert_eq!(plan(secs(4), Some(secs(2)), false), Ok(()));
        assert_eq!(plan(secs(6), Some(secs(2)), false), Ok(()));
        assert_eq!(plan(secs(22), Some(secs(20)), false), Ok(()));
        assert_eq!(plan(secs(120), Some(secs(118)), false), Ok(()));
    }

    #[test]
    fn the_name_starts_no_other() {
        assert_eq!(NAME, "ds_debug_hang_test");
        assert!(!super::super::NAME.starts_with(NAME));
    }
}
