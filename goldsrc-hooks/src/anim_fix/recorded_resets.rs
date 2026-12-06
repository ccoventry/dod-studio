//! Drops the demo's recorded resets of the first-person gun to idle while
//! `ds_spec_match_pov` drives a spectated view (#1746, #1768).
//!
//! A demo recorded by a spectator's client on an HLTV proxy holds that
//! client's own weapon animations as demo frames (type 7,
//! `WeaponAnimation`): each time the player *it* watched switched weapons,
//! its `V_CalcRefdef` put the first-person gun on sequence 0
//! (`pfnWeaponAnim(0, body)`, client.dll +0x511f6), and the demo recorded
//! the call. Played back, the frame lands one network update (0.05-0.10 s)
//! after the frame `apply()` started the new gun's draw, and wipes it: 12 of
//! 12 in the first 34 s of #1746's demo, where the gun just appeared in
//! place. Watching anyone else, the recorded resets belong to another
//! player's switches altogether and land in the middle of whatever this
//! player's gun is doing. In that demo all 49 such frames are sequence 0,
//! and 40 land on the exact frame the recorder's target changed weapon
//! model; a proxy's own recording holds none (0 in 33 measured).
//!
//! So while the fix drives a spectated view ([`View::Spectated`]), every
//! replayed reset is dropped, body and all: the live client's own
//! `V_CalcRefdef` already puts the gun on idle with the right sleeves for
//! the player on screen when he switches, and `apply()` plays everything
//! else. Nothing is timed, so a seek, a restart or a camera change needs no
//! handling. Other sequences go on to the engine unchanged, and so does
//! every frame of a POV demo played as one ([`View::Undriven`]): they are
//! the recorder's real animations.
//!
//! A POV demo forced to HLTV (`dem_forcehltv 1`) reads as a spectated view
//! to the engine (`IsSpectateOnly()`), but its frames are still the
//! recorder's real animations ([`View::ForcedPov`], #1755): they pass while
//! the first-person view is on him, and the resets are dropped while it is
//! on anyone else, where they would cut that player's gun as above. Which
//! demo it is and who recorded it come from the file itself
//! ([`crate::lookahead::Recording`]: no `svc_hltv`, and the server info's
//! player slot); until the file has been read, or when it can't be, a demo
//! loaded with `dem_forcehltv 1` passes everything. `DemoPlayer.dll` keeps
//! a POV demo's own frames out of a forced load altogether
//! (`docs/goldsrc_forcehltv_pov.md`), so this is the rule for any that do
//! arrive.
//!
//! The playback's calls go straight to the engine's function, past both
//! function tables; [`super::demo_weapon_anim`] points them here.
//!
//! Its own switch, `ds_spec_skip_recorded_gun_resets` (on by default: a
//! reset from another player's switch is a bug, not a look; why it is not
//! part of `ds_spec_match_pov` is on #1768), read only while
//! `ds_spec_match_pov` drives the view.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::lookahead::Recording;
use crate::names::console_name;
use crate::setting::Setting;

/// The switch: 1 drops the demo's recorded resets in a view the fix drives.
pub const NAME: &str = console_name!("spec_skip_recorded_gun_resets");

/// The cvar, or its default (on) when it could not be registered.
pub static SKIP_RECORDED_RESETS: Setting = Setting::new(NAME, true);

/// The sequence a recorded weapon-change reset puts the gun on.
const RESET_SEQUENCE: i32 = 0;

/// What happens to one replayed weapon animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    /// On to the engine, with its own arguments.
    Pass,
    /// Dropped: the engine never sees it.
    Drop,
}

/// Whether the switch is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skip {
    On,
    Off,
}

impl Skip {
    /// The cvar, or its default without one.
    fn now() -> Self {
        if SKIP_RECORDED_RESETS.on() {
            Self::On
        } else {
            Self::Off
        }
    }
}

/// The view a replayed weapon animation lands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    /// One the fix does not drive: `ds_spec_match_pov` is off, or a POV
    /// demo plays as POV.
    Undriven,
    /// A spectated view of a spectator's or proxy's recording, or of a live
    /// game.
    Spectated,
    /// A POV demo forced to HLTV: its frames are its recorder's own.
    ForcedPov(Recorder),
}

