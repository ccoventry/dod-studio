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
//! player slot). Until the file has been read, or when it can't be, every
//! spectated load is a spectator's and its resets are dropped, forced or
//! not: `DemoPlayer.dll` keeps a POV demo's own frames out of a forced load
//! altogether (`docs/goldsrc_forcehltv_pov.md`, 0 in 120 s measured on
//! POST), so the recorder rule is for any that do arrive once the file says
//! whose demo it is. A file that reads as a POV demo loaded with
//! `dem_forcehltv 0` that the engine still plays as HLTV is a spectator's
//! recording whose `svc_hltv` the reader missed. Each play of a demo logs one
//! line saying what the rule decided and why, and again whenever that
//! changes (the file read, the load seen); `ds_debug_status` shows it too.
//!
//! The playback's calls go straight to the engine's function, past both
//! function tables; [`super::demo_weapon_anim`] points them here.
//!
//! `ds_spec_match_pov` switches it (#2042, docs/hook_setting_rules.md "Stock look by
//! default": a fix to something an existing setting does is switched by that
//! setting): its cvar, `ds_spec_skip_recorded_gun_resets`, is on by default
//! and read only while match POV drives the view, so the resets are dropped
//! whenever match POV drives it. The cvar stays so `0` can bring the
//! recorded resets back, to tell a gun problem from this rule, and so a
//! saved `0` is kept.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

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
        }
    }
}

