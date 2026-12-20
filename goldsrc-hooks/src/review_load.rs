//! How the hook loads a demo by its full path and waits for it: the
//! `viewdemo` line ([`viewdemo_line`], used by the review, the capture batch
//! and the protocol-47 copies; [`viewdemo_row_line`] for the Demos tab), when a load counts as read, stopped by
//! itself, or out of time, and what the review says about a slow one
//! (#1994). `review.rs` acts on it; `batch.rs` stops its own slow loads with
//! the same [`STOP_LOAD_LINE`].

use std::time::{Duration, Instant};

use crate::fast_load::Pace;

/// How long a demo may take to load before the review stops the load and
/// ends (#1994). Loads from a local disk take 6-27 s, so this only catches a
/// load that hangs or crawls (a demo on a cloud drive, #1993). Never at the
/// engine's own load pace ([`with_fast_load`]).
pub(crate) const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// How long a load runs before the box and the Review tab say it is slow
/// (#1994), well before [`LOAD_TIMEOUT`] stops it.
pub(crate) const SLOW_LOAD: Duration = Duration::from_secs(60);
/// What the box shows under the header once a load passes [`SLOW_LOAD`]:
/// one line, within the box's 60 characters.
pub(crate) const SLOW_LOAD_STATUS: &str = "Loading slowly: is the demo on a cloud drive?";
/// The `REVIEW_END` reason for a review ended by [`LOAD_TIMEOUT`], followed
/// by the demo's path. Must match `native::review_queue::LOAD_TIMEOUT_REASON`
/// and `studio/src/review_mode.js`'s.
pub(crate) const LOAD_TIMEOUT_REASON: &str = "load_timeout";
/// The idle Review tab's line after [`LOAD_TIMEOUT`] ended a review: one
/// line within the tab's 85 characters.
pub(crate) const LOAD_TIMEOUT_TAB: &str =
    "Review stopped: the demo took over 3 minutes to load. Copy it to a local disk.";
/// The Review tab's line about a load past [`SLOW_LOAD`], after the
/// highlight's player and kills: the whole line within the tab's 85
/// characters.
pub(crate) const SLOW_LOAD_DETAIL: &str =
    "loading slowly: on a cloud drive? A local copy loads fast.";
/// [`SLOW_LOAD_STATUS`] while `ds_demo_fast_load` is 0, the likely cause.
pub(crate) const SLOW_LOAD_STATUS_FAST_LOAD_OFF: &str = "Loading slowly: ds_demo_fast_load is 0";
/// [`SLOW_LOAD_DETAIL`] while `ds_demo_fast_load` is 0.
pub(crate) const SLOW_LOAD_DETAIL_FAST_LOAD_OFF: &str =
    "loading slowly: ds_demo_fast_load is 0; set 1 to load fast.";
/// [`SLOW_LOAD_STATUS`] when fast loading did not fit this game's build.
pub(crate) const SLOW_LOAD_STATUS_NOT_PATCHED: &str =
    "Loading slowly: no fast loading on this build";
/// [`SLOW_LOAD_DETAIL`] when fast loading did not fit this game's build.
pub(crate) const SLOW_LOAD_DETAIL_NOT_PATCHED: &str =
    "loading slowly: fast loading isn't available on this game build.";

/// The box's line for a load past [`SLOW_LOAD`], naming the likely cause.
pub(crate) fn slow_status(pace: Pace) -> &'static str {
    match pace {
        Pace::Fast => SLOW_LOAD_STATUS,
        Pace::SettingOff => SLOW_LOAD_STATUS_FAST_LOAD_OFF,
        Pace::NotPatched => SLOW_LOAD_STATUS_NOT_PATCHED,
    }
}

/// The Review tab's line for a load past [`SLOW_LOAD`], naming the likely
/// cause.
pub(crate) fn slow_detail(pace: Pace) -> &'static str {
    match pace {
        Pace::Fast => SLOW_LOAD_DETAIL,
        Pace::SettingOff => SLOW_LOAD_DETAIL_FAST_LOAD_OFF,
        Pace::NotPatched => SLOW_LOAD_DETAIL_NOT_PATCHED,
    }
}

/// A load decision with the load's [`Pace`] taken in: at the engine's own
/// pace a load out of time is never stopped, only waited for (#1994): a long
/// demo on a local disk takes over three minutes that way, and the
/// slow-load line names the cause.
pub(crate) fn with_fast_load(now: LoadNow, pace: Pace) -> LoadNow {
    if pace != Pace::Fast && now == LoadNow::TimedOut {
        LoadNow::Waiting
    } else {
        now
    }
}