/// Where a forced POV demo's recorder is against the first-person view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Recorder {
    /// The first-person view is on him.
    InEye,
    /// It is on someone else, or the camera is not in first person.
    Elsewhere,
    /// Not known yet (the file not read), or not known at all.
    Unknown,
}

impl View {
    /// For the debug log.
    fn describe(self) -> &'static str {
        match self {
            Self::Undriven => "a view match POV does not drive",
            Self::Spectated => "a spectated view",
            Self::ForcedPov(Recorder::InEye) => {
                "a POV demo forced to HLTV, in first person on its recorder"
            }
            Self::ForcedPov(Recorder::Elsewhere) => {
                "a POV demo forced to HLTV, not in first person on its recorder"
            }
            Self::ForcedPov(Recorder::Unknown) => {
                "a POV demo forced to HLTV whose recorder is not known yet"
            }
        }
    }
}

/// The rule: a replayed `sequence` is dropped when it is a reset to idle,
/// the switch is on, and it lands in a spectated view, or in a forced POV
/// demo's first-person view of anyone but its recorder.
pub(super) fn call_for_replayed(sequence: i32, view: View, skip: Skip) -> Call {
    let not_the_recorders = match view {
        View::Undriven | View::ForcedPov(Recorder::InEye | Recorder::Unknown) => false,
        View::Spectated | View::ForcedPov(Recorder::Elsewhere) => true,
    };
    if sequence == RESET_SEQUENCE && skip == Skip::On && not_the_recorders {
        Call::Drop
    } else {
        Call::Pass
    }
}

/// What the view is judged from, read when a replayed animation arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Facts {
    /// `ds_spec_match_pov` is on.
    pub match_pov: bool,
    /// A demo is playing back.
    pub playing_back: bool,
    /// `IsSpectateOnly()`: the engine plays it as HLTV.
    pub spectate_only: bool,
    /// Who made the demo, as its file says, once read.
    pub recording: Option<Recording>,
    /// The `dem_forcehltv` value its `viewdemo` loaded it with, if seen.
    pub loaded_forced: Option<bool>,
    /// The player the first-person camera is on.
    pub in_eye: Option<i32>,
}

/// The view `facts` describe.
pub(super) fn view_for(facts: &Facts) -> View {
    if !facts.match_pov || super::is_pov_demo(facts.playing_back, facts.spectate_only) {
        return View::Undriven;
    }
    if !facts.playing_back {
        // Live spectating: no demo replays anything.
        return View::Spectated;
    }
    match facts.recording {
        Some(Recording::Spectator) => View::Spectated,
        Some(Recording::Pov { recorder }) => View::ForcedPov(if facts.in_eye == Some(recorder) {
            Recorder::InEye
        } else {
            Recorder::Elsewhere
        }),
        // Not read (yet): a forced load may be a POV demo, so everything
        // passes; any other spectated demo is a spectator's.
        None if facts.loaded_forced == Some(true) => View::ForcedPov(Recorder::Unknown),
        None => View::Spectated,
    }
}

impl Facts {
    /// The facts now. Engine thread. The file is asked for only in a demo
    /// the engine plays as HLTV, where the look-ahead reads it anyway.
    fn read() -> Self {
        let engfuncs = crate::engine::engfuncs();
        let playing_back = engfuncs.is_some_and(super::is_playing_back);
        let spectate_only =
            engfuncs.is_some_and(|engfuncs| unsafe { (engfuncs.is_spectate_only)() } != 0);
        let match_pov = super::enabled();
        let asks_the_file = match_pov && playing_back && spectate_only;
        Self {
            match_pov,
            playing_back,
            spectate_only,
            recording: if asks_the_file {
                crate::lookahead::recorded(crate::engine::client_time())
                    .and_then(|timeline| timeline.recording)
            } else {
                None
            },
            loaded_forced: crate::forcehltv_now::loaded_forced(),
            in_eye: crate::spectator_target::in_eye_target(),
        }
    }
}

static DROPPED: AtomicU64 = AtomicU64::new(0);

/// Resets dropped this session, for `ds_debug_status`.
pub fn dropped() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}

/// The view a replayed animation lands in now, and the switch. Engine
/// thread, from the hook.
pub(super) fn now() -> (View, Skip) {
    (view_for(&Facts::read()), Skip::now())
}

