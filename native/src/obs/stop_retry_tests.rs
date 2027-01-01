use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::json;

use super::super::ObsSession;
use super::super::fake_obs::{FakeObs, Reply, serve_stopping, serve_while};
use super::super::reconnect::{LAST_TRY_ENDS_WITHIN, RECONNECT_WITHIN};
use super::super::take_state;
use super::*;
use crate::patch::ObsConfig;
use crate::test_support::Scratch;

/// What OBS is up to once Studio's first stop has lost its connection.
#[derive(Debug, Clone, Default)]
struct AfterTheDrop {
    /// The folder it records into, `None` when it isn't recording.
    recording_into: Option<PathBuf>,
    /// The first stop did arrive: OBS finishes after it has been asked this
    /// often whether it records.
    finishes_after_asks: Option<usize>,
    /// The first stop did arrive, and OBS takes a while to finish: it refuses
    /// the second stop, and has finished once it has been asked twice more.
    refuses_second_stop: bool,
    /// The connection drops at the second stop too.
    drops_again: bool,
    /// How many calls OBS's WebSocket server turns away before it is back.
    turns_away: usize,
    /// OBS's WebSocket server was switched off: it lets nobody in until the
    /// dropped connection has ended (`serve_stopping`).
    server_stops: bool,
}

/// A clip being recorded, whose OBS drops the connection at its stop.
struct Clip {
    session: ObsSession,
    obs: FakeObs,
    block: PathBuf,
    dest: PathBuf,
    _root: Scratch,
}

const OBS_NAME: &str = "2026-12-29 05-00-00.mp4";

fn dropped_at_the_stop(name: &str, after: impl FnOnce(&Path) -> AfterTheDrop) -> Clip {
    let root = Scratch::new(format_args!("obs_stop_{name}"));
    let block = root.join("chain_01_b0");
    let dest = block.join("take0000").join("all");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join(OBS_NAME), b"clip").unwrap();

    let after = after(&dest);
    let calls = AtomicUsize::new(0);
    let turned_away = 1..=after.turns_away;
    let server_stops = after.server_stops;
    // The session's own connection is call 0.
    let on = move || !turned_away.contains(&calls.fetch_add(1, Ordering::SeqCst));
    let obs_state = Arc::new(Mutex::new(after));
    let file = dest.join(OBS_NAME).to_string_lossy().into_owned();
    let (mut stops, mut asks) = (0, 0);
    let answers = move |kind: &str, _: &serde_json::Value| {
        let mut now = obs_state.lock().unwrap();
        Some(match kind {
            "StopRecord" => {
                stops += 1;
                if stops == 1 || now.drops_again {
                    return None;
                }
                if now.refuses_second_stop {
                    now.finishes_after_asks = Some(asks + 2);
                    return Some(Reply::err("not recording"));
                }
                now.recording_into = None;
                Reply::ok(json!({ "outputPath": file }))
                    .then_record_state("OBS_WEBSOCKET_OUTPUT_STOPPED")
            }
            "GetRecordStatus" => {
                asks += 1;
                if now.finishes_after_asks.is_some_and(|n| asks > n) {
                    now.recording_into = None;
                }
                Reply::ok(json!({ "outputActive": now.recording_into.is_some() }))
            }
            "GetRecordDirectory" => {
                // OBS may hand the folder back in its own spelling.
                let folder = now.recording_into.clone().unwrap_or_default();
                Reply::ok(json!({ "recordDirectory": format!("{}/", folder.display()) }))
            }
            "StartRecord" => Reply::ok(json!({})).then_record_state("OBS_WEBSOCKET_OUTPUT_STARTED"),
            _ => Reply::ok(json!({})),
        })
    };
    let obs = if server_stops {
        serve_stopping(answers)
    } else {
        serve_while(on, answers)
    };
    let port = obs.url.rsplit_once(':').unwrap().1.parse().unwrap();
    let cfg = ObsConfig {
        port,
        ..ObsConfig::default()
    };
    let next = vec![vec![root.join("chain_01_b1")]];
    let session = ObsSession::recording_over_for_test(cfg, &dest, Instant::now(), next);
    Clip {
        session,
        obs,
        block,
        dest,
        _root: root,
    }
}

impl Clip {
    fn stop(&mut self) {
        self.session.on_marker(&marker("STOP_RECORD - Tick 900"));
    }