/// When the load's [`LOAD_TIMEOUT`] counts from, `now` on a frame whose
/// pace is `is` after `was` on the last: only time at the fast pace counts,
/// so a load whose fast loading comes on (the slow line's own advice) gets
/// its three minutes from then, not an instant stop (#1994).
pub(crate) fn load_since(since: Instant, was: Pace, is: Pace, now: Instant) -> Instant {
    if was != Pace::Fast && is == Pace::Fast {
        now
    } else {
        since
    }
}
/// Why a highlight fails when its demo was never seen loading in
/// [`LOAD_TIMEOUT`]: `viewdemo` could not open it (#2021's review). Not a
/// slow load, so nothing is stopped and the review goes on.
pub(crate) const NEVER_STARTED: &str = "the demo never started loading: is the file still there?";
/// Why it fails instead when the hook could not read the demo player at
/// all (a `DemoPlayer.dll` build it does not know): the file may be fine.
pub(crate) const PLAYER_UNREAD: &str =
    "the hook can't read this game's demo player, so it can't tell whether the demo loads";

/// Why a demo never seen loading in [`LOAD_TIMEOUT`] fails, with
/// `player_read`: whether the hook could read the demo player that frame.
pub(crate) fn never_started(player_read: bool) -> &'static str {
    if player_read {
        NEVER_STARTED
    } else {
        PLAYER_UNREAD
    }
}
/// Frames after `viewdemo` before the demo player's state counts: until the
/// command runs, the player still holds the previous demo.
pub(crate) const SETTLE_FRAMES: u32 = 30;
/// Frames after which a demo that was never seen loading counts as loaded:
/// a small one can be read between two looks.
pub(crate) const UNSEEN_LOAD_FRAMES: u32 = 300;
/// The line that stops a `viewdemo` load still reading (#1994): the demo
/// player closes the demo and the game goes back to its menu. A load left
/// running reads on with nothing waiting for it, choppy, until its end.
pub(crate) const STOP_LOAD_LINE: &str = "disconnect\n";

/// The `viewdemo` line for `demo`, a full path, from the game's `dod`
/// folder: `viewdemo` takes a path from there, `..` included. A demo on
/// another drive goes by its full path, `D:/folder/demo.dem`, when
/// `demo_other_drives` can open it (#776, #779).
pub(crate) fn viewdemo_line(dod_dir: &str, demo: &str) -> Result<String, String> {
    viewdemo_line_with(dod_dir, demo, crate::demo_other_drives::ready())
}

/// The longest `viewdemo` argument: the engine copies it into a 256-byte
/// buffer. Studio checks the path without `.dem` against 240
/// (`native::preview_in_place::MAX_DEMO_ARG`); this one has it.
const MAX_DEMO_ARG: usize = 244;

/// [`viewdemo_line`], with `other_drives` whether a full path with a drive
/// letter opens now (`Err` says why not).
fn viewdemo_line_with(
    dod_dir: &str,
    demo: &str,
    other_drives: Result<(), String>,
) -> Result<String, String> {
    let split = |p: &str| -> Vec<String> {
        p.split(['\\', '/'])
            .filter(|s| !s.is_empty() && *s != ".")
            .map(str::to_string)
            .collect()
    };
    let base = split(dod_dir);
    let target = split(demo);
    let same = |a: &String, b: &String| a.eq_ignore_ascii_case(b);
    if base.is_empty() || target.is_empty() {
        return Err(format!("{demo} is not a full path"));
    }
    let path = if same(&base[0], &target[0]) {
        let common = base
            .iter()
            .zip(&target)
            .take_while(|(a, b)| same(a, b))
            .count();
        let mut parts: Vec<String> = vec!["..".to_string(); base.len() - common];
        parts.extend(target[common..].iter().cloned());
        parts.join("/")
    } else {
        let has_letter =
            matches!(target[0].as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic());
        if !has_letter || target.len() < 2 {
            return Err(format!(
                "{demo} is on another drive than the game, and viewdemo opens only demos it can reach from the game's folder or by a drive letter"
            ));
        }
        if let Err(why) = other_drives {
            return Err(format!(
                "{demo} is on another drive than the game, and {why}"
            ));
        }
        target.join("/")
    };
    if path.contains('"') {
        return Err(format!("{demo} has a quote in its path"));
    }
    // `viewdemo` lower-cases the name byte by byte before opening it, which
    // breaks every non-ASCII character (#779, measured on POST).
    if !path.is_ascii() {
        return Err(format!(
            "{demo} has a character viewdemo can't open (letters, digits and punctuation without accents only)"
        ));
    }
    if path.len() > MAX_DEMO_ARG {
        return Err(format!(
            "{demo} has too long a path for viewdemo ({} characters, {MAX_DEMO_ARG} at most)",
            path.len()
        ));
    }
    Ok(format!("viewdemo \"{path}\"\n"))
}

