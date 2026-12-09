use super::super::ClipFigure;
use super::super::watch::{Asked, HoldState, Stuck, WatchEnv, WatchStart, run_watch};
use super::*;
use crate::render_manager::TakeRender;
use crate::take_cleanup_manager::Shortfall;
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const GB: u64 = 1024 * 1024 * 1024;

fn block(folder: &str, volume: &str) -> RoomBlock {
    RoomBlock {
        folder: PathBuf::from(folder),
        volume: volume.into(),
        planned_bytes: Some(20 * GB),
        figure: ClipFigure::Planned(20 * GB),
        start_tick: 0,
        stop_tick: 0,
        take_key: String::new(),
        source_streak_indices: vec![],
        link: Some(PathBuf::from("game/_take_x")),
    }
}

fn drive(root: &str, volume: &str, drive_index: usize) -> CaptureDrive {
    CaptureDrive {
        root: PathBuf::from(root),
        volume: volume.into(),
        drive_index,
    }
}

/// Free space by drive root (`None`: unreadable), what each take folder
/// holds and what exports have claimed by volume; every drive keeps 5 GB.
#[derive(Default)]
struct Drives {
    free: Vec<(&'static str, Option<u64>)>,
    takes: HashMap<PathBuf, u64>,
    exports: HashMap<&'static str, u64>,
}

impl Drives {
    fn free(free: &[(&'static str, Option<u64>)]) -> Self {
        Self {
            free: free.to_vec(),
            ..Self::default()
        }
    }
}

impl RoomDrive for Drives {
    fn free_bytes(&self, folder: &Path) -> Option<u64> {
        self.free
            .iter()
            .find(|(root, _)| folder.starts_with(root))
            .and_then(|&(_, free)| free)
    }
    fn headroom_bytes(&self, _: &Path) -> u64 {
        5 * GB
    }
    fn policy(&self) -> CleanupPolicy {
        CleanupPolicy {
            after_finish: AfterFinish::Delete,
            only_when_space_needed: false,
        }
    }
    fn exports_on(&self, _: &str) -> bool {
        false
    }
    fn exports_reserved_on(&self, volume: &str) -> u64 {
        self.exports.get(volume).copied().unwrap_or(0)
    }
    fn take_bytes(&self, folder: &Path) -> u64 {
        self.takes.get(folder).copied().unwrap_or(0)
    }
    fn renders_under(&self, _: &Path) -> Vec<TakeRender> {
        vec![]
    }
    fn deleting_under(&self, _: &Path) -> bool {
        false
    }
}

/// What changing a clip's drive did, and what it is told to do.
#[derive(Default)]
struct Fx {
    /// Drive roots whose folder can't be made.
    failing: Vec<PathBuf>,
    /// Runs inside `prepare`, as the game might meanwhile.
    meanwhile: RefCell<Option<Box<dyn FnOnce()>>>,
    /// The batch, to check `prepare` runs with its state unlocked.
    batch: Option<Arc<Batch>>,
    prepared: RefCell<Vec<PathBuf>>,
    repointed: RefCell<Vec<PathBuf>>,
    written: RefCell<Vec<CaptureManifest>>,
    lines: RefCell<Vec<String>>,
}

impl RouteEffects for &Fx {
    fn prepare(&self, root: &Path) -> std::io::Result<LinkTarget> {
        if let Some(batch) = &self.batch {
            assert!(
                batch.state.try_lock().is_ok(),
                "the drive is prepared with the state locked"
            );
        }
        self.prepared.borrow_mut().push(root.to_path_buf());
        if let Some(meanwhile) = self.meanwhile.borrow_mut().take() {
            meanwhile();
        }
        if self.failing.iter().any(|f| f == root) {
            return Err(std::io::Error::other("access denied"));
        }
        native::sys::junction::link_target(Path::new(env!("CARGO_MANIFEST_DIR")))
    }
    fn repoint(&self, link: &Path, _: &LinkTarget) -> std::io::Result<()> {
        self.repointed.borrow_mut().push(link.to_path_buf());
        Ok(())
    }
    fn write_manifest(&self, manifest: &CaptureManifest) {
        self.written.borrow_mut().push(manifest.clone());
    }
    fn log(&self, line: &str) {
        self.lines.borrow_mut().push(line.to_string());
    }
}

/// A running batch: block 0 recording on h, block 1 next, planned on h
/// too; capture drives h, d and e.
struct Batch {
    state: Mutex<State>,
    blocks: RwLock<Arc<Vec<RoomBlock>>>,
    manifest: Mutex<Option<CaptureManifest>>,
    moving: Mutex<()>,
    drives: Vec<CaptureDrive>,
    cancel: AtomicBool,
}

impl Batch {
    fn new() -> Self {
        Self {
            state: Mutex::new(State {
                next_start: 1,
                next_stop: 0,
                recording: Some(0),
                ..State::default()
            }),
            blocks: RwLock::new(Arc::new(two_blocks())),
            manifest: Mutex::new(Some(manifest("s"))),
            moving: Mutex::new(()),
            drives: vec![
                drive("h/s", "h", 0),
                drive("d/s", "d", 1),
                drive("e/s", "e", 2),
            ],
            cancel: AtomicBool::new(false),
        }
    }

    fn router<'a>(&'a self, read: Drives, fx: &'a Fx) -> Router<'a, Drives, &'a Fx> {
        Router {
            state: &self.state,
            blocks: &self.blocks,
            manifest: &self.manifest,
            moving: &self.moving,
            session_id: "s",
            drives: &self.drives,
            cancel: &self.cancel,
            drive: read,
            effects: fx,
        }
    }

    /// Block 1 can never fit on h, at the check.
    fn at_check(&self, read: Drives, fx: &Fx) -> Elsewhere {
        self.router(read, fx).elsewhere(1, None, Reason::NeverFits)
    }

    /// Block 2 recorded a 50 GB take on e that a render will free.
    fn with_a_take_on_e() -> Self {
        let batch = Self::new();
        *write_or_recover(&batch.blocks) = Arc::new(vec![
            block("h/s/b0", "h"),
            block("h/s/b1", "h"),
            block("e/s/b2", "e"),
        ]);
        batch.recorded(2);
        batch
    }

    fn recorded(&self, index: usize) {
        let mut state = lock_or_recover(&self.state);
        state.recorded.push((index, 50 * GB));
        state.handed_over.insert(index, Instant::now());
    }

    /// Block 0 stopped; the game hasn't said it holds.
    fn clip_before_stops(&self) {
        let mut state = lock_or_recover(&self.state);
        state.next_stop = 1;
        state.recording = None;
    }

    /// The game holds before block 1, with the watcher on it.
    fn game_holds(&self) {
        self.clip_before_stops();
        let mut state = lock_or_recover(&self.state);
        state.held = true;
        state.watching = Some(1);
    }

    fn folder(&self, index: usize) -> PathBuf {
        read_or_recover(&self.blocks)[index].folder.clone()
    }
}

fn two_blocks() -> Vec<RoomBlock> {
    vec![block("h/s/b0", "h"), block("h/s/b1", "h")]
}

fn e_drive() -> Option<OtherDrive> {
    Some(OtherDrive {
        folder: PathBuf::from("e/s/b1"),
        volume: "e".into(),
    })
}

/// h with `h` free, d full, e with `e` free and a 50 GB take.
fn take_on_e(h: Option<u64>, e: u64) -> Drives {
    let mut read = Drives::free(&[("h/s", h), ("d/s", Some(12 * GB)), ("e/s", Some(e))]);
    read.takes.insert(PathBuf::from("e/s/b2"), 50 * GB);
    read
}

/// h full, d some room, e the most.
fn roomy() -> Drives {
    Drives::free(&[
        ("h/s", Some(10 * GB)),
        ("d/s", Some(60 * GB)),
        ("e/s", Some(400 * GB)),
    ])
}

/// The clip goes to the drive with the most room, and everything that looks
/// for its take follows it there: the room checks' blocks, the manifest
/// and its file. One line says why.
#[test]
fn a_clip_sent_elsewhere_goes_to_the_roomiest_drive_and_its_take_is_looked_for_there() {
    let batch = Batch::new();
    let fx = Fx::default();
    let Elsewhere::Moved(Some(check)) = batch.at_check(roomy(), &fx) else {
        panic!("it moves");
    };
    assert_eq!(check.free_bytes, 400 * GB, "the check is e's");
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
    assert_eq!(batch.folder(0), PathBuf::from("h/s/b0"), "only that block");
    assert_eq!(*fx.repointed.borrow(), vec![PathBuf::from("game/_take_x")]);
    let written = fx.written.borrow();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].blocks[1].take_folder, PathBuf::from("e/s/b1"));
    assert_eq!(written[0].blocks[1].drive_index, 2);
    let kept = lock_or_recover(&batch.manifest);
    assert_eq!(
        kept.as_ref().unwrap().blocks[1].take_folder,
        PathBuf::from("e/s/b1")
    );
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("can never fit on h/s/b1"), "{lines:?}");
    assert!(lines[0].contains("records to e/s"), "{lines:?}");
}

