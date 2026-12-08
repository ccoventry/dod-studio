//! `ds_debug_hang_test <seconds>`: stops the engine thread on purpose, to
//! check that the hang reporter writes its `HANG:` block (#1406).
//!
//! A real freeze can't be called up when wanted, so without this nobody can
//! see the report work on a given install, or check its function names. The
//! command sleeps inside its own handler on the engine thread, so the frames
//! stop with the engine inside `Cbuf_Execute`, which both builds' tables name.
//! Lower `ds_debug_hang_report_seconds` first to see a report sooner.
//! Nothing else is touched; the game draws again when the sleep ends.

use std::time::Duration;

use crate::names::console_name;

pub const NAME: &str = console_name!("debug_hang_test");

/// The longest stall it makes: past the default threshold with room to
/// spare, and short enough that a mistyped number doesn't lose a session.
const MAX_SECONDS: f32 = 120.0;

/// The stall `argument` asks for, or why it is refused.
fn stall(argument: Option<&str>) -> Result<Duration, String> {
    let Some(text) = argument else {
        return Err(format!(
            "usage: {NAME} <seconds>  (1 to {MAX_SECONDS}): stops the game that long, \
             to check the hang report"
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

/// `ds_debug_hang_test`. Engine thread, inside the command buffer.
pub unsafe extern "C" fn command() {
    let args = crate::cmd_list::args();
    match stall(args.first().map(String::as_str)) {
        Err(why) => crate::commands::console_print(&format!("{why}\n")),
        Ok(stall) => {
            unsafe {
                crate::debug::report(&format!(
                    "{NAME}: stopping the engine thread for {:.1} s",
                    stall.as_secs_f32()
                ))
            };
            let started = std::time::Instant::now();
            std::thread::sleep(stall);
            unsafe {
                crate::debug::report(&format!(
                    "{NAME}: the engine thread runs again after {:.1} s",
                    started.elapsed().as_secs_f32()
                ))
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_name_starts_no_other() {
        assert_eq!(NAME, "ds_debug_hang_test");
        assert!(!super::super::NAME.starts_with(NAME));
    }
}