    #[track_caller]
    fn assert_whole(&mut self) {
        let skipped = &self.session.skipped;
        assert_eq!(self.session.recorded.len(), 1, "skipped: {skipped:?}");
        assert!(!self.session.recorded[0].salvaged);
        assert_eq!(self.session.recorded[0].video, self.dest.join("video.mp4"));
        assert_eq!(self.session.take_salvaged(), Vec::<PathBuf>::new());
        assert!(!self.session.is_dead());
        assert_eq!(take_state::partial_take(&self.block), None);
    }

    /// The take's state on disk, ms its video runs on past the clip.
    fn ran_on_ms(&self) -> Option<u64> {
        take_state::read(&self.block).and_then(|state| state.ran_on_ms)
    }

    /// What OBS left is kept as a partial take.
    #[track_caller]
    fn assert_partial(&mut self) {
        assert_eq!(self.session.take_salvaged(), vec![self.block.clone()]);
        assert!(take_state::is_salvaged(&self.block));
        assert!(self.session.recorded.iter().all(|r| r.salvaged));
        assert!(self.dest.join("video.mp4").is_file());
    }
}

fn marker(line: &str) -> crate::obs::Marker {
    super::super::log_tail::parse_marker(&format!("[dod-studio] {line}")).unwrap()
}

/// The stop never reached OBS: it still records the clip, so the second one
/// ends it and the batch goes on to its next clip.
#[test]
fn a_clip_obs_still_records_after_the_drop_is_stopped_and_whole() {
    let mut clip = dropped_at_the_stop("still_recording", |dest| AfterTheDrop {
        recording_into: Some(dest.to_path_buf()),
        ..Default::default()
    });
    clip.stop();
    clip.assert_whole();
    assert_eq!(clip.obs.sent("StopRecord"), 2);
    let ran_on = clip.ran_on_ms().expect("its length has a reason");
    assert!(ran_on >= FIRST_STOP_FINISHES_WITHIN.as_millis() as u64);

    clip.session.on_marker(&marker("AUDIO_SYNC - Tick 1800"));
    assert_eq!(clip.obs.sent("StartRecord"), 1);
    assert!(clip.session.take_unrecorded().is_empty());
}

/// OBS's WebSocket server switched off and on in OBS's own window: its stop
/// waits for the old connection to end, so that is closed before the first
/// try.
#[test]
fn obs_gets_its_old_connection_closed_before_it_is_tried_again() {
    let mut clip = dropped_at_the_stop("server_waits", |dest| AfterTheDrop {
        recording_into: Some(dest.to_path_buf()),
        server_stops: true,
        ..Default::default()
    });
    clip.session.reconnect_within = Duration::from_secs(3);
    clip.stop();
    clip.assert_whole();
}

/// A server that goes off as Studio sends the stop is back some seconds
/// later, while OBS records on.
#[test]
fn a_clip_whose_obs_is_back_seconds_later_is_whole() {
    let mut clip = dropped_at_the_stop("server_off_and_on", |dest| AfterTheDrop {
        recording_into: Some(dest.to_path_buf()),
        turns_away: 3,
        ..Default::default()
    });
    clip.session.reconnect_within = RECONNECT_WITHIN;
    clip.stop();
    clip.assert_whole();
    assert_eq!(clip.obs.sent("StopRecord"), 2);
    let ran_on = Duration::from_millis(clip.ran_on_ms().expect("its length has a reason"));
    assert!(ran_on > FIRST_STOP_FINISHES_WITHIN + Duration::from_secs(1));
}

/// The stop did reach OBS and only its answer was lost: no second stop, which
/// would cut off what OBS is still encoding.
#[test]
fn a_clip_obs_is_already_finishing_is_whole_without_a_second_stop() {
    let mut clip = dropped_at_the_stop("finishing", |dest| AfterTheDrop {
        recording_into: Some(dest.to_path_buf()),
        finishes_after_asks: Some(2),
        ..Default::default()
    });
    clip.stop();
    clip.assert_whole();
    assert_eq!(clip.obs.sent("StopRecord"), 1);
    assert_eq!(take_state::read(&clip.block), None, "it ends with the clip");
}

/// OBS far behind on encoding (#2027) refuses the second stop, since it is
/// still finishing the first.
#[test]
fn a_stop_refused_because_obs_is_already_finishing_is_whole() {
    let mut clip = dropped_at_the_stop("refused", |dest| AfterTheDrop {
        recording_into: Some(dest.to_path_buf()),
        refuses_second_stop: true,
        ..Default::default()
    });
    clip.stop();
    clip.assert_whole();
    assert_eq!(clip.obs.sent("StopRecord"), 2);
    assert_eq!(take_state::read(&clip.block), None, "it ends with the clip");
}