/// [`call_for_replayed`], counting each drop, and with
/// `ds_debug_log_weapon_model` logging what it did in a view the fix drives
/// (up to [`LINES_PER_PLAY`] drops and as many passes a play of a demo).
pub(super) fn take_replayed(sequence: i32, body: i32, view: View, skip: Skip) -> Call {
    let call = call_for_replayed(sequence, view, skip);
    if call == Call::Drop {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
    if view != View::Undriven && super::LOG_HELD_MODELS.load(Ordering::Relaxed) {
        log_replayed(sequence, body, view, call);
    }
    call
}

/// Debug lines of each kind (drops, passes) a play of a demo: a POV demo
/// forced to HLTV could replay every shot and reload of its recorder.
const LINES_PER_PLAY: u32 = 100;

/// The play of a demo the counts below are for (`demo_locate::plays`).
static LINES_PLAY: AtomicU64 = AtomicU64::new(u64::MAX);
/// Lines written this play: drops, then passes.
static LINES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

/// What the debug log does with a kind's line once `written` have been.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Write,
    /// The first past the cap: says the rest of this play's go unlogged.
    Last,
    Skip,
}

fn line_after(written: u32) -> Line {
    match written {
        n if n < LINES_PER_PLAY => Line::Write,
        LINES_PER_PLAY => Line::Last,
        _ => Line::Skip,
    }
}