/// A clip that started never changes drive: its files are open where it is.
#[test]
fn a_clip_that_started_never_changes_drive() {
    let batch = Batch::new();
    lock_or_recover(&batch.state).next_start = 2;
    let fx = Fx::default();
    assert_eq!(batch.at_check(roomy(), &fx), Elsewhere::Stays);
    assert!(fx.prepared.borrow().is_empty());
    assert!(fx.repointed.borrow().is_empty());
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
}

/// The new drive is made ready with the state unlocked, and the clip starts
/// meanwhile (a drive that was asleep): the link is never touched and
/// nothing follows.
#[test]
fn a_clip_that_starts_while_its_new_drive_is_made_ready_stays() {
    let batch = Arc::new(Batch::new());
    let started = Arc::clone(&batch);
    let fx = Fx {
        batch: Some(Arc::clone(&batch)),
        meanwhile: RefCell::new(Some(Box::new(move || {
            // START_RECORD for block 1 arrives.
            lock_or_recover(&started.state).next_start = 2;
        }))),
        ..Fx::default()
    };
    assert_eq!(
        batch
            .router(roomy(), &fx)
            .elsewhere(1, None, Reason::NeverFits),
        Elsewhere::Stays
    );
    assert!(fx.repointed.borrow().is_empty());
    assert!(fx.written.borrow().is_empty());
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
    assert_eq!(*fx.prepared.borrow(), vec![PathBuf::from("e/s")]);
}