/// The rule: a replayed `sequence` is dropped when it is a reset to idle,
/// the switch is on, and it lands in a spectated view, or in a forced POV
/// demo's first-person view of anyone but its recorder.
pub(super) fn call_for_replayed(sequence: i32, view: View, skip: Skip) -> Call {
    let not_the_recorders = match view {
        View::Undriven | View::ForcedPov(Recorder::InEye) => false,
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

/// Why the rule answers as it does, the first-person target aside: logged
/// once a play of a demo and on each change, and shown by `ds_debug_status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Basis {
    /// Match POV is off, or a POV demo plays as one.
    NotDriven,
    /// Live spectating: no demo replays anything.
    Live,
    /// The file says a spectator or an HLTV proxy recorded it.
    SpectatorsFile,
    /// The file says `recorder` recorded it, and it plays as HLTV: forced.
    ForcedPovFile { recorder: i32 },
    /// The file reads as a POV demo, but its `viewdemo` ran with
    /// `dem_forcehltv 0` and the engine still plays it as HLTV, which only a
    /// spectator's recording does: the reader missed its `svc_hltv`.
    PovFileLoadedUnforced,
    /// The file is not read yet, or can't be.
    NotRead,
}

impl Basis {
    /// What the rule does and why, for the hook log and `ds_debug_status`.
    /// With the switch off nothing is dropped, and the text says so: `0` is
    /// the diagnosis setting, so its reader must see what really happens.
    fn why(self, skip: Skip) -> String {
        let (reason, when_on) = match self {
            Self::NotDriven => return "match POV does not drive this view (it is off, or a POV demo plays as one): every recorded animation reaches the engine".to_string(),
            Self::Live => return "live spectating: no demo replays anything".to_string(),
            Self::SpectatorsFile => (
                "the file says a spectator or an HLTV proxy recorded this demo".to_string(),
                "its recorded resets are dropped",
            ),
            Self::ForcedPovFile { recorder } => (
                format!("the file says player {recorder} recorded this POV demo, played forced to HLTV"),
                "their recorded animations pass while first person is on them, and the resets are dropped on anyone else",
            ),
            Self::PovFileLoadedUnforced => (
                "the file reads as a POV demo, but it was loaded with dem_forcehltv 0 and plays as HLTV, which only a spectator's recording does".to_string(),
                "treated as a spectator's, its recorded resets are dropped",
            ),
            Self::NotRead => (
                "the file is not read yet (or can't be)".to_string(),
                "the recorded resets are dropped as in any spectated demo until it says this is a POV demo",
            ),
        };
        match skip {
            Skip::On => format!("{reason}: {when_on}"),
            Skip::Off => {
                format!("{reason}, but {NAME} is 0: every recorded reset reaches the engine")
            }
        }
    }
}

/// Why the rule answers as it does for `facts`.
pub(super) fn basis_for(facts: &Facts) -> Basis {
    if !facts.match_pov || super::is_pov_demo(facts.playing_back, facts.spectate_only) {
        return Basis::NotDriven;
    }
    if !facts.playing_back {
        return Basis::Live;
    }
    match facts.recording {
        Some(Recording::Spectator) => Basis::SpectatorsFile,
        Some(Recording::Pov { .. }) if facts.loaded_forced == Some(false) => {
            Basis::PovFileLoadedUnforced
        }
        // `None` (a `playdemo`, or an unmapped `DemoPlayer.dll`) can't
        // contradict the file.
        Some(Recording::Pov { recorder }) => Basis::ForcedPovFile { recorder },
        None => Basis::NotRead,
    }
}

/// The view `facts` describe.
pub(super) fn view_for(facts: &Facts) -> View {
    match basis_for(facts) {
        Basis::NotDriven => View::Undriven,
        Basis::Live | Basis::SpectatorsFile | Basis::PovFileLoadedUnforced | Basis::NotRead => {
            View::Spectated
        }
        Basis::ForcedPovFile { recorder } => View::ForcedPov(if facts.in_eye == Some(recorder) {
            Recorder::InEye
        } else {
            Recorder::Elsewhere
        }),
    }
}

/// Where [`Facts::read_from`] takes each fact from: the game, or a test's
/// stand-in.
pub(super) trait Sources {
    fn match_pov(&self) -> bool;
    fn playing_back(&self) -> bool;
    fn spectate_only(&self) -> bool;
    /// Who made the playing demo, as its file says; may start the
    /// look-ahead's read of it.
    fn recording(&self) -> Option<Recording>;
    fn loaded_forced(&self) -> Option<bool>;
    fn in_eye(&self) -> Option<i32>;
}

/// The game's facts. Engine thread.
struct Game;

impl Sources for Game {
    fn match_pov(&self) -> bool {
        super::enabled()
    }
    fn playing_back(&self) -> bool {
        crate::engine::playing_demo()
    }
    fn spectate_only(&self) -> bool {
        crate::engine::engfuncs()
            .is_some_and(|engfuncs| unsafe { (engfuncs.is_spectate_only)() } != 0)
    }
    fn recording(&self) -> Option<Recording> {
        crate::lookahead::recording()
    }
    fn loaded_forced(&self) -> Option<bool> {
        crate::forcehltv_now::loaded_forced()
    }
    fn in_eye(&self) -> Option<i32> {
        crate::spectator_target::in_eye_target()
    }
}

impl Facts {
    /// The game's facts now. Engine thread. The first call in a play of a
    /// demo the engine plays as HLTV starts the look-ahead's read of it.
    fn read() -> Self {
        Self::read_from(&Game)
    }

    /// The facts `sources` give. The file is asked only in a demo the engine
    /// plays as HLTV with match POV on, where the look-ahead reads it anyway.
    fn read_from(sources: &impl Sources) -> Self {
        let match_pov = sources.match_pov();
        let playing_back = sources.playing_back();
        let spectate_only = sources.spectate_only();
        let asks_the_file = match_pov && playing_back && spectate_only;
        Self {
            match_pov,
            playing_back,
            spectate_only,
            recording: if asks_the_file {
                sources.recording()
            } else {
                None
            },
            loaded_forced: sources.loaded_forced(),
            in_eye: sources.in_eye(),
        }
    }

    /// What the rule sees, for `ds_debug_status`.
    fn describe(&self) -> String {
        let file = match self.recording {
            Some(Recording::Spectator) => "a spectator's recording".to_string(),
            Some(Recording::Pov { recorder }) => {
                format!("a POV demo recorded by player {recorder}")
            }
            None => "not read".to_string(),
        };
        let forced = match self.loaded_forced {
            Some(true) => "1",
            Some(false) => "0",
            None => "not seen",
        };
        let in_eye = self
            .in_eye
            .map_or("nobody".to_string(), |player| format!("player {player}"));
        format!("file: {file}; loaded with dem_forcehltv: {forced}; first person on: {in_eye}")
    }
}

static DROPPED: AtomicU64 = AtomicU64::new(0);

/// Resets dropped this session.
pub fn dropped() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}

