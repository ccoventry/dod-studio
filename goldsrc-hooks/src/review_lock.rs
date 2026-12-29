//! While Review highlights runs, the game's own demo controls are locked
//! (#826): the user can't seek, pause, change speed or load another demo from
//! the VCR bar, the Load Demo window or DoD Studio's in-game window, so the
//! only ways to move are the review's own (Yes / Maybe / No, Replay, Back,
//! Next, Stop and the Review tab's boxes).
//!
//! The lock lasts as long as the review holds `spectator_follow`'s lock (the
//! same lifetime as `spectator_buttons`): from `ds_demo_review start` to the
//! frame after it stops or ends. ESC and the Settings tab are left alone;
//! Stop on the Review tab is the way out.
//!
//! The console is locked the same way (#855): the commands and cvars that
//! move the demo or the camera ([`CONSOLE_DEMO`], [`CONSOLE_CAMERA`],
//! [`GUARDED_CVARS`]) are refused with [`console_note`], whoever types,
//! binds or sends them. The review's own `viewdemo` and camera line go
//! through the same commands, so it names them first ([`let_through`]); its
//! seeks, speed and pause call the demo player directly and never meet the
//! lock. The wrapping and the cvar guard are [`console`].
//!
//! This module holds what is decided by name, so the tests can check it; the
//! greying itself (vgui2's `Panel::SetEnabled`) is
//! `studio_panel/hook/lock_controls.rs`, and the code paths DoD Studio owns
//! (its tabs' Go / Load / Goto handlers) refuse on [`locked`] as well, since a
//! list's double-click doesn't check whether it is enabled.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "its callers are the 32-bit window's")
)]

pub mod console;

/// Whether a review is running, so the controls are locked.
pub fn locked() -> bool {
    crate::spectator_follow::review_holds()
}

/// What a refused click or key prints to the console.
pub const LOCKED_NOTE: &str =
    "the demo controls are locked while a review runs -- Stop on the Review tab unlocks them";

/// Where a lockable control sits: which window or tab it is a child of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// The game's VCR bar (GameUI's `CDemoPlayerDialog`).
    VcrBar,
    /// The game's own Load Demo window (`CDemoPlayerFileDialog`).
    LoadDemo,
    /// One of the hidden Load Demo windows that lend the Demos and
    /// Highlights tabs their list and Load / Go button, while it holds them.
    LendingList,
    /// DoD Studio's in-game window's playback strip.
    PlaybackTab,
    /// Its Demos or Highlights tab (the borrowed Load / Go button).
    ListTab,
}

/// The VCR bar's panel name, and the Load Demo window's (both builds'
/// `GameUI.dll` name their panels so).
pub const VCR_BAR: &str = "DemoPlayerDialog";
pub const LOAD_DEMO: &str = "DemoPlayerFileDialog";

/// The time slider, lent to the playback strip while that setting is on.
const TIME_SLIDER: &str = "TimeSlider";
/// The Load Demo window's button, lent (as Load or Go) to the Demos and
/// Highlights tabs.
const LOAD_BUTTON: &str = "LoadButton";

/// The playback strip's controls that seek, pause, change speed or load
/// (`ui/Playback.res`). Clear decals and "use this tab" stay.
const PLAYBACK_LOCKED: &[&str] = &[
    "startButton",
    "slowerButton",
    "stepbButton",
    "pauseButton",
    "playButton",
    "stepfButton",
    "fasterButton",
    "endButton",
    "stopButton",
    "EventsButton",
    "Back10Button",
    "Forward10Button",
    "HalfSpeedButton",
    "NormalSpeedButton",
    "GotoTime",
    "GotoButton",
    "ReloadButton",
    // Only in a layout edited before #899.
    LOAD_BUTTON,
    TIME_SLIDER,
];