/// Once the batch's end is being handled no clip changes drive, so nothing
/// writes its manifest file back as planned.
#[test]
fn no_clip_changes_drive_after_the_routes_close() {
    let batch = Batch::new();
    let fx = Fx::default();
    batch.router(roomy(), &fx).close_routes();
    assert_eq!(batch.at_check(roomy(), &fx), Elsewhere::Stays);
    assert!(fx.repointed.borrow().is_empty());
    assert!(fx.written.borrow().is_empty());
}

/// The roomiest drive refuses (read-only, removed): one line says so, the
/// next drive with room takes the clip, and the one that failed is never
/// tried again for it.
#[test]
fn a_drive_that_fails_is_said_once_and_the_next_drive_takes_the_clip() {
    let batch = Batch::new();
    let fx = Fx {
        failing: vec![PathBuf::from("e/s")],
        ..Fx::default()
    };
    assert!(matches!(batch.at_check(roomy(), &fx), Elsewhere::Moved(_)));
    assert_eq!(batch.folder(1), PathBuf::from("d/s/b1"));
    let lines = fx.lines.borrow().clone();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("could not record to e/s"), "{lines:?}");
    assert!(lines[1].contains("records to d/s"), "{lines:?}");

    // Back on h for another look: e is not tried again.
    *write_or_recover(&batch.blocks) = Arc::new(two_blocks());
    fx.prepared.borrow_mut().clear();
    batch.at_check(roomy(), &fx);
    let prepared = fx.prepared.borrow();
    assert!(
        prepared.iter().all(|root| root != Path::new("e/s")),
        "{prepared:?}"
    );
    let failures = fx.lines.borrow();
    assert_eq!(
        failures.iter().filter(|l| l.contains("could not")).count(),
        1
    );
}

/// A clip that can never fit, held, with no drive that has room now or
/// later: it stays, and one line (not one per look of the hold) names the
/// roomiest drive.
#[test]
fn no_drive_with_room_is_said_once_per_clip() {
    let batch = Batch::new();
    {
        let mut state = lock_or_recover(&batch.state);
        state.held = true;
        state.watching = Some(1);
    }
    let fx = Fx::default();
    let full = || {
        Drives::free(&[
            ("h/s", Some(10 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(18 * GB)),
        ])
    };
    for _ in 0..3 {
        assert_eq!(
            batch
                .router(full(), &fx)
                .elsewhere(1, None, Reason::NeverFits),
            Elsewhere::Stays
        );
    }
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("the roomiest, e/s"), "{lines:?}");
}

/// No drive has room now, but e will once its take renders: the clip
/// holds for it rather than stopping the batch, said once.
#[test]
fn a_drive_that_will_have_room_is_held_for() {
    let batch = Batch::with_a_take_on_e();
    let read = || take_on_e(Some(10 * GB), 10 * GB);
    let fx = Fx::default();
    let Elsewhere::Later(there) = batch.at_check(read(), &fx) else {
        panic!("it waits for e");
    };
    assert_eq!(there.waiting_on, e_drive());
    assert!(matches!(batch.at_check(read(), &fx), Elsewhere::Later(_)));
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("e/s will once the takes there render"),
        "{lines:?}"
    );
}

/// Exports running on e have claimed most of its room: the clip goes to
/// d, which has room after them.
#[test]
fn room_exports_have_claimed_is_not_counted_on() {
    let batch = Batch::new();
    let mut read = roomy();
    read.exports.insert("e", 390 * GB);
    let fx = Fx::default();
    assert!(matches!(batch.at_check(read, &fx), Elsewhere::Moved(_)));
    assert_eq!(batch.folder(1), PathBuf::from("d/s/b1"));
}

/// A clip whose drive can't be read (unplugged) records to one that can.
#[test]
fn a_clip_whose_drive_cannot_be_read_records_to_one_that_can() {
    let batch = Batch::new();
    let read = Drives::free(&[("h/s", None), ("d/s", Some(60 * GB)), ("e/s", None)]);
    let fx = Fx::default();
    assert!(batch.router(read, &fx).check(1).is_some());
    assert_eq!(batch.folder(1), PathBuf::from("d/s/b1"));
    let lines = fx.lines.borrow();
    assert!(lines[0].contains("which can't be read now"), "{lines:?}");
}

/// A clip with no link of its own (its drive is fixed) never moves.
#[test]
fn a_clip_without_a_link_of_its_own_stays() {
    let batch = Batch::new();
    let mut blocks = two_blocks();
    blocks[1].link = None;
    *write_or_recover(&batch.blocks) = Arc::new(blocks);
    let fx = Fx::default();
    assert_eq!(batch.at_check(roomy(), &fx), Elsewhere::Stays);
    assert!(fx.prepared.borrow().is_empty());
}

