#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers: clippy.toml's test exemption only recognises `cfg(test)`, not `cfg(all(test, windows))`"
)]
//! `spawn_capture_engine` from the outside, up to the launch: the events a
//! batch sends and what it leaves on disk when it stops before the game
//! starts. Windows only, since the batch links its folders with junctions.
//!
//! Every batch here stops before `Launcher::spawn`: none of them may start
//! HLAE or the game. The config's HLAE and game paths point at files that
//! don't exist, so a test that went wrong still couldn't launch anything.

use super::{CaptureJob, EngineEvent, spawn_capture_engine};
use crate::patch::runtime_batch::RuntimeBatch;
use crate::test_support::Scratch;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// A fake game folder, a media folder and a capture folder in one scratch.
struct Folders {
    root: Scratch,
}

impl Folders {
    fn new(tag: &str) -> Self {
        let root = Scratch::new(format!("capture_engine_{tag}"));
        std::fs::create_dir_all(root.path().join("game").join("dod")).unwrap();
        std::fs::create_dir_all(root.path().join("src")).unwrap();
        Self { root }
    }

    fn game(&self) -> PathBuf {
        self.root.path().join("game")
    }

    fn hl_exe(&self) -> PathBuf {
        self.game().join("hl.exe")
    }

    fn capture_dir(&self) -> PathBuf {
        self.root.path().join("cap0")
    }

    fn media(&self) -> PathBuf {
        self.root.path().join("media")
    }

    /// A patched demo outside the game folder, `bytes` long.
    fn demo(&self, name: &str, bytes: usize) -> CaptureJob {
        let path = self.root.path().join("src").join(name);
        std::fs::write(&path, vec![7u8; bytes]).unwrap();
        CaptureJob {
            patched_demo_path: path,
        }
    }

    fn config(&self) -> crate::patch::PatcherConfig {
        crate::patch::PatcherConfig {
            capture_directories: vec![self.capture_dir()],
            primary_media_dir: Some(self.media()),
            hlae_path: self
                .root
                .path()
                .join("no_hlae")
                .join("HLAE.exe")
                .display()
                .to_string(),
            game_path: self.hl_exe().display().to_string(),
            goldsrc_hooks_dll_path: Some(
                self.root.path().join("no_hooks.dll").display().to_string(),
            ),
            ..Default::default()
        }
    }
}

/// What a test hands the engine besides the jobs.
struct Run {
    hl_path: PathBuf,
    config: crate::patch::PatcherConfig,
    drive_headroom: Vec<crate::patch::DriveHeadroom>,
    /// The batch's Cancel: set before the run, or pressed during it by
    /// whatever the test hands a clone to, at a point the batch reports.
    /// Never on a timer, which a slow runner outlasts (#2139).
    cancel: Arc<AtomicBool>,
    obs_take_folders: crate::obs::TakeFolders,
    /// Set for a batch the hook DLL runs (Seek Between Clips).
    runtime_batch: Option<RuntimeBatch>,
}

impl Run {
    fn new(folders: &Folders) -> Self {
        Self {
            hl_path: folders.hl_exe(),
            config: folders.config(),
            drive_headroom: Vec::new(),
            cancel: Arc::default(),
            obs_take_folders: crate::obs::TakeFolders::default(),
            runtime_batch: None,
        }
    }

    /// Runs the batch and returns every event it sent, in order, once its
    /// thread has dropped the sender.
    fn events(self, jobs: Vec<CaptureJob>) -> Vec<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_capture_engine(
            jobs,
            Arc::new(self.hl_path),
            tx,
            self.cancel,
            Arc::new(super::StopCause::default()),
            self.config,
            self.drive_headroom,
            self.obs_take_folders,
            self.runtime_batch,
            Arc::new(crate::game_handoff::BatchStart::default()),
            Arc::new(AtomicBool::new(false)),
            Vec::new(),
        );
        let mut events = Vec::new();
        loop {
            match rx.recv_timeout(Duration::from_secs(30)) {
                Ok(event) => events.push(label(&event)),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return events,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    panic!("the batch is still running after 30 s: {events:?}")
                }
            }
        }
    }
}

