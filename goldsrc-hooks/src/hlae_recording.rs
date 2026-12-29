//! Whether HLAE is recording a movie, from a capture batch, a key or the
//! console.
//!
//! HLAE has three pairs of commands for it: `mirv_recordmovie_start` and
//! `mirv_recordmovie_stop`, the hold-a-key pair `+mirv_recordmovie` and
//! `-mirv_recordmovie`, and the game's own `startmovie` and `endmovie`, whose
//! handlers it replaces. None of them runs another through the engine's
//! command list, so each is wrapped there ([`crate::cmd_list`]). It also stops
//! by itself as a demo closes while `mirv_movie_playdemostop` isn't 0
//! ([`automatic_stop`]). `clip_log` knows about a batch's clips only, and
//! counts OBS mode's as recording too.
//!
//! A start HLAE itself refuses (a folder it can't make) still counts until
//! the next stop: the wrapper sees the command, not what became of it.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::cmd_list::{self, call_real, wrap};
use crate::engine::ConsoleCommandFn;

const STARTS: [&str; 3] = ["mirv_recordmovie_start", "+mirv_recordmovie", "startmovie"];
const STOPS: [&str; 3] = ["mirv_recordmovie_stop", "-mirv_recordmovie", "endmovie"];
const COUNT: usize = STARTS.len() + STOPS.len();
/// `startmovie` with fewer words than this (its name, a file name and the
/// frame rate) starts nothing.
const STARTMOVIE_WORDS: usize = 3;

static ON: AtomicBool = AtomicBool::new(false);
/// Whether a demo played on the last poll, to see one close.
static WAS_PLAYING: AtomicBool = AtomicBool::new(false);

/// The commands' handlers before ours, in [`names`] order; 0 until wrapped.
static REAL: [AtomicUsize; COUNT] = [const { AtomicUsize::new(0) }; COUNT];
/// Ours, in the same order: each knows its own command.
const WRAPPERS: [ConsoleCommandFn; COUNT] = [
    wrapped::<0>,
    wrapped::<1>,
    wrapped::<2>,
    wrapped::<3>,
    wrapped::<4>,
    wrapped::<5>,
];

/// Frames until the next look for the commands, and the looks left. HLAE
/// registers them as the engine starts; without HLAE they never come, so the
/// looking ends after a few minutes.
static NEXT_LOOK: AtomicU32 = AtomicU32::new(0);
static LOOKS_LEFT: AtomicU32 = AtomicU32::new(LOOKS);
const LOOK_EVERY: u32 = 30;
const LOOKS: u32 = 600;

/// Whether HLAE is recording now.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

fn names() -> impl Iterator<Item = &'static str> {
    STARTS.into_iter().chain(STOPS)
}

fn index_of(command: &[u8]) -> Option<usize> {
    names().position(|name| command.eq_ignore_ascii_case(name.as_bytes()))
}

/// Wraps the commands once they exist, and sees HLAE's own stop. Every frame,
/// on the engine's thread.
pub fn poll() {
    poll_automatic_stop();
    poll_wrap();
}

fn poll_automatic_stop() {
    let playing = crate::engine::playing_demo();
    if WAS_PLAYING.swap(playing, Ordering::Relaxed) && !playing {
        demo_closed();
    }
}

/// Runs a demo command's own handler, which closes the demo that plays before
/// it opens the one it names: with no frame in between, the poll wouldn't see
/// the first one close. A bare command closes nothing.
pub fn across_demo_command(handler: impl FnOnce()) {
    let closes = crate::engine::playing_demo() && !cmd_list::args().is_empty();
    handler();
    if closes {
        demo_closed();
    }
}

fn demo_closed() {
    if !on() {
        return;
    }
    let setting = crate::engine::engfuncs()
        .map(|e| unsafe { (e.pfn_get_cvar_float)(c"mirv_movie_playdemostop".as_ptr()) });
    if automatic_stop(setting.unwrap_or(0.0)) {
        ON.store(false, Ordering::Relaxed);
    }
}

/// Whether HLAE ends its recording by itself as a demo closes, with
/// `mirv_movie_playdemostop` at `setting` (0 by default).
fn automatic_stop(setting: f32) -> bool {
    setting != 0.0
}

fn poll_wrap() {
    if LOOKS_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let wait = NEXT_LOOK.load(Ordering::Relaxed);
    if wait > 0 {
        NEXT_LOOK.store(wait - 1, Ordering::Relaxed);
        return;
    }
    NEXT_LOOK.store(LOOK_EVERY, Ordering::Relaxed);
    let line = if wrap_found() {
        LOOKS_LEFT.store(0, Ordering::Relaxed);
        "hlae_recording: wrapped HLAE's recording commands"
    } else if LOOKS_LEFT.fetch_sub(1, Ordering::Relaxed) == 1 {
        "hlae_recording: not all of HLAE's recording commands are there (not started through HLAE?): a recording may go unseen"
    } else {
        return;
    };
    unsafe { crate::debug::report(line) };
}