#[test]
fn capture_folders_on_one_volume_are_one_drive_at_the_session_folder() {
    let dirs = [
        PathBuf::from(r"G:\caps one"),
        PathBuf::from(r"E:\caps"),
        PathBuf::from(r"G:\caps two"),
    ];
    let drives = capture_drives(&dirs, "session_7");
    let roots: Vec<(PathBuf, usize)> = drives
        .iter()
        .map(|d| (d.root.clone(), d.drive_index))
        .collect();
    assert_eq!(
        roots,
        vec![
            (PathBuf::from(r"G:\caps one\session_7"), 0),
            (PathBuf::from(r"E:\caps\session_7"), 1),
        ]
    );
    // No session: the folders themselves.
    assert_eq!(
        capture_drives(&dirs[1..2], "")[0].root,
        PathBuf::from(r"E:\caps")
    );
}

fn state_at(next_start: usize, next_stop: usize) -> State {
    State {
        next_start,
        next_stop,
        ..State::default()
    }
}

#[test]
fn a_clip_may_move_while_the_clip_before_it_records() {
    let cancel = AtomicBool::new(false);
    // Block 3 started (next_start 4), block 2 stopped (next_stop 3).
    assert!(state_at(4, 3).may_move(4, &cancel), "block 3 still records");
    assert!(
        !state_at(4, 4).may_move(4, &cancel),
        "block 3 stopped: 4 may be starting"
    );
    assert!(!state_at(5, 4).may_move(4, &cancel), "block 4 started");
}

#[test]
fn a_clip_may_move_while_the_game_holds_before_it() {
    let cancel = AtomicBool::new(false);
    let mut state = state_at(4, 4);
    state.watching = Some(4);
    assert!(
        !state.may_move(4, &cancel),
        "asked to hold, not holding yet"
    );
    state.held = true;
    assert!(state.may_move(4, &cancel));
    // Held, but before another boundary than this one's.
    state.watching = Some(5);
    assert!(!state.may_move(4, &cancel));
}

#[test]
fn no_clip_moves_once_the_batch_ends_is_cancelled_or_its_end_is_handled() {
    let cancel = AtomicBool::new(false);
    let mut state = state_at(4, 3);
    state.routes_closed = true;
    assert!(!state.may_move(4, &cancel));
    let mut state = state_at(4, 3);
    state.finished = true;
    assert!(!state.may_move(4, &cancel));
    assert!(!state_at(4, 3).may_move(4, &AtomicBool::new(true)));
}

fn manifest(session_id: &str) -> CaptureManifest {
    let block = |name: &str| native::patch::types::CaptureBlock {
        demo_name: "dodstudio_chain_01".into(),
        block_index: 0,
        drive_index: 0,
        take_folder: PathBuf::from(format!(r"H:\caps\{session_id}\{name}")),
        take_key: format!("{session_id}/{name}"),
        source_streak_indices: vec![],
        start_tick: 0,
        end_tick: 0,
        record_start_tick: 0,
        record_stop_tick: 0,
        ramped_gaps: 0,
        plan: None,
        planned_bytes: None,
        route_link: None,
    };
    CaptureManifest {
        session_id: session_id.into(),
        blocks: vec![
            block("dodstudio_chain_01_b0"),
            block("dodstudio_chain_01_b1"),
        ],
        capture_fps: 60,
        capture_mode: String::new(),
        agr_fps: 0,
        streak_uids: vec![],
        streak_sources: vec![],
        project_path: None,
        settings: None,
    }
}

#[test]
fn a_moved_clip_is_looked_for_in_its_new_folder() {
    let slot = Mutex::new(Some(manifest("s1")));
    let folder = PathBuf::from(r"E:\caps\s1\dodstudio_chain_01_b1");
    let written = follow_move(&slot, "s1", 1, &folder, 2).expect("the batch's manifest");
    assert_eq!(written.blocks[1].take_folder, folder);
    assert_eq!(written.blocks[1].drive_index, 2);
    // The take key names the session and block, not the drive.
    assert_eq!(written.blocks[1].take_key, "s1/dodstudio_chain_01_b1");
    let kept = lock_or_recover(&slot);
    assert_eq!(kept.as_ref().unwrap().blocks[1].take_folder, folder);
    assert_eq!(
        kept.as_ref().unwrap().blocks[0].take_folder,
        PathBuf::from(r"H:\caps\s1\dodstudio_chain_01_b0")
    );
}

#[test]
fn another_batchs_manifest_is_left_alone() {
    let slot = Mutex::new(Some(manifest("newer")));
    let folder = PathBuf::from(r"E:\caps\s1\dodstudio_chain_01_b1");
    assert!(follow_move(&slot, "s1", 1, &folder, 2).is_none());
    assert_ne!(
        lock_or_recover(&slot).as_ref().unwrap().blocks[1].take_folder,
        folder
    );
    assert!(follow_move(&Mutex::new(None), "s1", 1, &folder, 2).is_none());
}