/// Whether the control `name`, a child of `holder`, is greyed out during a
/// review. On the VCR bar that is the slider and every button: the stock
/// ones (`valve/resource/DemoPlayerDialog.res`: Load, Start, Slower, StepB,
/// Pause, Play, StepF, Faster, End, Stop, Master, Events, Save) and any a
/// layout adds, which by GameUI's own naming end in "Button". The window's
/// own frame buttons (`frame_close` and the like) and the labels don't.
pub fn locks(holder: Holder, name: &str) -> bool {
    match holder {
        Holder::VcrBar => {
            name.eq_ignore_ascii_case(TIME_SLIDER) || name.to_ascii_lowercase().ends_with("button")
        }
        Holder::LoadDemo | Holder::LendingList | Holder::ListTab => {
            name.eq_ignore_ascii_case(LOAD_BUTTON)
        }
        Holder::PlaybackTab => PLAYBACK_LOCKED
            .iter()
            .any(|locked| locked.eq_ignore_ascii_case(name)),
    }
}

/// The Review tab's controls that only act on a running review
/// (`ui/Review.res`): the answers, the moves, Stop and the boxes the answer
/// is read from. The other way round from the lock: they are greyed out
/// while no review runs, so the tab looks idle when it is.
pub const REVIEW_ONLY: &[&str] = &[
    "YesButton",
    "MaybeButton",
    "NoButton",
    "ReplayButton",
    "BackButton",
    "NextButton",
    "StopButton",
    "ReviewFrom",
    "ReviewTo",
    "ReviewNote",
];

/// Whether a console line a playback strip button runs (`engine <line>`) moves
/// the demo: a seek, a speed change, a reload or another demo.
pub fn moves_the_demo(line: &str) -> bool {
    let Some(first) = line.split_whitespace().next() else {
        return false;
    };
    [
        crate::demo_seek::SEEK_TO_NAME,
        crate::demo_seek::SEEK_BY_NAME,
        crate::demo_seek::SKIP_BETWEEN_NAME,
        crate::demo_reload::NAME,
        "dem_speed",
        "demo_pause",
        "demo_resume",
        "demo_togglepause",
        "viewdemo",
        "playdemo",
        "timedemo",
        "stop",
        "disconnect",
    ]
    .iter()
    .any(|name| name.eq_ignore_ascii_case(first))
}

/// Console commands refused while a review runs (#855), because each moves
/// the demo: seeks, speed, pause, or another demo (or no demo) in its place.
/// Typed, bound, run from a `.cfg` or sent over the game's pipe, they all go
/// through the same handler, so all are refused; the review's own lines are
/// let through ([`let_through`]). `dem_*` are DemoPlayer.dll's (both builds);
/// the rest the engine's, read from `cmdlist` on both builds. `quit` stays.
pub const CONSOLE_DEMO: &[&str] = &[
    crate::demo_seek::SEEK_TO_NAME,
    crate::demo_seek::SEEK_BY_NAME,
    crate::demo_reload::NAME,
    "dem_jump",
    "dem_speed",
    "dem_pause",
    "dem_start",
    "viewdemo",
    "playdemo",
    "timedemo",
    "stopdemo",
    "startdemos",
    "demos",
    "stop",
    "disconnect",
    "connect",
    "retry",
    "reconnect",
    "map",
    "changelevel",
    "changelevel2",
    "restart",
    "reload",
    "load",
];

/// Console commands refused while a review runs because each moves the
/// camera: the spectator mode and target, the director, a third-person or
/// free camera, or playing a POV demo as HLTV.
pub const CONSOLE_CAMERA: &[&str] = &[
    crate::spectator_follow::TARGET_NAME,
    "spec_mode",
    "spec_autodirector",
    "dem_forcehltv",
    "thirdperson",
    "mirv_input",
    "mirv_campath",
];

/// Cvars that move the demo or the camera. A cvar has no handler to wrap, so
/// a typed value is put back the frame it changes: `host_framerate` sets
/// how much demo time each frame plays, `spec_autodirector_internal` lets
/// the demo's director move the camera. (`chase_active` would be one, but the
/// engine itself refuses it in a demo: "Can't set chase_active in
/// multiplayer".) The note is printed once per cvar per review, since HLAE
/// sets `host_framerate` every frame while it records.
pub const GUARDED_CVARS: &[&str] = &["host_framerate", "spec_autodirector_internal"];

/// Whether the console command `name` is refused while a review runs.
pub fn console_locks(name: &str) -> bool {
    CONSOLE_DEMO
        .iter()
        .chain(CONSOLE_CAMERA)
        .any(|locked| locked.eq_ignore_ascii_case(name))
}

