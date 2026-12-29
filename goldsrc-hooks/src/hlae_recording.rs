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
    let closed = WAS_PLAYING.swap(playing, Ordering::Relaxed) && !playing;
    if !closed || !on() {
        return;
    }
    let setting = crate::engine::engfuncs()
        .map(|e| unsafe { (e.pfn_get_cvar_float)(c"mirv_movie_playdemostop".as_ptr()) });
    if automatic_stop(closed, setting.unwrap_or(0.0)) {
        ON.store(false, Ordering::Relaxed);
    }
}

/// Whether HLAE ended its recording by itself: a demo has just closed, with
/// `mirv_movie_playdemostop` at `setting` (0 by default).
fn automatic_stop(demo_closed: bool, setting: f32) -> bool {
    demo_closed && setting != 0.0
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
            wrap(entry, &REAL[i], wrapped);
        }
    });
    REAL.iter().all(|real| real.load(Ordering::Relaxed) != 0)
}

/// Every one of the commands runs through here.
unsafe extern "C" fn wrapped() {
    let argv = cmd_list::argv();
    let Some(i) = argv.first().and_then(|name| index_of(name.as_bytes())) else {
        return;
    };
    let state = after_command(i, argv.len());
    // A start counts before HLAE's own code, a stop after it.
    if state == Some(true) {
        ON.store(true, Ordering::Relaxed);
    }
    unsafe { call_real(&REAL[i]) };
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
        assert!(automatic_stop(true, 1.0));
        assert!(!automatic_stop(true, 0.0), "off by default");
        assert!(!automatic_stop(false, 1.0), "the demo still plays");
    }

    #[test]
    fn hlaes_recording_commands_are_polled() {
        assert!(include_str!("commands/poll.rs").contains("crate::hlae_recording::poll();"));
    }
}