/// An event as text, with any path in it as `.display()` writes it.
fn label(event: &EngineEvent) -> String {
    match event {
        EngineEvent::Starting(n) => format!("Starting({n})"),
        EngineEvent::Launching(what) => format!("Launching({what})"),
        EngineEvent::Finished(what) => format!("Finished({what})"),
        EngineEvent::Error(msg) => format!("Error({msg})"),
        EngineEvent::AllCompleted => "AllCompleted".into(),
        EngineEvent::Cancelled => "Cancelled".into(),
        other => format!("{other:?}"),
    }
}

fn aborted(msg: &str) -> String {
    format!("Error(Capture Engine Aborted — {msg} (see View Logs for details))")
}

fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// How long the activity log is now, for [`logged_since`].
fn log_len() -> usize {
    std::fs::read_to_string(crate::activity_log_path())
        .map(|body| body.len())
        .unwrap_or(0)
}

/// What the activity log gained since it was `before` long, other tests'
/// lines included; all of it when it was started over in between.
fn logged_since(before: usize) -> String {
    let body = std::fs::read_to_string(crate::activity_log_path()).unwrap_or_default();
    body.get(before..).unwrap_or(&body).to_string()
}

#[test]
fn an_hl_exe_path_with_no_folder_is_refused() {
    let folders = Folders::new("no_parent");
    let mut run = Run::new(&folders);
    run.hl_path = PathBuf::new();
    assert_eq!(
        run.events(Vec::new()),
        [
            "Starting(0)".to_string(),
            aborted("Invalid hl.exe path: it has no parent folder"),
        ]
    );
}

/// Nothing to play: the batch links its folders, finds no demo and ends
/// without launching. The links go with it; the capture folder stays.
#[test]
fn a_batch_with_nothing_to_play_completes_without_launching() {
    let folders = Folders::new("nothing");
    let stale_done = folders.game().join("DOD_BATCH_DONE");
    std::fs::create_dir_all(&stale_done).unwrap();
    assert_eq!(
        Run::new(&folders).events(Vec::new()),
        ["Starting(0)", "AllCompleted"]
    );
    assert!(folders.capture_dir().is_dir(), "the capture folder is made");
    assert!(!exists(&stale_done), "a stale done folder is cleared");
    for link in ["dodstudio_session", "dod_pool_0", "DOD_STUDIO_EXIT_TRIGGER"] {
        assert!(!exists(&folders.game().join(link)), "{link} is left behind");
    }
}

/// #2273: a stale exit-trigger folder was deleted with whatever was in it.
/// One that holds more than the game writes there is left as it is, and the
/// batch stops before it links anything: it would read as already done. The
/// demos copied for the batch go, and the log names the folder once.
#[test]
fn an_exit_trigger_folder_that_isnt_the_games_stops_the_batch() {
    let folders = Folders::new("trigger_in_the_way");
    let trigger = folders.game().join("DOD_STUDIO_EXIT_TRIGGER");
    std::fs::create_dir_all(&trigger).unwrap();
    std::fs::write(trigger.join("notes.txt"), b"mine").unwrap();
    let copy = folders
        .game()
        .join("dod")
        .join("dodstudio_src_01_match.dem");
    std::fs::write(&copy, b"x").unwrap();
    let mut run = Run::new(&folders);
    run.runtime_batch = Some(RuntimeBatch {
        source_copies: vec![copy.clone()],
        ..RuntimeBatch::default()
    });
    let log_before = log_len();
    let events = run.events(Vec::new());
    let stop = crate::messages::batch_links::signal_folder_in_the_way(trigger.display());
    assert_eq!(events, ["Starting(0)".to_string(), aborted(&stop)]);
    assert!(!copy.exists(), "the batch's demo copy is left");
    let logged = logged_since(log_before);
    let left = crate::messages::batch_links::signal_folder_left(trigger.display());
    assert_eq!(logged.matches(&stop).count(), 1, "{logged}");
    assert_eq!(logged.matches(&left).count(), 1, "{logged}");
    assert!(trigger.join("notes.txt").is_file());
    assert!(!exists(&folders.game().join("dodstudio_session")));
}