/// The line a refused command or cvar prints to the console.
pub fn console_note(name: &str) -> String {
    format!(
        "{name} is locked while a review runs -- Stop on the Review tab, or {} stop, ends the review\n",
        crate::review::NAME
    )
}

/// The `;`- or newline-separated commands of a console line, in order,
/// quotes respected as the engine's own split does.
fn commands(line: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let mut rest = Some(line);
    std::iter::from_fn(move || {
        let part = rest?;
        for (i, c) in part.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ';' | '\n' if !quoted => {
                    rest = Some(&part[i + 1..]);
                    return Some(&part[..i]);
                }
                _ => {}
            }
        }
        rest = None;
        Some(part)
    })
}

/// The lockable commands in a console line, lowercased, in order: the first
/// word of each of its [`commands`].
pub fn lockable_in(line: &str) -> Vec<String> {
    commands(line)
        .filter_map(|command| command.split_whitespace().next())
        .filter(|first| console_locks(first))
        .map(str::to_ascii_lowercase)
        .collect()
}

/// The events-pipe label that tells Studio the game refused a line it sent
/// (#880), naming the first locked command in it. Studio's
/// `native::review_queue::parse_event` reads it as a `refused` review event.
pub fn refused_label(command: &str) -> String {
    format!("REVIEW_REFUSED\t{command}")
}

/// Studio's lines read in one frame, checked against the lock in the order
/// they came (#2129). A batch sent to an open game stops the review and then
/// disconnects in one message (`native::patch::batch_reuse::REUSE_LINES`),
/// but the stop only goes into the command buffer, so the review still holds
/// the lock when the next line is read. The lines after Studio's own stop (a
/// lone `ds_demo_review stop` command, the last review command of a line that
/// runs) go into the buffer after it and run once it has ended the review, so
/// they are not refused. Any other `ds_demo_review` command after it locks
/// them again, from the next command on, in its own line too: a start may
/// begin a new review, and the rest are left to the lock. All this only
/// matters when a review was running as the frame began; a start read while
/// none runs locks nothing this frame.
#[derive(Debug, Default)]
pub struct StudioLines {
    stop_queued: bool,
}

impl StudioLines {
    /// The locked commands in a line Studio sent over the game's pipe, given
    /// whether a review runs, unless Studio's own stop came before them in
    /// this frame. The line is refused whole when there are any: Studio's
    /// lines are one command each, and half a line run is worse than none.
    /// Remembers the last review command of a line that runs; a refused line
    /// never reaches the buffer, so it changes nothing.
    pub fn refused(&mut self, locked: bool, line: &str) -> Vec<String> {
        let mut stop_queued = self.stop_queued;
        let mut last_review = None;
        let mut refused = Vec::new();
        for command in commands(line) {
            let mut words = command.split_whitespace();
            let Some(first) = words.next() else {
                continue;
            };
            if first.eq_ignore_ascii_case(crate::review::NAME) {
                let stop = words.next().is_some_and(|w| w.eq_ignore_ascii_case("stop"))
                    && words.next().is_none();
                // A stop counts from the next line, since Studio's lines are
                // refused whole; anything else locks the rest of this one.
                if !stop {
                    stop_queued = false;
                }
                last_review = Some(stop);
            } else if locked && !stop_queued && console_locks(first) {
                refused.push(first.to_ascii_lowercase());
            }
        }
        if refused.is_empty()
            && let Some(stops) = last_review
        {
            self.stop_queued = stops;
        }
        refused
    }
}

/// Refuses a line Studio sent during a review (#880): the console gets the
/// same note a typed command gets, and Studio, when it is reading the events
/// pipe, gets [`refused_label`] so it can say so. The line never reaches the
/// command buffer, so it can't use up one of the review's own
/// [`let_through`] names. `frame` holds the lines read before it this frame
/// ([`StudioLines`]). Returns whether it was refused.
pub fn refuse_from_studio(frame: &mut StudioLines, line: &str) -> bool {
    let refused = frame.refused(locked(), line);
    let Some(first) = refused.first() else {
        return false;
    };
    for name in &refused {
        crate::commands::console_notice(&console_note(name));
    }
    unsafe { crate::debug::report(&refused_from_studio_line(line)) };
    // Unread, a queued line would reach the next reader, maybe a later
    // review's: only say it to a Studio listening now.
    if crate::events::studio_connected() {
        crate::events::send(&refused_label(first));
    }
    true
}