fn log_replayed(sequence: i32, body: i32, view: View, call: Call) {
    let play = crate::demo_locate::plays();
    if LINES_PLAY.swap(play, Ordering::Relaxed) != play {
        for count in &LINES {
            count.store(0, Ordering::Relaxed);
        }
    }
    let kind = &LINES[usize::from(call == Call::Pass)];
    let what = match call {
        Call::Pass => "passed to the engine".to_string(),
        Call::Drop => format!("dropped, {} so far", dropped()),
    };
    let line = match line_after(kind.fetch_add(1, Ordering::Relaxed)) {
        Line::Write => format!(
            "anim_fix: the demo's weapon animation asked for sequence {sequence} (body {body}) on the first-person gun in {} -- {what}",
            view.describe()
        ),
        Line::Last => format!(
            "anim_fix: {LINES_PER_PLAY} of the demo's weapon animations {} have been logged for this play of the demo; no more are (ds_debug_status keeps counting the drops)",
            match call {
                Call::Pass => "passed",
                Call::Drop => "dropped",
            }
        ),
        Line::Skip => return,
    };
    unsafe { crate::debug::report(&line) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEN: Facts = Facts {
        match_pov: true,
        playing_back: true,
        spectate_only: true,
        recording: None,
        loaded_forced: None,
        in_eye: Some(7),
    };

    #[test]
    fn every_recorded_reset_is_dropped_in_a_spectated_view() {
        assert_eq!(call_for_replayed(0, View::Spectated, Skip::On), Call::Drop);
    }

    #[test]
    fn a_pov_demos_recorded_animations_all_reach_the_engine() {
        for sequence in [0, 1, 3, 7] {
            assert_eq!(
                call_for_replayed(sequence, View::Undriven, Skip::On),
                Call::Pass,
                "{sequence}"
            );
        }
    }

    #[test]
    fn only_the_reset_sequence_is_dropped() {
        for view in [View::Spectated, View::ForcedPov(Recorder::Elsewhere)] {
            for sequence in [1, 3, 7, -1] {
                assert_eq!(
                    call_for_replayed(sequence, view, Skip::On),
                    Call::Pass,
                    "{sequence} in {view:?}"
                );
            }
        }
    }

    #[test]
    fn with_the_switch_off_every_recorded_reset_reaches_the_engine() {
        for view in [View::Spectated, View::ForcedPov(Recorder::Elsewhere)] {
            assert_eq!(call_for_replayed(0, view, Skip::Off), Call::Pass);
        }
    }

    /// The owner's rule on #1768: in a POV demo forced to HLTV the
    /// recorder's own frames pass while the view is on him, and the resets
    /// are dropped while it is on anyone else; not known, they all pass.
    #[test]
    fn a_forced_pov_demo_drops_resets_only_off_its_recorder() {
        let on = |recorder| call_for_replayed(0, View::ForcedPov(recorder), Skip::On);
        assert_eq!(on(Recorder::InEye), Call::Pass);
        assert_eq!(on(Recorder::Unknown), Call::Pass);
        assert_eq!(on(Recorder::Elsewhere), Call::Drop);
    }

    #[test]
    fn a_pov_demo_played_as_one_is_not_driven() {
        let pov = Facts {
            spectate_only: false,
            recording: Some(Recording::Pov { recorder: 7 }),
            ..SEEN
        };
        assert_eq!(view_for(&pov), View::Undriven);
        // Nor anything with match POV off.
        let off = Facts {
            match_pov: false,
            ..SEEN
        };
        assert_eq!(view_for(&off), View::Undriven);
    }

    #[test]
    fn a_spectators_recording_is_a_spectated_view() {
        let spectator = Facts {
            recording: Some(Recording::Spectator),
            ..SEEN
        };
        assert_eq!(view_for(&spectator), View::Spectated);
        // Loaded with `dem_forcehltv 1` too: the file says whose it is.
        let forced = Facts {
            loaded_forced: Some(true),
            ..spectator
        };
        assert_eq!(view_for(&forced), View::Spectated);
        // Live spectating.
        let live = Facts {
            playing_back: false,
            ..SEEN
        };
        assert_eq!(view_for(&live), View::Spectated);
    }

    #[test]
    fn a_forced_pov_demo_knows_when_the_view_is_on_its_recorder() {
        let forced = |in_eye| Facts {
            recording: Some(Recording::Pov { recorder: 7 }),
            in_eye,
            ..SEEN
        };
        assert_eq!(view_for(&forced(Some(7))), View::ForcedPov(Recorder::InEye));
        assert_eq!(
            view_for(&forced(Some(3))),
            View::ForcedPov(Recorder::Elsewhere)
        );
        // Chase or free camera.
        assert_eq!(
            view_for(&forced(None)),
            View::ForcedPov(Recorder::Elsewhere)
        );
    }

    #[test]
    fn until_the_file_is_read_a_forced_load_passes_everything() {
        let forced = Facts {
            loaded_forced: Some(true),
            ..SEEN
        };
        assert_eq!(view_for(&forced), View::ForcedPov(Recorder::Unknown));
        // Without `dem_forcehltv 1` (or a `playdemo`), only a spectator's
        // recording plays as HLTV.
        for loaded_forced in [Some(false), None] {
            let plain = Facts {
                loaded_forced,
                ..SEEN
            };
            assert_eq!(view_for(&plain), View::Spectated);
        }
    }

    /// Each drop counts, a pass does not: every in-game check reads the
    /// count. Other tests may drop at the same time, so only this test's
    /// own calls are held to it, under the statics lock they all take.
    #[test]
    fn each_drop_is_counted_and_a_pass_is_not() {
        let _statics = super::super::tests::lock_statics();
        let before = dropped();
        assert_eq!(take_replayed(0, 2, View::Spectated, Skip::On), Call::Drop);
        assert_eq!(dropped(), before + 1);
        assert_eq!(take_replayed(3, 2, View::Spectated, Skip::On), Call::Pass);
        assert_eq!(
            take_replayed(0, 2, View::ForcedPov(Recorder::InEye), Skip::On),
            Call::Pass
        );
        assert_eq!(dropped(), before + 1);
    }

    #[test]
    fn the_debug_lines_stop_at_the_cap_and_say_so_once() {
        assert_eq!(line_after(0), Line::Write);
        assert_eq!(line_after(LINES_PER_PLAY - 1), Line::Write);
        assert_eq!(line_after(LINES_PER_PLAY), Line::Last);
        assert_eq!(line_after(LINES_PER_PLAY + 1), Line::Skip);
    }

    /// The cvar reaches the rule, on by default.
    #[test]
    fn the_switch_reaches_the_rule_and_is_on_by_default() {
        let _statics = super::super::tests::lock_statics();
        assert!(SKIP_RECORDED_RESETS.value().is_none());
        assert_eq!(Skip::now(), Skip::On, "on by default");
        SKIP_RECORDED_RESETS
            .fallback
            .store(false, Ordering::Relaxed);
        let off = Skip::now();
        SKIP_RECORDED_RESETS.fallback.store(true, Ordering::Relaxed);
        assert_eq!(off, Skip::Off);
    }
}