/// For `ds_debug_status`: the drops, what the rule sees now and why it
/// answers as it does. Engine thread.
pub fn status() -> String {
    let facts = Facts::read();
    format!(
        "{} of the demo's recorded resets of the first-person gun dropped; now {} -- {}",
        dropped(),
        facts.describe(),
        basis_for(&facts).why(Skip::now())
    )
}

/// The view a replayed animation lands in now, and the switch; logs why the
/// rule answers as it does the first time in a play of a demo and whenever
/// that or the switch changes. Engine thread, from the hook.
pub(super) fn read_view_and_log_why() -> (View, Skip) {
    let facts = Facts::read();
    let basis = basis_for(&facts);
    let skip = Skip::now();
    let play = crate::demo_locate::plays();
    if NOTED.with(|noted| newly_noted(noted, play, basis, skip)) {
        unsafe {
            crate::debug::report(&format!(
                "anim_fix: the demo's recorded resets of the first-person gun, this play: {}",
                basis.why(skip)
            ))
        };
    }
    (view_for(&facts), skip)
}

/// What [`newly_noted`] keeps: the play of a demo, the reason and the switch.
type Noted = Option<(u64, Basis, Skip)>;

thread_local! {
    /// The play of a demo, the reason and the switch last logged (engine
    /// thread).
    static NOTED: Cell<Noted> = const { Cell::new(None) };
}

/// Notes `basis` and `skip` for `play`: true when they are not what was
/// noted last, so the line is written.
fn newly_noted(noted: &Cell<Noted>, play: u64, basis: Basis, skip: Skip) -> bool {
    noted.replace(Some((play, basis, skip))) != Some((play, basis, skip))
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

/// Debug lines written in a play of a demo (`demo_locate::plays`), of each
/// kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LineCounts {
    play: u64,
    drops: u32,
    passes: u32,
}

thread_local! {
    /// The engine thread's counts.
    static LINE_COUNTS: Cell<LineCounts> = const {
        Cell::new(LineCounts { play: u64::MAX, drops: 0, passes: 0 })
    };
}

