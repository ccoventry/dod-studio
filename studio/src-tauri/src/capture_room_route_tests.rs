use super::super::ClipFigure;
use super::*;
use crate::render_manager::TakeRender;
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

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

    fn folder(&self, index: usize) -> PathBuf {
        read_or_recover(&self.blocks)[index].folder.clone()
    }
}

fn two_blocks() -> Vec<RoomBlock> {
    vec![block("h/s/b0", "h"), block("h/s/b1", "h")]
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
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![
        block("h/s/b0", "h"),
        block("h/s/b1", "h"),
        block("e/s/b2", "e"),
    ]);
    {
        let mut state = lock_or_recover(&batch.state);
        state.recorded = vec![(2, 50 * GB)];
        state.handed_over.insert(2, Instant::now());
    }
    let read = || {
        let mut read = Drives::free(&[
            ("h/s", Some(10 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(10 * GB)),
        ]);
        read.takes.insert(PathBuf::from("e/s/b2"), 50 * GB);
        read
    };
    let fx = Fx::default();
    let Elsewhere::Later(there) = batch.at_check(read(), &fx) else {
        panic!("it waits for e");
    };
    assert_eq!(there.waiting_on, Some(PathBuf::from("e/s/b1")));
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
    let check = batch
        .router(read, &fx)
        .boundary(1, None, When::AtCheck, None);
    assert!(check.is_some());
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
    let never = look_check(RoomDecision::CannotFit { short_bytes: GB }, 19 * GB);
    assert!(When::AtCheck.wants_another_drive(Some(&never)));
    assert!(When::AtCheck.wants_another_drive(None));
    // Renders may free the room before the clip before ends: it stays.
    assert!(!When::AtCheck.wants_another_drive(Some(&look_check(hold(), 19 * GB))));
    let fits = look_check(RoomDecision::Continue, 30 * GB);
    assert!(!When::AtCheck.wants_another_drive(Some(&fits)));
}

#[test]
fn the_watcher_sends_a_clip_elsewhere_only_once_the_game_holds_for_it() {
    let held = When::Watching { held: true };
    let recording = When::Watching { held: false };
    let short = look_check(hold(), 19 * GB);
    assert!(held.wants_another_drive(Some(&short)));
    assert!(held.wants_another_drive(None));
    // The clip before still records: renders may free the room yet.
    assert!(!recording.wants_another_drive(Some(&short)));
    assert!(!recording.wants_another_drive(None));
    // Room enough to go on: the hold releases where it is.
    let roomy = look_check(RoomDecision::Continue, 50 * GB);
    assert!(!held.wants_another_drive(Some(&roomy)));
}

/// A held clip that moved goes on once it fits where it went, not after an
/// extra clip's room; one moved at the check keeps the figure.
#[test]
fn a_clip_moved_while_held_goes_on_at_its_own_size() {
    let there = || Elsewhere::Moved(Some(look_check(RoomDecision::Continue, 30 * GB)));
    let held = boundary_check(
        Some(look_check(hold(), 5 * GB)),
        When::Watching { held: true },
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
        When::AtCheck,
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
    there.waiting_on = Some(PathBuf::from("e/s/b1"));
    let later = boundary_check(Some(never()), When::AtCheck, |_| {
        Elsewhere::Later(there.clone())
    })
    .unwrap();
    assert_eq!(later.waiting_on, there.waiting_on, "the check is e's");
    assert!(matches!(later.decision, RoomDecision::Hold { .. }));
    assert!(!later.resume(), "it holds until the clip is sent there");
    // Its drive unplugged: the same hold, not a batch going on toward it.
    let unplugged =
        boundary_check(None, When::AtCheck, |_| Elsewhere::Later(there.clone())).unwrap();
    assert_eq!(unplugged.waiting_on, there.waiting_on);
    assert!(!unplugged.resume());
    // An ordinary hold keeps its own drive's check.
    let own = look_check(hold(), 5 * GB);
    let held = boundary_check(Some(own.clone()), When::Watching { held: true }, |_| {
        Elsewhere::Later(there.clone())
    });
    assert_eq!(held, Some(own));
    let stays = boundary_check(Some(never()), When::AtCheck, |_| Elsewhere::Stays).unwrap();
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
    let check = boundary_check(Some(fits.clone()), When::AtCheck, |_| {
        panic!("looked elsewhere")
    });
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
    let held = When::Watching { held: true };
    let own = || Some(look_check(hold(), 12 * GB));
    let full = || {
        Drives::free(&[
            ("h/s", Some(10 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(18 * GB)),
        ])
    };
    let mut one = Batch::new();
    one.drives.truncate(1);
    let fx = Fx::default();
    {
        let mut state = lock_or_recover(&one.state);
        state.held = true;
        state.watching = Some(1);
    }
    assert_eq!(
        one.router(full(), &fx).boundary(1, own(), held, None),
        own()
    );
    assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines.borrow());

    let three = Batch::new();
    {
        let mut state = lock_or_recover(&three.state);
        state.held = true;
        state.watching = Some(1);
    }
    for _ in 0..3 {
        assert_eq!(
            three.router(full(), &fx).boundary(1, own(), held, None),
            own()
        );
    }
    assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines.borrow());
}

/// A clip whose drive is unplugged while no other drive has room yet: the
/// batch holds for the drive that will (its check, renders and clean-up
/// there), rather than going on toward the missing drive.
#[test]
fn an_unplugged_drive_holds_for_one_that_will_have_room() {
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![
        block("h/s/b0", "h"),
        block("h/s/b1", "h"),
        block("e/s/b2", "e"),
    ]);
    {
        let mut state = lock_or_recover(&batch.state);
        state.recorded = vec![(2, 50 * GB)];
        state.handed_over.insert(2, Instant::now());
    }
    let mut read = Drives::free(&[
        ("h/s", None),
        ("d/s", Some(12 * GB)),
        ("e/s", Some(10 * GB)),
    ]);
    read.takes.insert(PathBuf::from("e/s/b2"), 50 * GB);
    let fx = Fx::default();
    let check = batch
        .router(read, &fx)
        .boundary(1, None, When::AtCheck, None)
        .expect("a hold, not a batch going on");
    assert!(matches!(check.decision, RoomDecision::Hold { .. }));
    assert!(!check.resume());
    assert_eq!(check.waiting_on, Some(PathBuf::from("e/s/b1")));
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"), "not moved yet");
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("which can't be read now"), "{lines:?}");
    assert!(lines[0].contains("e/s will once"), "{lines:?}");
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