#[test]
fn a_moved_block_keeps_its_folder_name_on_the_new_drive() {
    let blocks = vec![block(r"H:\caps\s\b0", "h"), block(r"H:\caps\s\b1", "h")];
    let moved = moved_blocks(&blocks, 1, &drive(r"E:\caps\s", "e", 1)).unwrap();
    assert_eq!(moved[1].folder, PathBuf::from(r"E:\caps\s\b1"));
    assert_eq!(moved[1].volume, "e");
    assert_eq!(moved[0].folder, blocks[0].folder, "only that block moves");
    assert!(moved_blocks(&blocks, 2, &drive("e", "e", 1)).is_none());
}

fn look_check(decision: RoomDecision, free_bytes: u64) -> Check {
    Check {
        decision,
        resume_bytes: 40 * GB,
        needed_bytes: 20 * GB,
        free_bytes,
        next_clip_bytes: GB,
        writing_bytes: 0,
        finished_takes: 0,
        waiting_on: None,
    }
}

fn hold() -> RoomDecision {
    RoomDecision::Hold {
        short_bytes: GB,
        reclaimable_bytes: 10 * GB,
    }
}

#[test]
fn the_check_sends_a_clip_elsewhere_only_when_it_can_never_fit_or_its_drive_is_unreadable() {
    let at_check = |own| Reason::to_look_elsewhere(AT_CHECK, own);
    let never = look_check(RoomDecision::CannotFit { short_bytes: GB }, 19 * GB);
    assert_eq!(at_check(Some(&never)), Some(Reason::NeverFits));
    assert_eq!(at_check(None), Some(Reason::Unreadable));
    // Renders may free the room before the clip before ends: it stays.
    let short = look_check(hold(), 19 * GB);
    assert_eq!(at_check(Some(&short)), None);
    let fits = look_check(RoomDecision::Continue, 30 * GB);
    assert_eq!(at_check(Some(&fits)), None);
}

/// The check, with nothing recording on the clip's own drive.
const AT_CHECK: When = When::AtCheck { recording_frees: 0 };

fn watching(held: bool, never_fits: bool) -> When {
    When::Watching { held, never_fits }
}

#[test]
fn the_watcher_sends_a_short_clip_elsewhere_only_once_the_game_holds_for_it() {
    let reason = |held, never_fits, own| Reason::to_look_elsewhere(watching(held, never_fits), own);
    let short = look_check(hold(), 19 * GB);
    assert_eq!(reason(true, false, Some(&short)), Some(Reason::Short));
    // The clip before still records: renders may free the room yet.
    assert_eq!(reason(false, false, Some(&short)), None);
    // Waiting doesn't bring an unplugged drive back.
    assert_eq!(reason(true, false, None), Some(Reason::Unreadable));
    assert_eq!(reason(false, false, None), Some(Reason::Unreadable));
    // Known never to fit: as the check that said so.
    let never = look_check(RoomDecision::CannotFit { short_bytes: GB }, 19 * GB);
    assert_eq!(reason(false, true, Some(&never)), Some(Reason::NeverFits));
    assert_eq!(reason(true, true, Some(&never)), Some(Reason::NeverFits));
    // One look's "can't fit" may pass: an ordinary hold.
    assert_eq!(reason(false, false, Some(&never)), None);
    assert_eq!(reason(true, false, Some(&never)), Some(Reason::Short));
    // Room enough to go on: the hold releases where it is.
    let roomy = look_check(RoomDecision::Continue, 50 * GB);
    assert_eq!(reason(true, true, Some(&roomy)), None);
}

/// A held clip that moved goes on once it fits where it went, not after an
/// extra clip's room; one moved at the check keeps the figure.
#[test]
fn a_clip_moved_while_held_goes_on_at_its_own_size() {
    let there = || Elsewhere::Moved(Some(look_check(RoomDecision::Continue, 30 * GB)));
    let held = boundary_check(
        Some(look_check(hold(), 5 * GB)),
        watching(true, false),
        |_| there(),
    )
    .unwrap();
    assert_eq!(held.resume_bytes, 20 * GB);
    assert!(held.resume());
    let at_check = boundary_check(
        Some(look_check(
            RoomDecision::CannotFit { short_bytes: GB },
            5 * GB,
        )),
        AT_CHECK,
        |_| there(),
    )
    .unwrap();
    assert_eq!(at_check.resume_bytes, 40 * GB);
}

/// A clip that can never fit its own drive while another will have room
/// holds for it: the watcher then sends it there, rather than the batch
/// stopping.
#[test]
fn a_clip_that_can_never_fit_holds_while_another_drive_will_have_room() {
    let never = || {
        look_check(
            RoomDecision::CannotFit {
                short_bytes: 3 * GB,
            },
            5 * GB,
        )
    };
    // E's check: short now, its takes will free the room.
    let mut there = look_check(RoomDecision::Continue, 30 * GB);
    there.resume_bytes = 20 * GB;
    there.waiting_on = e_drive();
    let later =
        boundary_check(Some(never()), AT_CHECK, |_| Elsewhere::Later(there.clone())).unwrap();
    assert_eq!(later.waiting_on, there.waiting_on, "the check is e's");
    assert!(matches!(later.decision, RoomDecision::Hold { .. }));
    assert!(!later.resume(), "it holds until the clip is sent there");
    // Its drive unplugged: the same hold, not a batch going on toward it.
    let unplugged = boundary_check(None, AT_CHECK, |_| Elsewhere::Later(there.clone())).unwrap();
    assert_eq!(unplugged.waiting_on, there.waiting_on);
    assert!(!unplugged.resume());
    // An ordinary hold keeps its own drive's check.
    let own = look_check(hold(), 5 * GB);
    let held = boundary_check(Some(own.clone()), watching(true, false), |_| {
        Elsewhere::Later(there.clone())
    });
    assert_eq!(held, Some(own));
    let stays = boundary_check(Some(never()), AT_CHECK, |_| Elsewhere::Stays).unwrap();
    assert_eq!(
        stays.decision,
        RoomDecision::CannotFit {
            short_bytes: 3 * GB
        }
    );
}