/// The hook log's line for a line [`refuse_from_studio`] refused: a
/// password's value is hidden (#1955).
fn refused_from_studio_line(line: &str) -> String {
    format!(
        "review_lock: refused \"{}\" from Studio during a review",
        crate::command_mask::masked(line).escape_debug()
    )
}

/// The review's own locked commands, queued and not yet run. Commands run
/// on the game's main thread; the lock is never held across a call out.
static OWN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn own() -> std::sync::MutexGuard<'static, Vec<String>> {
    lock_recover::lock_or_recover(&OWN)
}

/// Called with a console line the hook itself is about to queue (the
/// review's `viewdemo`, its camera line after a seek): each lockable command
/// in it runs once without being refused. Nothing while no review runs.
pub fn let_through(line: &str) {
    if locked() {
        own().extend(lockable_in(line));
    }
}

/// Forgets the review's queued lines, once it ends.
pub fn forget_own() {
    own().clear();
}

/// Whether the command `name`, about to run, is refused: a locked one while
/// a review runs, unless it is one the review queued itself.
pub fn refuses(name: &str) -> bool {
    decide(locked(), &mut own(), name)
}

fn decide(locked: bool, own: &mut Vec<String>, name: &str) -> bool {
    if !locked || !console_locks(name) {
        return false;
    }
    match own.iter().position(|n| n.eq_ignore_ascii_case(name)) {
        Some(at) => {
            own.remove(at);
            false
        }
        None => true,
    }
}

/// One control the lock greyed out, and whether it was enabled before, so
/// the release puts back exactly that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub panel: u32,
    pub name: String,
    pub was_enabled: bool,
}

/// What to do with a lockable control found this frame while locked, given
/// what the lock already holds: `Some(was)` to remember a new one, and
/// whether to grey it out now (GameUI may have enabled it again).
pub fn on_sight(held: &[Held], panel: u32, name: &str, enabled: bool) -> (Option<bool>, bool) {
    let known = held.iter().any(|h| h.panel == panel && h.name == name);
    ((!known).then_some(enabled), enabled)
}