/// #2273: an exit-trigger folder that couldn't be deleted (a file in it
/// still open as the game winds down) stopped the batch as someone's folder
/// in the way. It stops it with the error that kept it there.
#[test]
fn an_exit_trigger_folder_that_cant_be_cleared_stops_the_batch_with_why() {
    use std::os::windows::fs::OpenOptionsExt;

    let folders = Folders::new("trigger_held_open");
    let trigger = folders.game().join("DOD_STUDIO_EXIT_TRIGGER");
    let take = trigger.join("take0000");
    std::fs::create_dir_all(&take).unwrap();
    let held = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .share_mode(0)
        .open(take.join("sound.wav"))
        .unwrap();
    let events = Run::new(&folders).events(Vec::new());
    let expected = aborted(&crate::messages::batch_links::signal_folder_not_cleared(
        trigger.display(),
        "\0",
    ));
    let (before, after) = expected.split_once('\0').unwrap();
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0], "Starting(0)");
    assert!(
        events[1].starts_with(before) && events[1].ends_with(after),
        "{events:?}"
    );
    drop(held);
    assert!(take.is_dir(), "the folder stays");
    assert!(!exists(&folders.game().join("dodstudio_session")));
}

/// A real `dodstudio_session` folder stops the batch, and that one failure
/// gets one line: the clean-up after the stop doesn't log it again.
#[test]
fn a_real_session_folder_stops_the_batch_with_one_line() {
    let folders = Folders::new("session_real_folder");
    let session = folders.game().join("dodstudio_session");
    std::fs::create_dir_all(session.join("dodstudio_chain_01_b1")).unwrap();
    let log_before = log_len();
    let events = Run::new(&folders).events(Vec::new());
    let stop = crate::messages::batch_links::batch_link_name_taken(session.display());
    assert_eq!(events, ["Starting(0)".to_string(), aborted(&stop)]);
    let logged = logged_since(log_before);
    assert!(logged.contains(&stop), "{logged}");
    let left = crate::messages::batch_links::cleanup_left_real_folder(session.display());
    assert!(!logged.contains(&left), "{logged}");
    assert!(session.join("dodstudio_chain_01_b1").is_dir());
}

/// #2273: the media folder's done marker was deleted with whatever was in
/// it. One that isn't the game's is left as it is, and the batch stops
/// before the launch: it would read as this batch done at once.
#[test]
fn a_done_marker_folder_that_isnt_the_games_stops_the_batch_before_the_launch() {
    let folders = Folders::new("done_in_the_way");
    let done = folders.media().join("DOD_BATCH_DONE");
    std::fs::create_dir_all(done.join("my clips")).unwrap();
    let job = folders.demo("clip.dem", 64);
    let events = Run::new(&folders).events(vec![job]);
    assert_eq!(
        events.last(),
        Some(&aborted(
            &crate::messages::batch_links::signal_folder_in_the_way(done.display())
        )),
        "{events:?}"
    );
    assert!(done.join("my clips").is_dir());
    assert_nothing_linked(&folders);
}

#[test]
fn a_batch_cancelled_before_it_starts_copies_nothing() {
    let folders = Folders::new("cancelled");
    let run = Run::new(&folders);
    run.cancel.store(true, Ordering::Relaxed);
    let job = folders.demo("my-clip.dem", 64);
    assert_eq!(run.events(vec![job]), ["Starting(1)", "Cancelled"]);
    assert!(!folders.game().join("dod").join("my_clip.dem").exists());
}