/// What the debug log does with `call`'s line in `play`, and the counts
/// after it: a new play starts both kinds again, and each kind has its own
/// cap.
fn next_line(counts: LineCounts, play: u64, call: Call) -> (LineCounts, Line) {
    let mut counts = if counts.play == play {
        counts
    } else {
        LineCounts {
            play,
            ..LineCounts::default()
        }
    };
    let written = match call {
        Call::Drop => &mut counts.drops,
        Call::Pass => &mut counts.passes,
    };
    let line = line_after(*written);
    *written = written.saturating_add(1);
    (counts, line)
}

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
    let line = LINE_COUNTS.with(|counts| {
        let (after, line) = next_line(counts.get(), play, call);
        counts.set(after);
        line
    });
    let what = match call {
        Call::Pass => "passed to the engine".to_string(),
        Call::Drop => format!("dropped, {} so far", dropped()),
    };
    let line = match line {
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
    /// are dropped while it is on anyone else.
    #[test]
    fn a_forced_pov_demo_drops_resets_only_off_its_recorder() {
        let on = |recorder| call_for_replayed(0, View::ForcedPov(recorder), Skip::On);
        assert_eq!(on(Recorder::InEye), Call::Pass);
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
        assert_eq!(basis_for(&forced), Basis::SpectatorsFile);
    }

    /// Live spectating replays nothing, whatever a file read for an earlier
    /// demo still says.
    #[test]
    fn live_spectating_ignores_a_left_over_file_reading() {
        let live = Facts {
            playing_back: false,
            recording: Some(Recording::Pov { recorder: 7 }),
            loaded_forced: Some(true),
            ..SEEN
        };
        assert_eq!(basis_for(&live), Basis::Live);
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

    /// Until the file says whose demo it is, every spectated load drops its
    /// resets, `dem_forcehltv 1` included: a forced POV demo delivers no
    /// weapon animations (#1755's round 3, POST), a spectator's recording
    /// left forced delivers all of them.
    #[test]
    fn until_the_file_is_read_every_spectated_load_drops() {
        for loaded_forced in [Some(true), Some(false), None] {
            let unread = Facts {
                loaded_forced,
                ..SEEN
            };
            assert_eq!(basis_for(&unread), Basis::NotRead, "{loaded_forced:?}");
            assert_eq!(view_for(&unread), View::Spectated, "{loaded_forced:?}");
        }
    }

    /// Loaded with `dem_forcehltv 0` and played as HLTV, it can only be a
    /// spectator's or proxy's recording, whatever the file reading says;
    /// with the load not seen (`playdemo`, an unmapped `DemoPlayer.dll`), the
    /// file decides.
    #[test]
    fn a_demo_loaded_unforced_is_a_spectators_whatever_the_file_says() {
        let pov_file = |loaded_forced| Facts {
            recording: Some(Recording::Pov { recorder: 7 }),
            loaded_forced,
            ..SEEN
        };
        assert_eq!(
            basis_for(&pov_file(Some(false))),
            Basis::PovFileLoadedUnforced
        );
        assert_eq!(view_for(&pov_file(Some(false))), View::Spectated);
        for loaded_forced in [Some(true), None] {
            assert_eq!(
                basis_for(&pov_file(loaded_forced)),
                Basis::ForcedPovFile { recorder: 7 }
            );
            assert_eq!(
                view_for(&pov_file(loaded_forced)),
                View::ForcedPov(Recorder::InEye)
            );
        }
    }

    /// A test's stand-in for the game: hands out `facts` and counts how
    /// often the file is asked.
    struct Given {
        facts: Facts,
        asked: Cell<u32>,
    }

    impl Sources for Given {
        fn match_pov(&self) -> bool {
            self.facts.match_pov
        }
        fn playing_back(&self) -> bool {
            self.facts.playing_back
        }
        fn spectate_only(&self) -> bool {
            self.facts.spectate_only
        }
        fn recording(&self) -> Option<Recording> {
            self.asked.set(self.asked.get() + 1);
            self.facts.recording
        }
        fn loaded_forced(&self) -> Option<bool> {
            self.facts.loaded_forced
        }
        fn in_eye(&self) -> Option<i32> {
            self.facts.in_eye
        }
    }

    fn given(facts: Facts) -> Given {
        Given {
            facts,
            asked: Cell::new(0),
        }
    }

    /// What the file says, the load and the first-person target all reach
    /// the facts and from there the view.
    #[test]
    fn the_files_recording_reaches_the_view() {
        let forced_pov = Facts {
            recording: Some(Recording::Pov { recorder: 7 }),
            loaded_forced: Some(true),
            in_eye: Some(7),
            ..SEEN
        };
        let game = given(forced_pov);
        let read = Facts::read_from(&game);
        assert_eq!(read, forced_pov);
        assert_eq!(game.asked.get(), 1);
        assert_eq!(view_for(&read), View::ForcedPov(Recorder::InEye));
        let unforced = given(Facts {
            loaded_forced: Some(false),
            ..forced_pov
        });
        assert_eq!(
            basis_for(&Facts::read_from(&unforced)),
            Basis::PovFileLoadedUnforced
        );
    }

    /// The file is asked only in a demo the engine plays as HLTV with match
    /// POV on; anywhere else it says nothing to the rule.
    #[test]
    fn the_file_is_asked_only_in_a_demo_played_as_hltv() {
        let pov_file = Facts {
            recording: Some(Recording::Pov { recorder: 7 }),
            ..SEEN
        };
        for facts in [
            Facts {
                match_pov: false,
                ..pov_file
            },
            Facts {
                playing_back: false,
                ..pov_file
            },
            Facts {
                spectate_only: false,
                ..pov_file
            },
        ] {
            let game = given(facts);
            assert_eq!(Facts::read_from(&game).recording, None, "{facts:?}");
            assert_eq!(game.asked.get(), 0, "{facts:?}");
        }
    }

    #[test]
    fn the_status_says_what_the_rule_sees() {
        let facts = Facts {
            recording: Some(Recording::Pov { recorder: 3 }),
            loaded_forced: Some(true),
            in_eye: Some(5),
            ..SEEN
        };
        assert_eq!(
            facts.describe(),
            "file: a POV demo recorded by player 3; loaded with dem_forcehltv: 1; first person on: player 5"
        );
        assert_eq!(
            SEEN.describe(),
            "file: not read; loaded with dem_forcehltv: not seen; first person on: player 7"
        );
        assert!(basis_for(&facts).why(Skip::On).contains("player 3"));
    }

    /// `0` is the setting for telling a gun problem from this rule, so at
    /// `0` the log and `ds_debug_status` never say a reset is dropped
    /// (#2043 review); at `1` they still do.
    #[test]
    fn at_0_the_reason_says_the_recorded_resets_reach_the_engine() {
        for basis in [
            Basis::SpectatorsFile,
            Basis::NotRead,
            Basis::PovFileLoadedUnforced,
            Basis::ForcedPovFile { recorder: 7 },
        ] {
            let off = basis.why(Skip::Off);
            assert!(!off.contains("dropped"), "{off}");
            assert!(off.contains(&format!("{NAME} is 0")), "{off}");
            assert!(off.contains("reaches the engine"), "{off}");
            assert!(basis.why(Skip::On).contains("dropped"), "{basis:?}");
        }
        // The bases that drop nothing read the same either way.
        for basis in [Basis::NotDriven, Basis::Live] {
            assert_eq!(basis.why(Skip::Off), basis.why(Skip::On));
        }
    }

    /// The reason is logged the first time in a play and when it changes,
    /// not for every replayed animation.
    #[test]
    fn the_rules_reason_is_logged_once_a_play_and_on_each_change() {
        let noted = Cell::new(None);
        assert!(newly_noted(&noted, 4, Basis::NotRead, Skip::On));
        assert!(!newly_noted(&noted, 4, Basis::NotRead, Skip::On));
        assert!(newly_noted(&noted, 4, Basis::SpectatorsFile, Skip::On));
        assert!(!newly_noted(&noted, 4, Basis::SpectatorsFile, Skip::On));
        // The next play of a demo says it again.
        assert!(newly_noted(&noted, 5, Basis::SpectatorsFile, Skip::On));
    }

    /// Flipping the switch mid-play logs the new line, which says what the
    /// rule now does.
    #[test]
    fn a_change_of_switch_is_newly_noted() {
        let noted = Cell::new(None);
        assert!(newly_noted(&noted, 4, Basis::SpectatorsFile, Skip::On));
        assert!(newly_noted(&noted, 4, Basis::SpectatorsFile, Skip::Off));
        assert!(!newly_noted(&noted, 4, Basis::SpectatorsFile, Skip::Off));
        assert!(newly_noted(&noted, 4, Basis::SpectatorsFile, Skip::On));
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

    /// `kind` lines in `play` from fresh counts.
    fn after(kind: Call, lines: u32, play: u64) -> LineCounts {
        (0..lines).fold(LineCounts::default(), |counts, _| {
            next_line(counts, play, kind).0
        })
    }

    #[test]
    fn a_new_play_logs_again() {
        let full = after(Call::Drop, LINES_PER_PLAY + 1, 3);
        assert_eq!(next_line(full, 3, Call::Drop).1, Line::Skip);
        let (counts, line) = next_line(full, 4, Call::Drop);
        assert_eq!(line, Line::Write);
        assert_eq!(
            counts,
            LineCounts {
                play: 4,
                drops: 1,
                passes: 0
            }
        );
    }

    #[test]
    fn drops_and_passes_are_capped_apart() {
        let drops_full = after(Call::Drop, LINES_PER_PLAY + 1, 3);
        assert_eq!(next_line(drops_full, 3, Call::Pass).1, Line::Write);
        let passes_full = after(Call::Pass, LINES_PER_PLAY, 3);
        assert_eq!(next_line(passes_full, 3, Call::Pass).1, Line::Last);
        assert_eq!(next_line(passes_full, 3, Call::Drop).1, Line::Write);
    }

    /// The cvar reaches the rule, on by default (#2042), and `0` still
    /// turns it off.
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

    /// Match POV switches the rule (#2042): with nothing set but match POV,
    /// a spectator's recorded reset is dropped; with match POV off it
    /// reaches the engine.
    #[test]
    fn match_pov_alone_drops_a_spectators_recorded_reset() {
        let _statics = super::super::tests::lock_statics();
        let spectators = |match_pov| Facts {
            match_pov,
            playing_back: true,
            spectate_only: true,
            recording: Some(Recording::Spectator),
            loaded_forced: Some(false),
            in_eye: Some(3),
        };
        let call = |match_pov| {
            call_for_replayed(
                RESET_SEQUENCE,
                view_for(&spectators(match_pov)),
                Skip::now(),
            )
        };
        assert_eq!(call(true), Call::Drop);
        assert_eq!(call(false), Call::Pass);
    }
}