/// The `viewdemo` line for a row of the in-game Load Demo list (the Demos
/// tab): the row's path from `dod/`, always quoted. A row is a file name
/// anyone who shares a demo chooses, and the engine's command buffer ends a
/// command at an unquoted `;` or a line break, so `pug;quit.dem` left bare
/// would run `quit` (#2148). Inside quotes a `;` is part of the name; a quote
/// or a line break can't be, so such a row is refused.
pub(crate) fn viewdemo_row_line(row: &str) -> Result<String, String> {
    let row = row.trim();
    let name = row
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(row);
    if name.is_empty() {
        return Err("the row has no demo name".to_string());
    }
    if name.contains('"') || name.chars().any(char::is_control) {
        return Err(format!(
            "{} has a quote or a line break in its name, which viewdemo can't take",
            name.escape_debug()
        ));
    }
    Ok(format!("viewdemo \"{name}\"\n"))
}

/// Where a load the review waits for is, `frames` after it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadNow {
    Waiting,
    /// Read to its end: the highlight can play.
    Read,
    /// Seen loading, and now neither loading nor holding a demo: the load
    /// stopped (a map that failed to load, a `disconnect`).
    Stopped,
    /// Loading, or seen loading, and not read after [`LOAD_TIMEOUT`],
    /// however far it got: the review stops it and ends (#1994).
    TimedOut,
    /// Never seen loading in [`LOAD_TIMEOUT`]: `viewdemo` didn't open the
    /// demo, so there is no load to stop; only its highlight fails.
    NeverStarted,
}

/// [`LoadNow`] from the demo player's `clock`, `waited` after the load began,
/// after [`SETTLE_FRAMES`]: before that the player may still show the
/// previous demo.
pub(crate) fn load_now(
    frames: u32,
    seen_loading: bool,
    waited: Duration,
    clock: Option<&crate::demo_seek::Clock>,
) -> LoadNow {
    let now = if frames < SETTLE_FRAMES {
        LoadNow::Waiting
    } else {
        match clock {
            Some(c) if c.loading => LoadNow::Waiting,
            Some(c) if c.active && (seen_loading || frames >= UNSEEN_LOAD_FRAMES) => LoadNow::Read,
            Some(c) if c.active => LoadNow::Waiting,
            _ if seen_loading => LoadNow::Stopped,
            _ => LoadNow::Waiting,
        }
    };
    // A load that has ended, read or stopped, is that; only one still going
    // runs out of time.
    if now != LoadNow::Waiting || waited <= LOAD_TIMEOUT {
        now
    } else if seen_loading || clock.is_some_and(|c| c.loading) {
        LoadNow::TimedOut
    } else {
        LoadNow::NeverStarted
    }
}

/// The events-pipe line that tells Studio a review ended because `demo` did
/// not load in [`LOAD_TIMEOUT`] (read by `native::review_queue::parse_event`).
pub(crate) fn load_timeout_label(demo: &str) -> String {
    format!("REVIEW_END\t{LOAD_TIMEOUT_REASON}\t{demo}")
}

/// The console's line when highlight `at` (from 0) of `total` has loaded
/// for [`SLOW_LOAD`].
pub(crate) fn slow_load_line(at: usize, total: usize, demo: &str, pace: Pace) -> String {
    let why = match pace {
        Pace::Fast => "a demo on a cloud drive loads slowly in the game, a local copy fast",
        Pace::SettingOff => {
            "ds_demo_fast_load is 0, which loads at the engine's own pace, so the review waits for it however long it takes; set it to 1 to load fast"
        }
        Pace::NotPatched => {
            "fast loading isn't available on this game build, so the demo loads at the engine's own pace and the review waits for it however long it takes"
        }
    };
    format!(
        "highlight {} of {total} overall: {demo} has been loading for over a minute; {why}",
        at + 1
    )
}

/// The console's line when highlight `at` (from 0) of `total` ends the
/// review at [`LOAD_TIMEOUT`].
pub(crate) fn load_timeout_line(at: usize, total: usize, demo: &str) -> String {
    format!(
        "highlight {} of {total} overall: {demo} did not load in three minutes -- stopped loading it and ended the review. Copy the demo to a local disk and review again.",
        at + 1
    )
}

#[cfg(test)]
#[path = "review_load_tests.rs"]
mod tests;