/// Wraps what is there; true once every command is. Without HLAE `startmovie`
/// and `endmovie` are the engine's own and record nothing of HLAE's, so they
/// wait for HLAE's commands.
fn wrap_found() -> bool {
    let mut hlae = false;
    cmd_list::for_each(|name, _| hlae |= name.eq_ignore_ascii_case(STARTS[0].as_bytes()));
    if !hlae {
        return false;
    }
    cmd_list::for_each(|name, entry| {
        if let Some(i) = index_of(name) {
            wrap(entry, &REAL[i], WRAPPERS[i]);
        }
    });
    REAL.iter().all(|real| real.load(Ordering::Relaxed) != 0)
}

/// The command at `I` in [`names`].
unsafe extern "C" fn wrapped<const I: usize>() {
    let state = after_command(I, cmd_list::argv().len());
    // A start counts before HLAE's own code, a stop after it.
    if state == Some(true) {
        ON.store(true, Ordering::Relaxed);
    }
    unsafe { call_real(&REAL[I]) };
    if state == Some(false) {
        ON.store(false, Ordering::Relaxed);
    }
}

/// Whether HLAE records once the command at `index` in [`names`] has run with
/// `words` words, its name included; `None` when it changes nothing.
fn after_command(index: usize, words: usize) -> Option<bool> {
    let name = names().nth(index)?;
    if name == "startmovie" && words < STARTMOVIE_WORDS {
        return None;
    }
    Some(index < STARTS.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after_line(line: &str) -> Option<bool> {
        let words: Vec<&str> = line.split(' ').collect();
        after_command(index_of(words[0].as_bytes())?, words.len())
    }

    #[test]
    fn every_way_hlae_starts_and_stops_a_recording_is_known() {
        for start in [
            "mirv_recordmovie_start",
            "+mirv_recordmovie",
            "+mirv_recordmovie 107",
            "startmovie clip 60",
        ] {
            assert_eq!(after_line(start), Some(true), "{start}");
        }
        for stop in ["mirv_recordmovie_stop", "-mirv_recordmovie 107", "endmovie"] {
            assert_eq!(after_line(stop), Some(false), "{stop}");
        }
        assert_eq!(after_line("startmovie"), None, "only prints its usage");
        assert_eq!(after_line("mirv_movie_filename x"), None);
    }

    #[test]
    fn an_automatic_stop_ends_the_recording() {
        assert!(automatic_stop(1.0));
        assert!(!automatic_stop(0.0), "off by default");
    }

    /// Through `playdemo`, `viewdemo` and `timedemo`, where no poll sees the
    /// first demo close.
    #[test]
    fn a_demo_started_over_another_is_seen_to_close_it() {
        let source = include_str!("demo_reload.rs");
        for command in ["PLAYDEMO", "VIEWDEMO", "TIMEDEMO"] {
            let call = format!("across_demo_command(|| unsafe {{ call_real(&REAL_{command}) }})");
            assert!(source.contains(&call), "{command}");
        }
        let mut ran = false;
        across_demo_command(|| ran = true);
        assert!(ran, "the command itself always runs");
    }

    /// What [`on`] said inside HLAE's own handler, and how often that ran.
    static INSIDE: AtomicBool = AtomicBool::new(false);
    static RAN: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn hlaes_own() {
        INSIDE.store(on(), Ordering::Relaxed);
        RAN.fetch_add(1, Ordering::Relaxed);
    }

    /// The first recorded frame counts, and the last one does too.
    #[test]
    fn a_recording_lasts_from_its_start_to_its_stop() {
        let handler: ConsoleCommandFn = hlaes_own;
        for real in &REAL {
            real.store(handler as usize, Ordering::Relaxed);
        }
        let run = |command: &str| {
            let i = index_of(command.as_bytes()).unwrap();
            unsafe { WRAPPERS[i]() };
            (INSIDE.load(Ordering::Relaxed), on())
        };
        for (start, stop) in STARTS.into_iter().zip(STOPS) {
            // With no engine there are no words, so `startmovie` starts nothing.
            let starts = start != "startmovie";
            assert_eq!(run(start), (starts, starts), "{start}");
            // A second start, which HLAE refuses, changes nothing.
            assert_eq!(run(start), (starts, starts), "{start}");
            assert_eq!(run(stop), (starts, false), "{stop}");
        }
        // Another pair's stop ends it, `endmovie` too.
        assert_eq!(run("mirv_recordmovie_start"), (true, true));
        assert_eq!(run("endmovie"), (true, false));
        assert_eq!(RAN.load(Ordering::Relaxed), 11, "HLAE's own always ran");
    }

    #[test]
    fn hlaes_recording_commands_are_polled() {
        assert!(include_str!("commands/poll.rs").contains("crate::hlae_recording::poll();"));
        let source = include_str!("hlae_recording.rs");
        let (_, poll) = source.split_once("pub fn poll() {").unwrap();
        let (poll, _) = poll.split_once("\n}\n").unwrap();
        assert!(poll.contains("poll_automatic_stop();") && poll.contains("poll_wrap();"));
    }
}