/// Whether a control found at release gets enabled again: only one the lock
/// greyed out (same panel and name) that was enabled before it.
pub fn restores(held: &[Held], panel: u32, name: &str) -> bool {
    held.iter()
        .any(|h| h.panel == panel && h.name == name && h.was_enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refused line that sets a password is logged without its value
    /// (#1955).
    #[test]
    fn a_refused_password_line_is_logged_without_its_value() {
        assert_eq!(
            refused_from_studio_line("rcon_password hunter2"),
            "review_lock: refused \"rcon_password <hidden>\" from Studio during a review"
        );
        assert_eq!(
            refused_from_studio_line("ds_hud 0"),
            "review_lock: refused \"ds_hud 0\" from Studio during a review"
        );
    }

    #[test]
    fn every_stock_vcr_bar_control_that_moves_the_demo_is_locked() {
        for name in [
            "LoadButton",
            "StartButton",
            "SlowerButton",
            "StepBButton",
            "PauseButton",
            "PlayButton",
            "StepFButton",
            "FasterButton",
            "EndButton",
            "StopButton",
            "TimeSlider",
            "MasterButton",
            "EventsButton",
            "SaveButton",
            // dod_addon's own -10 s / +10 s row.
            "Back10Button",
        ] {
            assert!(locks(Holder::VcrBar, name), "{name}");
        }
    }

    #[test]
    fn the_bar_keeps_its_labels_and_frame_chrome() {
        for name in [
            "TimeLabel",
            "frame_close",
            "frame_minimize",
            "frame_menu",
            "frame_caption",
            "frame_topGrip",
            "StudioLoadPercent",
            "StudioLoadProgress",
        ] {
            assert!(!locks(Holder::VcrBar, name), "{name}");
        }
    }

    #[test]
    fn the_playback_tab_locks_what_moves_the_demo_and_keeps_the_rest() {
        let res = include_str!("../ui/Playback.res");
        for name in PLAYBACK_LOCKED {
            if ![TIME_SLIDER, LOAD_BUTTON].contains(name) {
                assert!(
                    res.contains(&format!("\"{name}\"")),
                    "{name} is not in Playback.res"
                );
            }
            assert!(locks(Holder::PlaybackTab, name));
        }
        for name in ["DecalsButton", "EnablePlaybackButton", "TimeLabel", "Hint"] {
            assert!(!locks(Holder::PlaybackTab, name), "{name}");
        }
    }

    #[test]
    fn the_list_tabs_lock_only_their_borrowed_load_button() {
        for holder in [Holder::ListTab, Holder::LendingList, Holder::LoadDemo] {
            assert!(locks(holder, "LoadButton"));
            for name in [
                "DemoList",
                "DemoBack",
                "DemoUp",
                "DemoPlace",
                "StreakPlayer",
            ] {
                assert!(!locks(holder, name), "{name}");
            }
        }
    }

    #[test]
    fn the_review_only_controls_are_all_on_the_review_tab() {
        let res = include_str!("../ui/Review.res");
        for name in REVIEW_ONLY {
            assert!(
                res.contains(&format!("\"{name}\"")),
                "{name} is not in Review.res"
            );
        }
        // The labels stay: they say there is no review.
        for name in ["ReviewHeading", "ReviewDetail", "ReviewHint"] {
            assert!(!REVIEW_ONLY.contains(&name), "{name}");
        }
    }

    #[test]
    fn seeks_speed_and_loads_move_the_demo() {
        for line in [
            "ds_demo_seek_by -10",
            "ds_demo_seek_by 10",
            "ds_demo_seek_to 1850",
            "dem_speed 0.5",
            "ds_demo_reload",
            "viewdemo x",
        ] {
            assert!(moves_the_demo(line), "{line}");
        }
        for line in ["ds_map_clear_decals", "ds_ui_viewdemo_in_panel 1", "", "  "] {
            assert!(!moves_the_demo(line), "{line:?}");
        }
    }

    #[test]
    fn every_seek_load_and_camera_command_is_locked_at_the_console() {
        for name in [
            "ds_demo_seek_to",
            "ds_demo_seek_by",
            "ds_demo_reload",
            "DEM_JUMP",
            "dem_speed",
            "dem_pause",
            "viewdemo",
            "playdemo",
            "stop",
            "disconnect",
            "ds_spec_target",
            "spec_mode",
            "spec_autodirector",
            "mirv_input",
        ] {
            assert!(console_locks(name), "{name}");
        }
        for name in [
            crate::review::NAME,
            "quit",
            "ds_ui_panel",
            "ds_map_clear_decals",
            "toggleconsole",
            "+attack",
            "spec_pip",
            "echo",
            "ds_demo_seek_skip_between",
        ] {
            assert!(!console_locks(name), "{name}");
        }
    }

    #[test]
    fn the_console_lock_knows_every_command_the_controls_lock() {
        // What the playback strip's buttons refuse, where the name exists in a
        // build (hw.dll and DemoPlayer.dll have no `demo_pause` family).
        for line in [
            "ds_demo_seek_to 1",
            "ds_demo_seek_by 1",
            "ds_demo_reload",
            "dem_speed 1",
            "viewdemo x",
            "playdemo x",
            "timedemo x",
            "stop",
            "disconnect",
        ] {
            assert!(moves_the_demo(line));
            assert_eq!(lockable_in(line).len(), 1, "{line}");
        }
    }

    #[test]
    fn a_line_names_each_locked_command_it_runs() {
        assert_eq!(
            lockable_in("spec_mode 4; ds_spec_target 7\n"),
            ["spec_mode", "ds_spec_target"]
        );
        assert_eq!(lockable_in("viewdemo \"../a;b/demo\"\n"), ["viewdemo"]);
        assert_eq!(
            lockable_in("echo hi; Dem_Speed 2;ds_ui_panel review"),
            ["dem_speed"]
        );
        assert!(lockable_in("").is_empty());
    }

    #[test]
    fn the_reviews_own_command_runs_once_and_a_typed_one_is_refused() {
        let mut own = vec!["spec_mode".to_string(), "viewdemo".to_string()];
        assert!(!decide(true, &mut own, "SPEC_MODE"));
        assert_eq!(own, ["viewdemo"]);
        // The same command again is the user's.
        assert!(decide(true, &mut own, "spec_mode"));
        assert!(!decide(true, &mut own, "viewdemo"));
        assert!(decide(true, &mut own, "viewdemo"));
        // Not locked: nothing is refused or used up.
        let mut own = vec!["spec_mode".to_string()];
        assert!(!decide(false, &mut own, "spec_mode"));
        assert_eq!(own.len(), 1);
        // A command the lock doesn't cover always runs.
        assert!(!decide(true, &mut own, "ds_ui_panel"));
    }

    /// Launch Preview's `viewdemo` and a seek are refused whole during a
    /// review; nothing is refused without one, or for an unlocked command.
    #[test]
    fn studio_lines_are_refused_whole_during_a_review() {
        assert_eq!(
            StudioLines::default().refused(true, "viewdemo \"../a b/demo\""),
            ["viewdemo"]
        );
        assert_eq!(
            StudioLines::default().refused(true, "ds_demo_seek_to 1850"),
            ["ds_demo_seek_to"]
        );
        assert_eq!(
            StudioLines::default().refused(true, "echo a; spec_mode 4"),
            ["spec_mode"]
        );
        assert!(
            StudioLines::default()
                .refused(false, "viewdemo x")
                .is_empty()
        );
        for line in [
            "ds_ui_panel highlights",
            "ds_player_overrides 1",
            "ds_demo_review stop",
            "ds_demo_review start \"C:/q.tsv\"",
        ] {
            assert!(
                StudioLines::default().refused(true, line).is_empty(),
                "{line}"
            );
        }
    }

    /// A batch sent to the open game (#725, #2129) stops the review and then
    /// disconnects in one message: its lines are `native`'s `REUSE_LINES`.
    #[test]
    fn a_batch_that_stops_the_review_first_is_not_refused_its_disconnect() {
        let mut frame = StudioLines::default();
        for line in [
            "ds_demo_review stop",
            "ds_capture_batch stop",
            "disconnect",
            "exec dodstudio_helper.cfg",
        ] {
            assert!(frame.refused(true, line).is_empty(), "{line}");
        }
    }

    #[test]
    fn a_disconnect_with_no_stop_before_it_is_refused() {
        let mut frame = StudioLines::default();
        assert!(frame.refused(true, "ds_capture_batch stop").is_empty());
        assert_eq!(frame.refused(true, "disconnect"), ["disconnect"]);
    }

    #[test]
    fn a_stop_lets_through_only_the_lines_after_it() {
        let mut frame = StudioLines::default();
        assert_eq!(frame.refused(true, "disconnect"), ["disconnect"]);
        assert!(frame.refused(true, "ds_demo_review stop").is_empty());
        assert!(frame.refused(true, "disconnect").is_empty());
    }

    #[test]
    fn a_review_started_after_the_stop_locks_the_lines_after_it() {
        let mut frame = StudioLines::default();
        assert!(frame.refused(true, "DS_DEMO_REVIEW Stop").is_empty());
        assert!(
            frame
                .refused(true, "ds_demo_review start \"C:/q.tsv\"")
                .is_empty()
        );
        assert_eq!(frame.refused(true, "viewdemo x"), ["viewdemo"]);
    }

    #[test]
    fn only_the_reviews_own_stop_line_counts_as_a_stop() {
        for line in [
            "echo ds_demo_review stop",
            "ds_demo_review",
            "ds_demo_review stop now",
            "ds_capture_batch stop",
        ] {
            let mut frame = StudioLines::default();
            frame.refused(true, line);
            assert_eq!(frame.refused(true, "disconnect"), ["disconnect"], "{line}");
        }
        // A stop sharing its line with a locked command counts as a stop
        // command, but the line is refused whole, so it never runs: the stop
        // stops nothing and the next line is still refused.
        let mut frame = StudioLines::default();
        assert_eq!(
            frame.refused(true, "ds_demo_review stop; disconnect"),
            ["disconnect"]
        );
        assert_eq!(frame.refused(true, "disconnect"), ["disconnect"]);
    }

    #[test]
    fn a_review_started_later_in_a_line_locks_the_lines_after_it() {
        let mut frame = StudioLines::default();
        assert!(frame.refused(true, "ds_demo_review stop").is_empty());
        assert!(
            frame
                .refused(true, "echo a; ds_demo_review start \"C:/q.tsv\"")
                .is_empty()
        );
        assert_eq!(frame.refused(true, "viewdemo x"), ["viewdemo"]);
    }

    /// A start locks the rest of its own line, and a refused line never runs,
    /// so the stop before it still stands.
    #[test]
    fn a_refused_line_changes_nothing() {
        let mut frame = StudioLines::default();
        assert!(frame.refused(true, "ds_demo_review stop").is_empty());
        assert_eq!(
            frame.refused(true, "ds_demo_review start q; viewdemo x"),
            ["viewdemo"]
        );
        assert!(frame.refused(true, "disconnect").is_empty());
    }

    #[test]
    fn a_stop_inside_quotes_is_not_a_stop() {
        let mut frame = StudioLines::default();
        assert!(
            frame
                .refused(true, "echo \"x;ds_demo_review stop;\"")
                .is_empty()
        );
        assert_eq!(frame.refused(true, "disconnect"), ["disconnect"]);
        assert_eq!(lockable_in("viewdemo \"a;disconnect\""), ["viewdemo"]);
    }

    #[test]
    fn every_other_review_command_locks_again() {
        for line in [
            "ds_demo_review yes",
            "ds_demo_review next",
            "ds_demo_review",
            "ds_demo_review stop now",
            "ds_demo_review stop; ds_demo_review start q",
        ] {
            let mut frame = StudioLines::default();
            assert!(frame.refused(true, "ds_demo_review stop").is_empty());
            assert!(frame.refused(true, line).is_empty(), "{line}");
            assert_eq!(frame.refused(true, "disconnect"), ["disconnect"], "{line}");
        }
        // The last review command of a line decides.
        let mut frame = StudioLines::default();
        assert!(
            frame
                .refused(true, "ds_demo_review start q; ds_demo_review stop")
                .is_empty()
        );
        assert!(frame.refused(true, "disconnect").is_empty());
    }

    /// Studio's `native::review_queue` parses this exact line.
    #[test]
    fn the_refused_label_names_the_command() {
        assert_eq!(refused_label("viewdemo"), "REVIEW_REFUSED\tviewdemo");
    }

    #[test]
    fn the_note_says_how_to_end_the_review() {
        let note = console_note("spec_mode");
        assert!(note.starts_with("spec_mode is locked while a review runs"));
        assert!(note.contains("ds_demo_review stop"));
        assert!(note.ends_with('\n'));
        assert!(
            crate::commands::notice_line(&note)
                .starts_with("[DoD Studio] spec_mode is locked while a review runs")
        );
    }

    #[test]
    fn a_control_is_remembered_once_and_greyed_whenever_enabled() {
        let mut held = Vec::new();
        assert_eq!(on_sight(&held, 7, "PlayButton", true), (Some(true), true));
        held.push(Held {
            panel: 7,
            name: "PlayButton".into(),
            was_enabled: true,
        });
        // Already greyed: nothing to do.
        assert_eq!(on_sight(&held, 7, "PlayButton", false), (None, false));
        // GameUI enabled it again: grey it, keep the first state.
        assert_eq!(on_sight(&held, 7, "PlayButton", true), (None, true));
        // A control that was disabled before the review stays so.
        assert_eq!(
            on_sight(&held, 8, "SaveButton", false),
            (Some(false), false)
        );
    }

    #[test]
    fn the_release_enables_only_what_was_enabled_before() {
        let held = vec![
            Held {
                panel: 7,
                name: "PlayButton".into(),
                was_enabled: true,
            },
            Held {
                panel: 8,
                name: "SaveButton".into(),
                was_enabled: false,
            },
        ];
        assert!(restores(&held, 7, "PlayButton"));
        assert!(!restores(&held, 8, "SaveButton"));
        // A new panel at a reused handle is not the one greyed.
        assert!(!restores(&held, 7, "TimeSlider"));
        assert!(!restores(&held, 9, "PlayButton"));
    }
}