/// A demo that can't be copied sends an `Error` and ends the batch there:
/// the listener has ended it, so the game must not start, and the demos
/// copied before it are removed (#1212).
#[test]
fn a_demo_that_cant_be_copied_ends_the_batch_before_the_launch() {
    let folders = Folders::new("bad_demos");
    let good = folders.demo("first-clip.dem", 16);
    let missing = CaptureJob {
        patched_demo_path: folders.root.path().join("src").join("gone.dem"),
    };
    let later = folders.demo("later-clip.dem", 16);
    let events = Run::new(&folders).events(vec![good, missing, later]);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0], "Starting(3)");
    assert!(
        events[1]
            .starts_with("Error(Capture Engine Aborted — Failed to open source demo for copy: "),
        "{}",
        events[1]
    );
    let dod = folders.game().join("dod");
    assert!(
        !dod.join("first_clip.dem").exists(),
        "the earlier copy is left"
    );
    assert!(!dod.join("later_clip.dem").exists(), "copying went on");
    assert_nothing_linked(&folders);
}

/// A real folder of a capture link's name stops the batch before any demo's
/// turn: the demos the patcher wrote into `dod/` go all the same, without
/// Auto-clear Temp Demos.
#[test]
fn a_batch_its_links_stop_leaves_none_of_its_patched_demos() {
    let folders = Folders::new("patched_in_place");
    std::fs::create_dir(folders.game().join("dod_pool_0")).unwrap();
    let dod = folders.game().join("dod");
    let patched = [1, 2].map(|n| dod.join(format!("dodstudio_chain_0{n}.dem")));
    let jobs = patched.clone().map(|demo| {
        std::fs::write(&demo, b"HLDEMO").unwrap();
        CaptureJob {
            patched_demo_path: demo,
        }
    });
    let events = Run::new(&folders).events(jobs.to_vec());
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(events[1].starts_with("Error("), "{}", events[1]);
    for demo in &patched {
        assert!(!demo.exists(), "{} was left behind", demo.display());
    }
}

/// A demo with no file name is the same: one `Error`, nothing launched.
#[test]
fn a_demo_path_with_no_name_ends_the_batch_before_the_launch() {
    let folders = Folders::new("unnamed_demo");
    let unnamed = CaptureJob {
        patched_demo_path: PathBuf::from(".."),
    };
    assert_eq!(
        Run::new(&folders).events(vec![unnamed]),
        ["Starting(1)".to_string(), aborted("Invalid demo path: ..")]
    );
}

/// A drive the plan found short of room stops the batch after `Launching`,
/// and the demos already copied into `dod/` go with it (#1212).
#[test]
fn a_drive_without_headroom_stops_the_batch_before_the_launch() {
    let folders = Folders::new("headroom");
    let mut run = Run::new(&folders);
    run.drive_headroom = vec![crate::patch::DriveHeadroom {
        path: folders.capture_dir(),
        free_bytes: 0,
    }];
    let job = folders.demo("my-clip.dem", 64);
    assert_eq!(
        run.events(vec![job]),
        [
            "Starting(1)".to_string(),
            "Launching(Batch Queue)".to_string(),
            aborted(&format!(
                "{} has less than 15.0 GB free space. Free some space or pick another capture directory.",
                folders.capture_dir().display()
            )),
        ]
    );
    assert!(!folders.game().join("dod").join("my_clip.dem").exists());
    assert!(folders.root.path().join("src").join("my-clip.dem").exists());
    assert_nothing_linked(&folders);
}

/// A capture folder that can't be made, after one that could, leaves no
/// `dod_pool_N` link behind (#1212).
#[test]
fn a_capture_folder_that_cant_be_made_leaves_no_links() {
    let folders = Folders::new("link_partway");
    let blocker = folders.root.path().join("a_file");
    std::fs::write(&blocker, b"x").unwrap();
    let mut run = Run::new(&folders);
    run.config.capture_directories = vec![folders.capture_dir(), blocker.join("cap1")];
    let job = folders.demo("clip.dem", 16);
    let events = run.events(vec![job]);
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(
        events[1].starts_with("Error(Capture Engine Aborted — Failed to create capture directory"),
        "{}",
        events[1]
    );
    assert_nothing_linked(&folders);
    assert!(
        folders.capture_dir().is_dir(),
        "the capture folder itself stays"
    );
}