/// Nothing is looked for elsewhere when the clip suits its own drive.
#[test]
fn a_clip_that_suits_its_drive_never_looks_elsewhere() {
    let fits = look_check(hold(), 5 * GB);
    let check = boundary_check(Some(fits.clone()), AT_CHECK, |_| panic!("looked elsewhere"));
    assert_eq!(check, Some(fits));
}

/// A session folder left empty goes; one holding a take stays.
#[test]
fn only_empty_session_folders_are_removed() {
    let dir = crate::test_support::Scratch::new("route_unused_session_folders");
    let (empty, used, gone) = (
        dir.path().join("e"),
        dir.path().join("g"),
        dir.path().join("f"),
    );
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::create_dir_all(used.join("b0")).unwrap();
    let removed = remove_empty_folders([&empty, &used, &gone].into_iter().map(|p| p.as_path()));
    assert_eq!(removed, 1);
    assert!(!empty.exists());
    assert!(used.join("b0").exists());
}

/// An ordinary hold (its own renders will free the room) logs no route line:
/// with one capture drive nothing at all, with three full ones no "can't
/// record" or "can never fit" line (#1946's review).
#[test]
fn an_ordinary_hold_logs_no_route_line() {
    // Block 0's take on h will free the room.
    let full = || {
        let mut read = Drives::free(&[
            ("h/s", Some(10 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(18 * GB)),
        ]);
        read.takes.insert(PathBuf::from("h/s/b0"), 50 * GB);
        read
    };
    let mut one = Batch::new();
    one.drives.truncate(1);
    for batch in [one, Batch::new()] {
        batch.recorded(0);
        batch.game_holds();
        let fx = Fx::default();
        for _ in 0..3 {
            let check = batch.router(full(), &fx).look(1).check.expect("h's check");
            assert!(matches!(check.decision, RoomDecision::Hold { .. }));
            assert_eq!(check.waiting_on, None);
        }
        assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines.borrow());
    }
}

/// Short at the check only because the clip recording on h is counted whole
/// (seen live in step 37 of #1946's review: it went on 4 s later): no line
/// says it can't record there, and the watcher doesn't take it as a clip
/// that can never fit. A drive with room now still takes it.
#[test]
fn a_clip_the_recording_take_makes_room_for_is_only_short() {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = |e| {
        let mut read = Drives::free(&[
            ("h/s", Some(29 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(e)),
        ]);
        read.takes.insert(PathBuf::from("h/s/b0"), GB);
        read
    };
    let check = batch.router(read(18 * GB), &fx).check(1).expect("h's");
    assert!(matches!(check.decision, RoomDecision::CannotFit { .. }));
    assert_eq!(check.waiting_on, None);
    assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines.borrow());
    assert!(lock_or_recover(&batch.state).route_notes.is_empty());

    batch.router(read(400 * GB), &fx).check(1);
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
    let lines = fx.lines.borrow();
    assert!(lines[0].contains("is short of room on h/s"), "{lines:?}");
}

/// One capture drive, and a clip that can never fit it: there is no other
/// drive to say anything about. The stop text says what is short.
#[test]
fn a_batch_with_one_capture_drive_logs_no_route_line() {
    let mut batch = Batch::new();
    batch.drives.truncate(1);
    let fx = Fx::default();
    let read = Drives::free(&[("h/s", Some(10 * GB))]);
    let check = batch.router(read, &fx).check(1).expect("h's check");
    assert!(matches!(check.decision, RoomDecision::CannotFit { .. }));
    assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines.borrow());
}

/// Every other drive refused the clip: they can be read, so the line says
/// none can take it.
#[test]
fn drives_that_all_failed_are_not_called_unreadable() {
    let batch = Batch::new();
    let fx = Fx {
        failing: vec![PathBuf::from("d/s"), PathBuf::from("e/s")],
        ..Fx::default()
    };
    assert_eq!(batch.at_check(roomy(), &fx), Elsewhere::Stays);
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[2].contains("no other capture drive can take it"),
        "{lines:?}"
    );
}

