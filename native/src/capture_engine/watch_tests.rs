use super::*;
use crate::obs::log_tail::parse_marker;
use std::cell::Cell;

/// Done folders whose answers are set by the test, counting each read.
#[derive(Default)]
struct Folders {
    done: bool,
    trigger: bool,
    reads: Cell<u32>,
}

impl DoneFolders for Folders {
    fn done_marker(&self) -> bool {
        self.reads.set(self.reads.get() + 1);
        self.done
    }
    fn exit_trigger(&self) -> bool {
        self.reads.set(self.reads.get() + 1);
        self.trigger
    }
}

fn ago(secs: u64) -> Instant {
    Instant::now() - Duration::from_secs(secs)
}

/// An error box closes even a game the player had open, and then the
/// message says DoD Studio closed it; a launched game's message is the
/// box's summary alone (#1231).
#[test]
fn an_error_box_in_a_borrowed_game_says_the_game_was_closed() {
    let summary = "The game stopped on one of its own internal checks.";
    assert_eq!(dialog_failure_reason(summary, false), summary);
    let borrowed = dialog_failure_reason(summary, true);
    assert!(borrowed.starts_with(summary), "{borrowed}");
    assert!(
        borrowed.contains("closed the game you had open"),
        "{borrowed}"
    );
}

#[test]
fn a_batch_end_names_the_pipe_whenever_its_marker_arrived() {
    // Marker and exit-trigger folder both there by the same check.
    assert_eq!(
        completion_source(
            CompleteMarkers {
                pipe: true,
                obs: false
            },
            &Folders {
                trigger: true,
                ..Folders::default()
            }
        ),
        "BATCH_COMPLETE from the game events pipe"
    );
    assert_eq!(
        completion_source(
            CompleteMarkers {
                pipe: false,
                obs: true
            },
            &Folders::default()
        ),
        "BATCH_COMPLETE marker"
    );
    // No pipe (an old hook DLL, or GOLDSRC_HOOKS_EVENTS=0): the folder.
    assert_eq!(
        completion_source(
            CompleteMarkers::default(),
            &Folders {
                trigger: true,
                ..Folders::default()
            }
        ),
        "done marker: false, exit trigger: true"
    );
}

#[test]
fn obs_mode_polls_every_16_ms_and_the_rest_every_half_second() {
    assert_eq!(poll_interval(true), Duration::from_millis(16));
    assert_eq!(poll_interval(false), Duration::from_millis(500));
}

#[test]
fn a_check_is_due_the_first_time_and_then_once_its_interval_passed() {
    let every = Duration::from_secs(1);
    assert!(is_due(None, every));
    assert!(!is_due(Some(Instant::now()), every));
    assert!(is_due(Some(ago(1)), every));
}

#[test]
fn only_batch_complete_markers_say_the_batch_is_done() {
    let marker = |line: &str, via_pipe: bool| {
        let mut m = parse_marker(line).unwrap();
        m.via_pipe = via_pipe;
        m
    };
    let done_log = marker("[dod-studio] BATCH_COMPLETE", false);
    let done_pipe = marker("[dod-studio] BATCH_COMPLETE", true);
    let other = marker("[dod-studio] STOP_RECORD - Tick 5", true);

    let mut seen = CompleteMarkers::default();
    seen.on_marker(&other, true);
    seen.on_marker(&done_log, false);
    assert_eq!(
        seen,
        CompleteMarkers::default(),
        "the log's, outside OBS mode"
    );
    seen.on_marker(&done_log, true);
    assert_eq!(
        seen,
        CompleteMarkers {
            obs: true,
            pipe: false
        }
    );

    let mut seen = CompleteMarkers::default();
    seen.on_marker(&done_pipe, false);
    assert_eq!(
        seen,
        CompleteMarkers {
            obs: false,
            pipe: true
        }
    );
    seen.on_marker(&done_pipe, true);
    assert_eq!(
        seen,
        CompleteMarkers {
            obs: true,
            pipe: true
        }
    );
}