/// The same list once the folders that can't be used are left out, the first
/// one (where the session folder goes) among them: the batch gets past its
/// folder links (#2446).
#[test]
fn a_batch_goes_on_without_a_capture_folder_that_cant_be_made() {
    let folders = Folders::new("folder_left_out");
    let blocker = folders.root.path().join("a_file");
    std::fs::write(&blocker, b"x").unwrap();
    let mut run = Run::new(&folders);
    let unusable = blocker.join("cap1");
    run.config.primary_media_dir = Some(unusable.clone());
    run.config.capture_directories = vec![unusable, folders.capture_dir()];
    crate::patch::capture_folders::leave_out_unusable_folders(&mut run.config).unwrap();
    assert_eq!(run.config.primary_media_dir, Some(folders.capture_dir()));
    assert_eq!(run.events(Vec::new()), ["Starting(0)", "AllCompleted"]);
    assert_nothing_linked(&folders);
}

/// No link or signal folder the batch made is left beside hl.exe.
fn assert_nothing_linked(folders: &Folders) {
    for link in [
        "dodstudio_session",
        "dod_pool_0",
        "dod_pool_1",
        "DOD_STUDIO_EXIT_TRIGGER",
    ] {
        assert!(!exists(&folders.game().join(link)), "{link} is left behind");
    }
}

/// Cancel pressed while the batch's start waits for OBS to finish a
/// recording (#2027) ends the batch as a cancel, not as OBS failing.
#[test]
fn cancel_while_the_start_waits_on_obs_is_a_cancel() {
    use crate::obs::fake_obs::{Reply, serve};

    let folders = Folders::new("obs_cancel_wait");
    let mut run = Run::new(&folders);
    // Cancel is pressed as OBS first answers "still recording": the start's
    // wait for OBS's last recording asks that first (`ObsSession::start`),
    // after the batch sent Launching, and reads the flag before it asks
    // again. A press on a timer races the folder links and the demo copy on
    // a slow runner, whose own cancel check then ends the batch before
    // Launching (#2139).
    let press = Arc::clone(&run.cancel);
    let obs = serve(move |kind, _| match kind {
        "GetRecordStatus" => {
            press.store(true, Ordering::Relaxed);
            Reply::ok(serde_json::json!({ "outputActive": true }))
        }
        _ => Reply::ok(serde_json::json!({})),
    });
    run.config.capture_mode = crate::patch::CaptureMode::Obs;
    let (host, port) = obs
        .url
        .trim_start_matches("ws://")
        .rsplit_once(':')
        .unwrap();
    run.config.obs.host = host.to_string();
    run.config.obs.port = port.parse().unwrap();
    run.obs_take_folders =
        crate::obs::TakeFolders::by_demo(vec![vec![folders.capture_dir().join("chain_01_b0")]]);
    let job = folders.demo("clip.dem", 16);
    assert_eq!(
        run.events(vec![job]),
        ["Starting(1)", "Launching(Batch Queue)", "Cancelled"]
    );
    assert_eq!(obs.sent("StartRecord"), 0);
    assert_nothing_linked(&folders);
}

#[test]
fn obs_mode_with_no_planned_blocks_stops_before_the_launch() {
    let folders = Folders::new("obs_empty");
    let mut run = Run::new(&folders);
    run.config.capture_mode = crate::patch::CaptureMode::Obs;
    let job = folders.demo("clip.dem", 16);
    assert_eq!(
        run.events(vec![job]),
        [
            "Starting(1)".to_string(),
            "Launching(Batch Queue)".to_string(),
            aborted("OBS capture was requested but no blocks were planned"),
        ]
    );
    assert!(!folders.game().join("dod").join("clip.dem").exists());
    assert_nothing_linked(&folders);
}