/// Long enough for the slowest stop measured (4.5 s, #2027), and short enough
/// that the next clip's start is still inside the game's wait for it. The
/// second stop (about 1.06 s measured) and the setup before that start (0.35 s)
/// aren't counted: with the longest reconnect they use up what is left. The
/// game's wait only starts at the next clip, a second or more after the stop,
/// and a start that is late all the same is caught (`ObsSession::check_start`).
#[test]
fn the_first_stop_gets_its_time_within_the_games_wait() {
    use super::super::client::{GAME_RECORDING_WAIT_MAX, RECORD_START_FIRST_WAIT};
    assert!(FIRST_STOP_FINISHES_WITHIN > Duration::from_millis(4500));
    let next_start = FIRST_STOP_FINISHES_WITHIN + RECORD_SETTLE_TIMEOUT + RECORD_START_FIRST_WAIT;
    assert!(next_start < GAME_RECORDING_WAIT_MAX);
    // An OBS that took all of the reconnect's time to come back.
    let late_obs = RECONNECT_WITHIN + LAST_TRY_ENDS_WITHIN;
    let next_start = late_obs + FIRST_STOP_FINISHES_WITHIN + RECORD_START_FIRST_WAIT;
    assert!(next_start < GAME_RECORDING_WAIT_MAX);
}

/// OBS closed and was opened again: nobody knows when the clip's recording
/// ended, so it is partial, but the batch has its OBS back.
#[test]
fn a_clip_obs_no_longer_records_is_partial_and_the_batch_goes_on() {
    let mut clip = dropped_at_the_stop("restarted", |_| AfterTheDrop::default());
    clip.stop();
    clip.assert_partial();
    assert!(!clip.session.is_dead());
    assert_eq!(clip.obs.sent("StopRecord"), 1);

    clip.session.on_marker(&marker("AUDIO_SYNC - Tick 1800"));
    assert_eq!(clip.obs.sent("StartRecord"), 1);
}

/// OBS came back recording something of the user's: that isn't stopped, nor
/// taken for the clip.
#[test]
fn another_recording_is_left_running() {
    let mut clip = dropped_at_the_stop("users_own", |_| AfterTheDrop {
        recording_into: Some("C:/Users/<name>/Videos".into()),
        ..Default::default()
    });
    clip.stop();
    clip.assert_partial();
    assert_eq!(clip.obs.sent("StopRecord"), 1);
}

/// OBS came back and was set to record again, into the folder it was last
/// given: two files, neither of them the whole clip.
#[test]
fn a_clip_recorded_in_two_halves_is_partial() {
    let mut clip = dropped_at_the_stop("two_halves", |dest| {
        std::fs::write(dest.join("2026-12-29 04-59-50.mp4"), b"first half").unwrap();
        AfterTheDrop {
            recording_into: Some(dest.to_path_buf()),
            ..Default::default()
        }
    });
    clip.stop();
    clip.assert_partial();
    assert!(!clip.session.is_dead());
}

/// The connection drops at the second stop too: the batch ends, as it does
/// when OBS can't be reached again at all.
#[test]
fn a_second_drop_ends_the_batch() {
    let mut clip = dropped_at_the_stop("second_drop", |dest| AfterTheDrop {
        recording_into: Some(dest.to_path_buf()),
        drops_again: true,
        ..Default::default()
    });
    clip.stop();
    clip.assert_partial();
    assert!(clip.session.is_dead());
    assert_eq!(clip.obs.sent("StopRecord"), 2, "one more try, not more");
}

/// A session that gave up on OBS starts nothing more, though OBS is back: the
/// next clip's trigger can still come while the batch and its game end.
#[test]
fn a_session_that_gave_up_starts_nothing_more() {
    let mut clip = dropped_at_the_stop("gave_up", |_| AfterTheDrop {
        turns_away: 1,
        ..Default::default()
    });
    clip.stop();
    assert!(clip.session.is_dead());
    clip.session.on_marker(&marker("AUDIO_SYNC - Tick 1800"));
    assert_eq!(clip.obs.sent("StartRecord"), 0);
    assert!(clip.session.take_unrecorded().is_empty(), "not reached");
}