/// An ordinary hold whose own drive says "can't fit" for one look (a take
/// between losing its rows and its files): no line says the clip can never
/// fit, and the hold stays on its own drive. Once that has lasted
/// (`try_other_drives`), the hold is for e.
#[test]
fn a_momentary_cannot_fit_does_not_turn_a_hold_to_another_drive() {
    let batch = Batch::with_a_take_on_e();
    batch.game_holds();
    let fx = Fx::default();
    let look = || {
        batch
            .router(take_on_e(Some(10 * GB), 10 * GB), &fx)
            .look(1)
            .check
            .expect("a check")
    };
    let own = look();
    assert!(matches!(own.decision, RoomDecision::CannotFit { .. }));
    assert_eq!(own.waiting_on, None);
    assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines.borrow());

    assert!(lock_or_recover(&batch.state).first_note(1, RouteNote::NeverFits));
    assert_eq!(look().waiting_on, e_drive());
    assert!(fx.lines.borrow()[0].contains("can never fit on"));
}

/// A clip the check found can never fit keeps waiting for the other drive
/// through the watcher's looks, also before the game holds.
#[test]
fn a_hold_begun_for_another_drive_stays_on_it_before_the_game_holds() {
    let batch = Batch::with_a_take_on_e();
    let fx = Fx::default();
    let read = || take_on_e(Some(10 * GB), 10 * GB);
    let check = batch.router(read(), &fx).check(1).expect("a hold");
    assert_eq!(check.waiting_on, e_drive());
    let look = batch.router(read(), &fx).look(1);
    assert!(!look.held);
    assert_eq!(look.check.expect("a hold").waiting_on, e_drive());
    assert_eq!(fx.lines.borrow().len(), 1, "{:?}", fx.lines.borrow());
}

/// A clip the check sent to e because it could never fit on h: e turning
/// short for a look is an ordinary hold there, with no "can never fit" line.
#[test]
fn a_moved_clip_is_not_known_never_to_fit_its_new_drive() {
    let batch = Batch::new();
    let fx = Fx::default();
    batch.router(roomy(), &fx).check(1);
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
    batch.recorded(0);
    batch.game_holds();
    fx.lines.borrow_mut().clear();
    // h's take will free room there; e can't fit the clip at this look.
    let mut read = Drives::free(&[
        ("h/s", Some(10 * GB)),
        ("d/s", Some(12 * GB)),
        ("e/s", Some(10 * GB)),
    ]);
    read.takes.insert(PathBuf::from("h/s/b0"), 50 * GB);
    let check = batch.router(read, &fx).look(1).check.expect("e's check");
    assert_eq!(check.waiting_on, None);
    assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines.borrow());
}

/// What the clip recording still writes to another drive counts there: e
/// has room for block 1 only without the rest of block 0's clip.
#[test]
fn a_look_counts_what_the_clip_recording_still_writes_elsewhere() {
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![block("e/s/b0", "e"), block("h/s/b1", "h")]);
    let read = |written| {
        let mut read = Drives::free(&[
            ("h/s", None),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(30 * GB)),
        ]);
        read.takes.insert(PathBuf::from("e/s/b0"), written);
        read
    };
    let fx = Fx::default();
    batch.router(read(5 * GB), &fx).look(1);
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"), "15 GB to come");
    let look = batch.router(read(18 * GB), &fx).look(1);
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"), "2 GB to come");
    assert!(look.check.expect("e's check").resume());
}

/// A clip whose drive is unplugged while no other drive has room yet: the
/// batch holds for the drive that will (its check, renders and clean-up
/// there), rather than going on toward the missing drive.
#[test]
fn an_unplugged_drive_holds_for_one_that_will_have_room() {
    let batch = Batch::with_a_take_on_e();
    let fx = Fx::default();
    let check = batch
        .router(take_on_e(None, 10 * GB), &fx)
        .check(1)
        .expect("a hold, not a batch going on");
    assert!(matches!(check.decision, RoomDecision::Hold { .. }));
    assert!(!check.resume());
    assert_eq!(check.waiting_on, e_drive());
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"), "not moved yet");
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("which can't be read now"), "{lines:?}");
    assert!(lines[0].contains("e/s will once"), "{lines:?}");
}

/// The hold's watcher on the real router: each look, `scene` (what happened
/// since the last one) gives the drives it finds.
struct Watched<'a, S> {
    batch: &'a Batch,
    fx: &'a Fx,
    scene: S,
    looks: Cell<usize>,
    clock: Cell<Instant>,
    /// The look each hold was released at, and where block 1 recorded then.
    released: RefCell<Vec<(usize, PathBuf)>>,
    unmeasured: Cell<bool>,
    stopped: Cell<bool>,
}