/// Done needs 11 whole seconds, then any one of the four signs; the
/// folders aren't read before then, nor after the first one found.
#[test]
fn a_batch_is_complete_after_its_first_ten_seconds_by_any_sign() {
    let folders = Folders {
        done: true,
        ..Default::default()
    };
    let none = CompleteMarkers::default();
    assert!(!batch_complete(
        Duration::from_millis(10_999),
        none,
        &folders
    ));
    assert_eq!(folders.reads.get(), 0, "too early to look");
    assert!(batch_complete(Duration::from_secs(11), none, &folders));
    assert_eq!(folders.reads.get(), 1, "the done marker was enough");

    let trigger = Folders {
        trigger: true,
        ..Default::default()
    };
    assert!(batch_complete(Duration::from_secs(11), none, &trigger));
    let nothing = Folders::default();
    assert!(!batch_complete(Duration::from_secs(60), none, &nothing));
    let obs = CompleteMarkers {
        obs: true,
        pipe: false,
    };
    let pipe = CompleteMarkers {
        obs: false,
        pipe: true,
    };
    assert!(batch_complete(Duration::from_secs(11), obs, &nothing));
    assert!(batch_complete(Duration::from_secs(11), pipe, &nothing));
}

#[test]
fn the_game_never_started_once_the_launcher_left_and_5_s_passed() {
    let nothing = Folders::default();
    let after = Duration::from_secs(6);
    assert!(game_never_started(true, false, after, &nothing));
    assert!(
        !game_never_started(false, false, after, &nothing),
        "launcher still up"
    );
    assert!(
        !game_never_started(true, true, after, &nothing),
        "the game was seen"
    );
    assert!(!game_never_started(
        true,
        false,
        Duration::from_millis(5_999),
        &nothing
    ));
    let done = Folders {
        done: true,
        ..Default::default()
    };
    assert!(!game_never_started(true, false, after, &done));
    let trigger = Folders {
        trigger: true,
        ..Default::default()
    };
    assert!(!game_never_started(true, false, after, &trigger));
}

#[test]
fn the_game_went_away_when_it_was_seen_and_nothing_says_done() {
    let nothing = Folders::default();
    let none = CompleteMarkers::default();
    assert!(game_went_away(true, false, none, &nothing));
    assert!(!game_went_away(false, false, none, &nothing), "never seen");
    assert!(!game_went_away(true, true, none, &nothing), "still up");
    assert_eq!(
        nothing.reads.get(),
        2,
        "read only on the one that got that far"
    );
    let pipe = CompleteMarkers {
        obs: false,
        pipe: true,
    };
    assert!(!game_went_away(true, false, pipe, &nothing));
    // The OBS-mode marker alone doesn't count here.
    let obs = CompleteMarkers {
        obs: true,
        pipe: false,
    };
    assert!(game_went_away(true, false, obs, &nothing));
    let done = Folders {
        done: true,
        ..Default::default()
    };
    assert!(!game_went_away(true, false, none, &done));
    let trigger = Folders {
        trigger: true,
        ..Default::default()
    };
    assert!(!game_went_away(true, false, none, &trigger));
}

#[test]
fn a_hold_is_sent_when_it_changes_and_retried_a_second_after_a_failure() {
    assert!(hold_send_due(true, true, false, None));
    assert!(hold_send_due(true, false, true, None));
    assert!(!hold_send_due(true, true, true, None), "already told");
    assert!(
        !hold_send_due(false, true, false, None),
        "a batch that can't hold now"
    );
    assert!(!hold_send_due(true, true, false, Some(Instant::now())));
    assert!(hold_send_due(true, true, false, Some(ago(1))));
}

/// #2014: a hold raised for clip 1 while the game starts waits for the
/// batch to run in the game: `ds_capture_batch start` drops a hold sent
/// before it, and the game then went on into clip 1. A patched batch can't
/// hold at all.
#[test]
fn a_hold_waits_for_the_batch_to_run_in_the_game() {
    use crate::game_handoff::StartState;
    for start in [
        StartState::Preparing,
        StartState::Pending,
        StartState::Failed,
    ] {
        assert!(!batch_can_hold(true, start), "{start:?}");
    }
    assert!(batch_can_hold(true, StartState::Sent));
    assert!(batch_can_hold(true, StartState::NotNeeded));
    assert!(!batch_can_hold(false, StartState::Sent), "a patched batch");
}

#[test]
fn the_console_log_warning_names_the_file_and_the_grace() {
    let text = console_log_not_written_text(Path::new("C:/Games/qconsole.log"));
    assert!(text.starts_with(
        "⚠️ **The engine is not writing its console log.** `C:/Games/qconsole.log` is unchanged 1 min 0 s after the game started"
    ));
    assert!(text.ends_with("or HLAE may not be passing the flag through to the game."));
}