impl<S: Fn(usize, &Batch) -> Drives> WatchEnv for Watched<'_, S> {
    fn now(&self) -> Instant {
        self.clock.get()
    }
    fn pause(&self) {
        self.clock.set(self.clock.get() + Duration::from_secs(1));
    }
    fn is_over(&self) -> bool {
        self.stopped.get() || self.looks.get() > 100
    }
    fn watching(&self) -> Option<usize> {
        lock_or_recover(&self.batch.state).watching
    }
    fn take_slipped(&self) -> Vec<usize> {
        vec![]
    }
    fn send_moved(&self, _: usize, _: &[usize], _: usize, _: Option<&Check>) {}
    fn send_boundary(&self, _: usize, _: &Check) {}
    fn look(&self, next: usize) -> Look {
        let read = (self.scene)(self.looks.get(), self.batch);
        self.looks.set(self.looks.get() + 1);
        self.batch.router(read, self.fx).look(next)
    }
    fn send_drive_changed(&self, _: usize, _: &Check) {}
    fn try_other_drives(&self, next: usize) -> bool {
        lock_or_recover(&self.batch.state).first_note(next, RouteNote::NeverFits)
    }
    fn make_room(&self, _: usize, _: &Check, _: Option<Shortfall>) -> Asked {
        Asked::Other
    }
    fn release(&self, next: usize) -> bool {
        self.released
            .borrow_mut()
            .push((self.looks.get() - 1, self.batch.folder(next)));
        lock_or_recover(&self.batch.state).end_watch(next)
    }
    fn has_pending_renders(&self) -> bool {
        true
    }
    fn send_going_on(&self, _: usize, _: u64, _: Duration) {}
    fn send_going_on_without_spare(&self, _: usize, _: u64, _: Duration) {}
    fn send_released_unmeasured(&self, _: usize, _: Duration) {
        self.unmeasured.set(true);
    }
    fn stop_batch(&self, _: usize, _: &Check, _: Stuck) {
        self.stopped.set(true);
    }
    fn send_status(&self, _: HoldState, _: u64, _: Option<f64>) {}
    fn end_unreleased(&self) {}
    fn send_cleared(&self) {}
}

/// The only take that will free e is the one recording there now, seen live
/// in step 39 of #1946's review: the batch holds through its recording, its
/// settling and its render rather than going on toward the missing drive.
#[test]
fn a_hold_for_an_unplugged_drive_counts_on_the_clip_recording_elsewhere() {
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![block("e/s/b0", "e"), block("h/s/b1", "h")]);
    // e has exactly one clip's room with nothing recorded there.
    let read = |written: u64| {
        let mut read = Drives::free(&[
            ("h/s", None),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(25 * GB - written)),
        ]);
        read.takes.insert(PathBuf::from("e/s/b0"), written);
        read
    };
    let fx = Fx::default();
    let check = batch
        .router(read(GB), &fx)
        .check(1)
        .expect("the batch holds");
    assert_eq!(check.waiting_on, e_drive());
    let look = |written| batch.router(read(written), &fx).look(1).check;
    assert_eq!(look(8 * GB).expect("recording").waiting_on, e_drive());
    batch.game_holds();
    lock_or_recover(&batch.state).recording = Some(0);
    assert_eq!(look(18 * GB).expect("settling").waiting_on, e_drive());
    batch.recorded(0);
    lock_or_recover(&batch.state).recording = None;
    assert_eq!(look(18 * GB).expect("rendering").waiting_on, e_drive());
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
    assert!(look(0).expect("deleted").resume());
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
}

/// The whole hold for an unplugged drive (#1489): the check holds for e, the
/// watcher looks while the clip before records and again after it stopped
/// but before the game says it holds (e already has room by then, and the
/// clip can't move yet), the game holds, and the clip records to e. The hold
/// is never let go toward the missing drive.
#[test]
fn a_hold_for_an_unplugged_drive_lasts_until_its_clip_is_sent_elsewhere() {
    let batch = Batch::with_a_take_on_e();
    let fx = Fx::default();
    let check = batch
        .router(take_on_e(None, 10 * GB), &fx)
        .check(1)
        .expect("the batch holds");
    lock_or_recover(&batch.state).start_watch(1);
    let env = Watched {
        batch: &batch,
        fx: &fx,
        scene: |look, batch: &Batch| {
            match look {
                3 => batch.clip_before_stops(),
                6 => batch.game_holds(),
                _ => {}
            }
            take_on_e(None, if look < 4 { 10 * GB } else { 60 * GB })
        },
        looks: Cell::new(0),
        clock: Cell::new(Instant::now()),
        released: RefCell::default(),
        unmeasured: Cell::new(false),
        stopped: Cell::new(false),
    };
    run_watch(
        &env,
        WatchStart {
            next: 1,
            announced: true,
            waiting_on: check.waiting_on,
        },
    );
    assert!(!env.unmeasured.get(), "let go toward the missing drive");
    assert_eq!(
        *env.released.borrow(),
        vec![(6, PathBuf::from("e/s/b1"))],
        "once, as the game held, with the clip on e"
    );
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("so the batch holds"), "{lines:?}");
    assert!(lines[1].contains("records to e/s"), "{lines:?}");
}

/// The session folder of every capture folder is tried at the end, two on
/// one volume included; none without a session id, so a capture folder
/// itself is never removed.
#[test]
fn session_folders_are_every_capture_folders_and_none_without_a_session() {
    let dirs = [
        PathBuf::from(r"G:\caps one"),
        PathBuf::from(r"G:\caps two"),
        PathBuf::from(r"E:\caps"),
        PathBuf::from(r"G:\caps one"),
    ];
    assert_eq!(
        session_folders(&dirs, "s"),
        vec![
            PathBuf::from(r"G:\caps one\s"),
            PathBuf::from(r"G:\caps two\s"),
            PathBuf::from(r"E:\caps\s"),
        ]
    );
    assert!(session_folders(&dirs, "").is_empty());
}
