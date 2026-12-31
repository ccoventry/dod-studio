use super::super::ClipFigure;
use super::super::kept::KeptTake;
use super::super::lines::holding_lines;
use super::super::watch::{Asked, HoldState, Stuck, WatchEnv, WatchStart, run_watch};
use super::*;
use crate::render_manager::TakeRender;
use crate::take_cleanup_manager::{MadeRoom, Shortfall};
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy, RoomLedger, choose_deletions};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const GB: u64 = 1024 * 1024 * 1024;

fn block(folder: &str, volume: &str) -> RoomBlock {
    RoomBlock {
        folder: PathBuf::from(folder),
        volume: volume.into(),
        drive_name: super::super::lines::drive_label(Path::new(folder)),
        planned_bytes: Some(20 * GB),
        figure: ClipFigure::Planned(20 * GB),
        start_tick: 0,
        stop_tick: 0,
        take_key: String::new(),
        source_streak_indices: vec![],
        link: Some(PathBuf::from("game/_take_x")),
        plan: None,
    }
}

fn drive(root: &str, volume: &str, drive_index: usize) -> CaptureDrive {
    CaptureDrive {
        root: PathBuf::from(root),
        volume: volume.into(),
        drive_name: super::super::lines::drive_label(Path::new(root)),
        drive_index,
    }
}

/// Free space by drive root (`None`: unreadable), what each take folder
/// holds and what exports have claimed by volume; every drive keeps 5 GB.
/// Takes go as their clips finish, unless a field says otherwise.
#[derive(Default)]
struct Drives {
    /// "After a clip is finished" keeps the take.
    keeps_takes: bool,
    /// "Only when space is needed".
    only_when_needed: bool,
    /// The hold isn't up yet: looking for kept takes now delays it.
    before_the_hold: bool,
    /// Finished takes, with their volume: their rows in the Render tab, and
    /// what clean-up would delete.
    finished: Vec<(PathBuf, &'static str)>,
    free: Vec<(&'static str, Option<u64>)>,
    /// Drive roots that are there though their free space can't be read
    /// (a share Windows lists no volume for).
    unmeasured: Vec<&'static str>,
    /// Drive roots another volume took since the batch started (another
    /// stick on the letter), with that volume: not there for the clips
    /// given the first (#2014).
    relettered: Vec<(&'static str, &'static str)>,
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
            after_finish: if self.keeps_takes {
                AfterFinish::Keep
            } else {
                AfterFinish::Delete
            },
            only_when_space_needed: self.only_when_needed,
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
    fn renders_under(&self, folder: &Path) -> Vec<TakeRender> {
        let finished = self.finished.iter().any(|(f, _)| f == folder);
        finished
            .then(|| TakeRender {
                status: "Finished".into(),
                output_path: String::new(),
                output_size_bytes: Some(1),
            })
            .into_iter()
            .collect()
    }
    fn deleting_under(&self, _: &Path) -> bool {
        false
    }
    fn kept_takes(&self) -> Vec<KeptTake> {
        assert!(self.only_when_needed, "no take is kept to look for");
        assert!(!self.before_the_hold, "looked for before the hold is up");
        self.finished
            .iter()
            .map(|(folder, volume)| KeptTake {
                folder: folder.clone(),
                volume: (*volume).into(),
            })
            .collect()
    }
    fn deletion_bytes(&self, folder: &Path) -> Option<u64> {
        self.takes.get(folder).copied().filter(|&bytes| bytes > 0)
    }
    fn drive_is_there(&self, block: &RoomBlock) -> bool {
        let folder = &block.folder;
        let readable = self.free_bytes(folder).is_some()
            || self.unmeasured.iter().any(|r| folder.starts_with(r));
        let same_volume = self
            .relettered
            .iter()
            .all(|&(root, volume)| !folder.starts_with(root) || volume == block.volume);
        readable && same_volume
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
        self.router(read, fx)
            .elsewhere(BEFORE_BLOCK_1, Reason::NeverFits)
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

    /// Block `index` moved after the clip before stopped, its take to be
    /// named as lost to the move if it never settles (#2014).
    fn moved_late(&self, index: usize) -> bool {
        lock_or_recover(&self.state)
            .route_notes
            .contains(&(index, RouteNote::MovedLate))
    }
}

/// The boundary before block 1, with nothing recording.
const BEFORE_BLOCK_1: Boundary = Boundary {
    next: 1,
    recording: None,
    kept: KeptRoom::Count,
};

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
            .elsewhere(BEFORE_BLOCK_1, Reason::NeverFits),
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
                .elsewhere(BEFORE_BLOCK_1, Reason::NeverFits),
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
        lines[0].contains("e/s will once takes there are rendered and deleted"),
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

/// The same with no other drive left: exports hold no batch up for good. It
/// holds, never `CannotFit`, and the clip goes to e once they are done.
#[test]
fn a_clip_waits_out_the_exports_on_the_only_drive_that_fits_it() {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = |claimed| {
        let mut read = Drives::free(&[
            ("h/s", Some(10 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(400 * GB)),
        ]);
        read.exports.insert("e", claimed);
        read
    };
    let check = batch.router(read(390 * GB), &fx).check(1).expect("a hold");
    assert!(matches!(check.decision, RoomDecision::Hold { .. }));
    assert_eq!(check.waiting_on, e_drive());
    let after = batch.router(read(0), &fx).look(1).check.expect("e's check");
    assert!(after.resume());
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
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
        one_alone: false,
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
    // The capture folder on E: is a junction to F:.
    let mut to = drive(r"E:\caps\s", "e", 1);
    to.drive_name = "F:".into();
    let moved = moved_blocks(&blocks, 1, &to).unwrap();
    assert_eq!(moved[1].folder, PathBuf::from(r"E:\caps\s\b1"));
    assert_eq!(moved[1].volume, "e");
    assert_eq!(moved[1].drive_name, "F:");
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
        reclaimable_bytes: 0,
        finished_takes: 0,
        render_awaited: false,
        waiting_on: None,
        kept_uncounted: false,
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

/// Block 1's capture folder on h is a junction to H:, which has gone, and
/// the one on e a junction to F:.
fn behind_junctions() -> Batch {
    let mut batch = Batch::new();
    let mut blocks = two_blocks();
    blocks[1].drive_name = "H:".into();
    batch.blocks = RwLock::new(Arc::new(blocks));
    batch.drives[2].drive_name = "F:".into();
    batch
}

/// #2014, #2056: a line for a clip that leaves a gone drive, or can't, names
/// the drive its files landed on, also when the drive it was sent to fails;
/// and the clip takes the new drive's name along, for when that one goes.
#[test]
fn a_clip_off_a_gone_drive_names_the_drive_its_files_landed_on() {
    let batch = behind_junctions();
    let fx = Fx {
        failing: vec![PathBuf::from("d/s")],
        ..Fx::default()
    };
    // d is the roomiest, and fails; e takes the clip.
    let read = Drives::free(&[
        ("h/s", None),
        ("d/s", Some(200 * GB)),
        ("e/s", Some(100 * GB)),
    ]);
    let went = batch
        .router(read, &fx)
        .elsewhere(BEFORE_BLOCK_1, Reason::Unreadable);
    assert!(matches!(went, Elsewhere::Moved(_)), "{went:?}");
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("to d/s instead of H: ("), "{lines:?}");
    assert!(
        lines[1].contains("was to record to H:, which can't be read now"),
        "{lines:?}"
    );
    assert_eq!(read_or_recover(&batch.blocks)[1].drive_name, "F:");
}

/// As above, with no other drive that can take the clip.
#[test]
fn a_clip_no_drive_can_take_names_the_gone_drive_its_files_land_on() {
    let batch = behind_junctions();
    let fx = Fx::default();
    let read = Drives::free(&[("h/s", None), ("d/s", None), ("e/s", None)]);
    let stays = batch
        .router(read, &fx)
        .elsewhere(BEFORE_BLOCK_1, Reason::Unreadable);
    assert_eq!(stays, Elsewhere::Stays);
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("can't record to H:, and"), "{lines:?}");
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
    /// The look the batch was stopped at, and why.
    stopped: RefCell<Option<(usize, Stuck)>>,
    /// The look the batch was stopped at because block 1's drive stayed
    /// gone (#2014).
    gone_stop: RefCell<Option<usize>>,
    /// The looks that said block 1's gone drive can be read again (#2014).
    drive_back: RefCell<Vec<usize>>,
    /// Something is queued or rendering.
    renders: &'a Cell<bool>,
    /// The look of each ask to take clean-up, and the clip's folder on the
    /// drive it was for.
    asked: RefCell<Vec<(usize, PathBuf)>>,
    /// What clean-up comes to when asked at a look for room on a volume.
    clean_up: fn(usize, &str) -> MadeRoom,
    /// How long the next ask to clean-up takes; the ones after it, no time.
    ask_takes: Cell<Duration>,
}

impl<'a, S: Fn(usize, &Batch) -> Drives> Watched<'a, S> {
    fn new(batch: &'a Batch, fx: &'a Fx, renders: &'a Cell<bool>, scene: S) -> Self {
        Self {
            batch,
            fx,
            scene,
            looks: Cell::new(0),
            clock: Cell::new(Instant::now()),
            released: RefCell::default(),
            unmeasured: Cell::new(false),
            stopped: RefCell::default(),
            gone_stop: RefCell::default(),
            drive_back: RefCell::default(),
            renders,
            asked: RefCell::default(),
            clean_up: |_, _| MadeRoom::Nothing,
            ask_takes: Cell::default(),
        }
    }

    /// Runs the hold `check` began before block 1.
    fn run(&self, check: &Check) {
        self.run_from(WatchStart {
            next: 1,
            announced: true,
            waiting_on: check.waiting_on.clone(),
            drive_gone: false,
        });
    }

    fn run_from(&self, start: WatchStart) {
        lock_or_recover(&self.batch.state).start_watch(start.next);
        run_watch(self, start);
    }
}

impl<S: Fn(usize, &Batch) -> Drives> WatchEnv for Watched<'_, S> {
    fn now(&self) -> Instant {
        self.clock.get()
    }
    fn pause(&self) {
        let second = Duration::from_secs(1);
        self.clock.set(self.clock.get() + second);
        lock_or_recover(&self.batch.state).kept.age(second);
    }
    fn is_over(&self) -> bool {
        self.stopped.borrow().is_some()
            || self.gone_stop.borrow().is_some()
            || self.looks.get() > 300
    }
    fn watching(&self) -> Option<usize> {
        lock_or_recover(&self.batch.state).watching
    }
    fn take_slipped(&self) -> Vec<usize> {
        vec![]
    }
    fn send_moved(&self, _: usize, _: &[usize], _: usize, _: Option<&Check>, _: bool) {}
    fn send_boundary(&self, _: usize, _: &Check) {}
    fn send_boundary_drive_gone(&self, _: usize) {}
    fn send_drive_back(&self, _: usize) {
        self.drive_back.borrow_mut().push(self.looks.get() - 1);
    }
    fn send_drive_gone_status(&self, _: usize, _: bool, _: Option<Duration>) {}
    fn forget_free_space(&self) {}
    fn look(&self, next: usize) -> Look {
        let read = (self.scene)(self.looks.get(), self.batch);
        self.looks.set(self.looks.get() + 1);
        self.batch.router(read, self.fx).look(next)
    }
    fn send_drive_changed(&self, _: usize, _: &Check) {}
    fn try_other_drives(&self, next: usize) -> bool {
        lock_or_recover(&self.batch.state).first_note(next, RouteNote::NeverFits)
    }
    fn make_room(&self, next: usize, check: &Check, _: Option<Shortfall>) -> Asked {
        let look = self.looks.get() - 1;
        let block = read_or_recover(&self.batch.blocks)[next].clone();
        let folder = check.folder(&block.folder).to_path_buf();
        self.asked.borrow_mut().push((look, folder));
        let made = (self.clean_up)(look, check.volume(&block.volume));
        let took = self.ask_takes.take();
        self.clock.set(self.clock.get() + took);
        let began = Instant::now().checked_sub(took).expect("a clock that old");
        lock_or_recover(&self.batch.state)
            .kept
            .asked_for(check, &block.volume, began, made)
    }
    /// As the app's: the clip's drive is watched again until it starts.
    fn release(&self, next: usize) -> bool {
        self.released
            .borrow_mut()
            .push((self.looks.get() - 1, self.batch.folder(next)));
        lock_or_recover(&self.batch.state).release_watch(next)
    }
    fn has_pending_renders(&self) -> bool {
        self.renders.get()
    }
    fn send_going_on(&self, _: usize, _: u64, _: Duration) {}
    fn send_going_on_without_spare(&self, _: usize, _: u64, _: Duration) {}
    fn send_released_unmeasured(&self, _: usize, _: Duration) {
        self.unmeasured.set(true);
    }
    fn stop_batch(&self, _: usize, _: &Check, why: Stuck) {
        *self.stopped.borrow_mut() = Some((self.looks.get() - 1, why));
    }
    fn stop_batch_drive_gone(&self, _: usize) {
        *self.gone_stop.borrow_mut() = Some(self.looks.get() - 1);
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
/// watcher looks while the clip before records and again after it stopped.
/// Once e has room the clip records there at once, before the game says it
/// holds: on the missing drive it would record into nothing (#2014). The
/// hold is never let go toward the missing drive.
#[test]
fn a_hold_for_an_unplugged_drive_lasts_until_its_clip_is_sent_elsewhere() {
    let batch = Batch::with_a_take_on_e();
    let fx = Fx::default();
    let check = batch
        .router(take_on_e(None, 10 * GB), &fx)
        .check(1)
        .expect("the batch holds");
    let renders = Cell::new(true);
    let env = Watched::new(&batch, &fx, &renders, |look, batch: &Batch| {
        match look {
            3 => batch.clip_before_stops(),
            6 => batch.game_holds(),
            _ => {}
        }
        take_on_e(None, if look < 4 { 10 * GB } else { 60 * GB })
    });
    env.run(&check);
    assert!(!env.unmeasured.get(), "let go toward the missing drive");
    assert_eq!(
        *env.released.borrow(),
        vec![(4, PathBuf::from("e/s/b1"))],
        "once, as e had room, with the clip on e"
    );
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("so the batch holds"), "{lines:?}");
    assert!(lines[1].contains("records to e/s"), "{lines:?}");
}

/// Block 0 records on e for `clip_secs` more, with nothing else to render;
/// then the game holds, its take settles two looks later and its render is
/// queued one look after that. `deleted`: the take goes three looks on.
/// Block 1 is `next`, and fits e once that take is gone. The hold's watcher
/// runs from the check on.
fn hold_after_a_clip_of(
    clip_secs: usize,
    next: RoomBlock,
    deleted: bool,
) -> (Vec<(usize, PathBuf)>, Option<(usize, Stuck)>) {
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![block("e/s/b0", "e"), next]);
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
    let renders = Cell::new(false);
    let env = Watched::new(&batch, &fx, &renders, |look, batch: &Batch| {
        if look == clip_secs {
            batch.game_holds();
            let mut state = lock_or_recover(&batch.state);
            state.recording = Some(0);
            state.settling = vec![0];
        }
        if look == clip_secs + 2 {
            batch.recorded(0);
            let mut state = lock_or_recover(&batch.state);
            state.recording = None;
            state.settling.clear();
        }
        renders.set(deleted && look >= clip_secs + 3);
        if deleted && look >= clip_secs + 6 {
            return read(0);
        }
        read((1 + look as u64 / 4).min(18) * GB)
    });
    env.run(&check);
    assert!(!env.unmeasured.get(), "let go toward a drive with no room");
    (env.released.take(), env.stopped.take())
}

/// The hold waits for the clip recording, whose render can't be queued
/// before its take settles: however long it records with nothing rendering,
/// the batch doesn't stop just before that render. On the clip's own drive,
/// and for another drive while its own can't be read.
#[test]
fn a_long_clip_before_a_hold_does_not_use_up_its_wait() {
    for next in [block("e/s/b1", "e"), block("h/s/b1", "h")] {
        for clip_secs in [10, 70, 200] {
            let (released, stopped) = hold_after_a_clip_of(clip_secs, next.clone(), true);
            assert_eq!(stopped, None, "after {clip_secs} s");
            assert_eq!(
                released,
                vec![(clip_secs + 6, PathBuf::from("e/s/b1"))],
                "after {clip_secs} s"
            );
        }
    }
}

/// That render never comes: the batch stops a minute after the take settled,
/// as any hold nothing is rendering for.
#[test]
fn a_hold_whose_render_never_comes_still_stops_after_a_minute() {
    for next in [block("e/s/b1", "e"), block("h/s/b1", "h")] {
        let (released, stopped) = hold_after_a_clip_of(70, next, false);
        assert_eq!(released, vec![]);
        let (look, why) = stopped.expect("it stops");
        assert_eq!(look, 70 + 2 + 60);
        assert!(matches!(why, Stuck::Idle { .. }), "{why:?}");
    }
}

/// h with `h` free, d full and e with `e` free, "Only when space is needed",
/// and one finished take.
fn keeping(h: u64, e: u64, take: &str, volume: &'static str, bytes: u64) -> Drives {
    let mut read = Drives::free(&[("h/s", Some(h)), ("d/s", Some(12 * GB)), ("e/s", Some(e))]);
    read.only_when_needed = true;
    read.finished.push((PathBuf::from(take), volume));
    read.takes.insert(PathBuf::from(take), bytes);
    read
}

/// The batch with the finished take `take` on `volume`: block 2's, its renders
/// first seen finished `seen_secs` ago, or (`None`) an older batch's.
fn with_a_finished_take(take: &str, volume: &str, seen_secs: Option<u64>) -> Batch {
    let batch = Batch::new();
    let Some(seen_secs) = seen_secs else {
        return batch;
    };
    let mut blocks = two_blocks();
    blocks.push(block(take, volume));
    *write_or_recover(&batch.blocks) = Arc::new(blocks);
    batch.recorded(2);
    let seen = Instant::now().checked_sub(Duration::from_secs(seen_secs));
    lock_or_recover(&batch.state)
        .finished_seen
        .insert(2, seen.expect("a clock that old"));
    batch
}

/// "Only when space is needed": the clip can never fit on h, and e is short
/// but holds a finished take, however long ago its clip finished and whichever
/// batch recorded it. The batch holds for e, clean-up is asked there, and the
/// clip records there once the take is gone.
#[test]
fn a_hold_counts_on_another_drives_takes_kept_until_needed() {
    for (take, seen_secs) in [
        ("e/s/b2", Some(5)),
        ("e/s/b2", Some(61)),
        ("e/s/b2", Some(3600)),
        ("e/older/b7", None),
    ] {
        let batch = with_a_finished_take(take, "e", seen_secs);
        let fx = Fx::default();
        let read = |bytes| keeping(10 * GB, 60 * GB - bytes, take, "e", bytes);
        let check = batch.router(read(50 * GB), &fx).check(1);
        let renders = Cell::new(false);
        let env = Watched::new(&batch, &fx, &renders, |look, _: &Batch| {
            // Clean-up, asked on the first look, has deleted it by the third.
            read(if look < 2 { 50 * GB } else { 0 })
        });
        env.run(&check.expect("the batch holds"));
        let case = format!("{take}, seen finished {seen_secs:?} s ago");
        let on_e = PathBuf::from("e/s/b1");
        assert_eq!(*env.asked.borrow(), vec![(0, on_e.clone())], "{case}");
        assert_eq!(*env.released.borrow(), vec![(2, on_e)], "{case}");
        let lines = fx.lines.borrow();
        assert_eq!(lines.len(), 2, "{case}: {lines:?}");
        assert!(lines[0].contains("so the batch holds"), "{case}: {lines:?}");
        assert!(lines[1].contains("records to e/s"), "{case}: {lines:?}");
    }
}

/// "Only when space is needed": the clip's own drive is short and holds a
/// finished take, and another has plenty of room. The clip stays where it was
/// planned: clean-up makes the room there, and no line says it never fits.
#[test]
fn a_clip_stays_on_a_drive_whose_kept_takes_make_room() {
    for (take, seen_secs) in [
        ("h/s/b2", Some(5)),
        ("h/s/b2", Some(61)),
        ("h/older/b7", None),
    ] {
        let batch = with_a_finished_take(take, "h", seen_secs);
        let fx = Fx::default();
        let read = |bytes| keeping(60 * GB - bytes, 400 * GB, take, "h", bytes);
        let check = batch.router(read(50 * GB), &fx).check(1);
        let renders = Cell::new(false);
        let env = Watched::new(&batch, &fx, &renders, |look, _: &Batch| {
            read(if look < 2 { 50 * GB } else { 0 })
        });
        env.run(&check.expect("the batch holds"));
        let case = format!("{take}, seen finished {seen_secs:?} s ago");
        let on_h = PathBuf::from("h/s/b1");
        assert_eq!(*env.asked.borrow(), vec![(0, on_h.clone())], "{case}");
        assert_eq!(*env.released.borrow(), vec![(2, on_h)], "{case}");
        assert!(fx.lines.borrow().is_empty(), "{case}: {:?}", fx.lines);
    }
}

/// "Only when space is needed" with nothing kept on the clip's drive: the
/// hold's first look sends it to the drive with room, while the clip before
/// still records, so the game never stops.
#[test]
fn a_clip_no_kept_take_makes_room_for_goes_elsewhere_at_the_first_look() {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = || keeping(10 * GB, 400 * GB, "e/older/b7", "e", GB);
    let mut at_check = read();
    at_check.before_the_hold = true;
    let check = batch.router(at_check, &fx).check(1);
    let check = check.expect("the batch holds");
    assert!(matches!(check.decision, RoomDecision::CannotFit { .. }));
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"), "holds first");
    let renders = Cell::new(false);
    let env = Watched::new(&batch, &fx, &renders, |_, _: &Batch| read());
    env.run(&check);
    assert_eq!(*env.released.borrow(), vec![(0, PathBuf::from("e/s/b1"))]);
    assert!(fx.lines.borrow()[0].contains("can never fit on h/s"));
}

/// The hold's first look, too, doesn't call a clip one that never fits while
/// the clip recording on its drive makes the room.
#[test]
fn the_first_look_counts_on_the_clip_recording_as_the_check_does() {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = || {
        let mut read = keeping(29 * GB, 400 * GB, "e/older/b7", "e", GB);
        read.takes.insert(PathBuf::from("h/s/b0"), GB);
        read
    };
    batch.router(read(), &fx).check(1).expect("the batch holds");
    batch.router(read(), &fx).look(1);
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
    assert!(lock_or_recover(&batch.state).route_notes.is_empty());
}

/// Clean-up couldn't delete `take`.
fn failed_on(take: &str) -> MadeRoom {
    MadeRoom::Deleted {
        failed: vec![PathBuf::from(take)],
        newly_failed: 1,
    }
}

/// Clean-up tried to delete e's finished take and couldn't: it still counts
/// for a while, as it is tried again, and not after that.
#[test]
fn a_kept_take_clean_up_cannot_delete_stops_counting() {
    for (failed_secs, waits) in [(5, true), (31, false)] {
        let batch = with_a_finished_take("e/s/b2", "e", Some(600));
        {
            let mut state = lock_or_recover(&batch.state);
            let check = Check {
                waiting_on: e_drive(),
                ..look_check(RoomDecision::Continue, 0)
            };
            let failed = failed_on("e/s/b2");
            state.kept.asked_for(&check, "h", Instant::now(), failed);
            state.kept.age(Duration::from_secs(failed_secs));
        }
        let fx = Fx::default();
        let found = batch.at_check(keeping(10 * GB, 10 * GB, "e/s/b2", "e", 50 * GB), &fx);
        assert_eq!(
            matches!(found, Elsewhere::Later(_)),
            waits,
            "failed {failed_secs} s ago: {found:?}"
        );
    }
}

/// What clean-up would delete of `takes` (volume and bytes, oldest first) for
/// the room `check` asks for on `volume`.
fn deletes(check: &Check, volume: &str, takes: &[(&str, u64)]) -> Vec<usize> {
    let (pieces, fallback) = check.cleanup_pieces();
    let choose = |pieces: Vec<u64>| {
        let drives = vec![(volume.to_string(), check.free_bytes)];
        let volumes: Vec<String> = takes.iter().map(|(v, _)| v.to_string()).collect();
        choose_deletions(&RoomLedger::new(drives, 5 * GB, pieces), &volumes, |i| {
            Some(takes[i].1)
        })
    };
    choose(pieces)
        .or_else(|short| fallback.map_or(Err(short), choose))
        .unwrap_or_default()
}

/// "Only when space is needed": the hold has clean-up delete what the next
/// clip needs, as when the kept takes weren't counted, and no take for a clip
/// to spare. On the clip's own drive, and on another it holds for.
#[test]
fn a_hold_deletes_no_kept_take_for_a_clip_to_spare() {
    const KEPT: [(&str, u64); 3] = [("a", 36 * GB), ("b", 30 * GB), ("c", 30 * GB)];
    for (volume, h, e) in [("h", 10 * GB, 12 * GB), ("e", 10 * GB, 10 * GB)] {
        let batch = Batch::new();
        let fx = Fx::default();
        let mut read = Drives::free(&[("h/s", Some(h)), ("d/s", Some(12 * GB)), ("e/s", Some(e))]);
        read.only_when_needed = true;
        for (take, bytes) in KEPT {
            let folder = PathBuf::from(format!("{volume}/older/{take}"));
            read.finished
                .push((folder.clone(), if volume == "h" { "h" } else { "e" }));
            read.takes.insert(folder, bytes);
        }
        let router = batch.router(read, &fx);
        lock_or_recover(&batch.state).first_note(1, RouteNote::KeptNotCounted);
        let look = router.look(1).check.expect("a hold");
        assert!(matches!(look.decision, RoomDecision::Hold { .. }));
        assert_eq!(look.volume("h"), volume);
        let takes = KEPT.map(|(_, bytes)| (volume, bytes));
        assert_eq!(deletes(&look, volume, &takes), vec![0], "on {volume}");
    }
}

/// A hold for another drive sends its clip there at the clip's own size, so
/// this batch's takes there don't raise what it asks for either. Nor does
/// what exports have claimed there, which it only waits for.
#[test]
fn a_hold_for_another_drive_asks_for_no_clip_to_spare() {
    for claimed in [0, 50 * GB] {
        let batch = Batch::with_a_take_on_e();
        let fx = Fx::default();
        let mut read = take_on_e(Some(10 * GB), 10 * GB);
        read.exports.insert("e", claimed);
        let check = batch.router(read, &fx).check(1).expect("the batch holds");
        assert_eq!(check.waiting_on, e_drive());
        assert_eq!(check.resume_extra_bytes(), claimed);
        assert_eq!(check.cleanup_pieces(), (vec![20 * GB], None));
    }
}

/// The clip can never fit its own drive, e has the room, and the clip can't
/// be sent before the game says it holds: the hold stays, with nothing for
/// clean-up to delete on e. Nor when exports have claimed most of that room:
/// they give it back as they end, and a deleted take is gone.
#[test]
fn a_hold_for_a_drive_with_room_deletes_nothing_there() {
    const KEPT: [(&str, u64); 2] = [("e", 30 * GB), ("e", 30 * GB)];
    for claimed in [0, 390 * GB] {
        let batch = Batch::new();
        batch.clip_before_stops();
        {
            let mut state = lock_or_recover(&batch.state);
            state.watching = Some(1);
            state.first_note(1, RouteNote::NeverFits);
        }
        let mut read = Drives::free(&[
            ("h/s", Some(10 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(400 * GB)),
        ]);
        read.only_when_needed = true;
        read.exports.insert("e", claimed);
        let fx = Fx::default();
        let look = batch.router(read, &fx).look(1).check.expect("a hold");
        assert_eq!(look.waiting_on, e_drive());
        assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
        assert!(!look.resume(), "not let go toward h");
        let deleted = deletes(&look, "e", &KEPT);
        assert!(deleted.is_empty(), "{claimed} claimed: {deleted:?}");
    }
}

/// "Only when space is needed" and the clip's own drive can't be read: the
/// hold goes up before any kept take is looked for (the fake fails if not),
/// and its first look counts e's.
#[test]
fn an_unplugged_drive_holds_before_kept_takes_are_looked_for() {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = |bytes| {
        let mut read = keeping(0, 60 * GB - bytes, "e/older/b7", "e", bytes);
        read.free[0].1 = None;
        read
    };
    let mut at_check = read(50 * GB);
    at_check.before_the_hold = true;
    let check = batch.router(at_check, &fx).check(1);
    let check = check.expect("a hold, not a batch going on");
    assert_ne!(check.decision, RoomDecision::Continue);
    assert!(fx.lines.borrow().is_empty(), "not sure yet: {:?}", fx.lines);
    let renders = Cell::new(false);
    let env = Watched::new(&batch, &fx, &renders, |look, _: &Batch| {
        read(if look < 2 { 50 * GB } else { 0 })
    });
    env.run(&check);
    let on_e = PathBuf::from("e/s/b1");
    assert_eq!(*env.asked.borrow(), vec![(0, on_e.clone())]);
    assert_eq!(*env.released.borrow(), vec![(2, on_e)]);
    assert!(fx.lines.borrow()[0].contains("so the batch holds"));
}

/// The same with the clip before just stopped, so nothing may move: the hold
/// goes up too.
#[test]
fn an_unplugged_drive_holds_for_kept_takes_after_the_clip_before_stopped() {
    let batch = Batch::new();
    batch.clip_before_stops();
    let fx = Fx::default();
    let mut read = keeping(0, 10 * GB, "e/older/b7", "e", 50 * GB);
    read.free[0].1 = None;
    read.before_the_hold = true;
    let check = batch.router(read, &fx).check(1).expect("a hold");
    // d has 12 GB free, e 10: which is right is for the first look to say.
    assert!(check.waiting_on.is_some());
    assert!(check.kept_uncounted);
}

/// Nothing kept makes the room after all: the batch is never let go toward
/// the missing drive, where the clip would record into nothing (#2014). It
/// holds, and stops a minute after the game holds, with the drive still
/// gone.
#[test]
fn an_unplugged_drive_with_no_room_to_come_holds_and_then_stops() {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = || {
        let mut read = keeping(0, 10 * GB, "e/older/b7", "e", GB);
        read.free[0].1 = None;
        read
    };
    let check = batch.router(read(), &fx).check(1).expect("a hold");
    let renders = Cell::new(false);
    let env = Watched::new(&batch, &fx, &renders, |look, batch: &Batch| {
        if look == 3 {
            batch.game_holds();
        }
        read()
    });
    env.run(&check);
    assert!(!env.unmeasured.get(), "let go toward the missing drive");
    assert!(env.released.borrow().is_empty());
    assert_eq!(*env.gone_stop.borrow(), Some(63));
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
}

/// #2014: a hold for a gone drive that ends with the
/// clip sent to another drive never says the gone drive can be read again:
/// h is still unplugged, and e was never gone.
#[test]
fn a_hold_for_a_gone_drive_that_ends_in_a_move_says_no_drive_is_back() {
    let batch = Batch::new();
    let fx = Fx::default();
    let renders = Cell::new(false);
    let env = Watched::new(&batch, &fx, &renders, |look, _: &Batch| {
        let e = if look < 3 { GB } else { 400 * GB };
        Drives::free(&[("h/s", None), ("d/s", Some(12 * GB)), ("e/s", Some(e))])
    });
    env.run_from(WatchStart {
        next: 1,
        announced: true,
        waiting_on: None,
        drive_gone: true,
    });
    assert_eq!(*env.released.borrow(), vec![(3, PathBuf::from("e/s/b1"))]);
    assert!(env.drive_back.borrow().is_empty(), "{:?}", env.drive_back);
}

/// A held batch, "Only when space is needed": h short with a kept take that
/// would make the room, e short with `e_take` kept there. `h_gone`: the look
/// h's take is gone from; `e_gone` likewise.
fn held_with_kept_takes(
    e_take: u64,
    (h_gone, e_gone): (usize, usize),
    clean_up: fn(usize, &str) -> MadeRoom,
) -> (Vec<(usize, PathBuf)>, Option<(usize, Stuck)>) {
    held_with_a_slow_first_ask(Duration::ZERO, e_take, (h_gone, e_gone), clean_up)
}

/// [`held_with_kept_takes`], with clean-up's first ask taking `first_ask`.
fn held_with_a_slow_first_ask(
    first_ask: Duration,
    e_take: u64,
    (h_gone, e_gone): (usize, usize),
    clean_up: fn(usize, &str) -> MadeRoom,
) -> (Vec<(usize, PathBuf)>, Option<(usize, Stuck)>) {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = |look: usize| {
        let h_take = if look < h_gone { 50 * GB } else { 0 };
        let e_left = if look < e_gone { e_take } else { 0 };
        let mut read = keeping(
            60 * GB - h_take,
            10 * GB + e_take - e_left,
            "h/older/a",
            "h",
            h_take,
        );
        read.finished.push((PathBuf::from("e/older/a"), "e"));
        read.takes.insert(PathBuf::from("e/older/a"), e_left);
        read
    };
    let check = batch.router(read(0), &fx).check(1).expect("a hold");
    batch.clip_before_stops();
    let renders = Cell::new(false);
    let mut env = Watched::new(&batch, &fx, &renders, |look, batch: &Batch| {
        lock_or_recover(&batch.state).held = true;
        read(look)
    });
    env.clean_up = clean_up;
    env.ask_takes.set(first_ask);
    env.run(&check);
    assert!(!env.unmeasured.get());
    (env.released.take(), env.stopped.take())
}

const NEVER: usize = usize::MAX;

/// h's take is deleted at the third ask (a file was open): the batch goes on.
#[test]
fn a_delete_that_works_at_a_later_ask_lets_the_batch_go() {
    let (released, stopped) = held_with_kept_takes(0, (21, NEVER), |look, _| {
        if look < 20 {
            failed_on("h/older/a")
        } else {
            MadeRoom::Deleted {
                failed: vec![],
                newly_failed: 0,
            }
        }
    });
    assert_eq!(stopped, None);
    assert_eq!(released, vec![(21, PathBuf::from("h/s/b1"))]);
}

/// h's take can't be deleted, and no other drive will have room: the batch
/// stops because the clip can't fit, half a minute and 20 s in, rather than
/// because nothing renders.
#[test]
fn a_delete_that_keeps_failing_stops_the_batch() {
    let (released, stopped) =
        held_with_kept_takes(0, (NEVER, NEVER), |_, _| failed_on("h/older/a"));
    assert_eq!(released, vec![]);
    let (look, why) = stopped.expect("it stops");
    assert!(matches!(why, Stuck::CannotFit { .. }), "{why:?}");
    assert!((50..60).contains(&look), "at {look}");
}

/// The first ask alone takes 35 s: the half minute runs from its start, so
/// the stop is still the clip that can't fit, not the minute without renders.
#[test]
fn a_slow_first_ask_that_fails_still_stops_as_cannot_fit() {
    let (released, stopped) =
        held_with_a_slow_first_ask(Duration::from_secs(35), 0, (NEVER, NEVER), |_, _| {
            failed_on("h/older/a")
        });
    assert_eq!(released, vec![]);
    let (_, why) = stopped.expect("it stops");
    assert!(matches!(why, Stuck::CannotFit { .. }), "{why:?}");
}

/// h needs both its kept take and the one rendering until look 70. Clean-up
/// fails on the kept one, then finds no deletion makes room until that render
/// is done. `gone`: the look both takes are gone from.
fn held_for_a_render_behind_a_failure(
    clean_up: fn(usize, &str) -> MadeRoom,
    gone: usize,
) -> (Vec<(usize, PathBuf)>, Option<(usize, Stuck)>) {
    let batch = Batch::new();
    let fx = Fx::default();
    let read = |look: usize| {
        let left = if look < gone { 10 * GB } else { 0 };
        let mut read = keeping(30 * GB - 2 * left, 10 * GB, "h/older/a", "h", left);
        read.takes.insert(PathBuf::from("h/s/b0"), left);
        read
    };
    let check = batch.router(read(0), &fx).check(1).expect("a hold");
    batch.clip_before_stops();
    batch.recorded(0);
    let renders = Cell::new(true);
    let mut env = Watched::new(&batch, &fx, &renders, |look, batch: &Batch| {
        lock_or_recover(&batch.state).held = true;
        renders.set(look < 70);
        read(look)
    });
    env.clean_up = clean_up;
    env.run(&check);
    (env.released.take(), env.stopped.take())
}

const NO_DELETION_MAKES_ROOM: MadeRoom = MadeRoom::Short(Shortfall {
    needed_bytes: 2,
    available_bytes: 1,
    moved_takes: 0,
});

/// The file was closed while clean-up had no reason to try the take: the hold
/// waits for the render, then both takes go and the clip records where planned.
#[test]
fn a_hold_waits_for_its_render_once_a_failure_has_lapsed() {
    let (released, stopped) = held_for_a_render_behind_a_failure(
        |look, _| match look {
            0..30 => failed_on("h/older/a"),
            30..70 => NO_DELETION_MAKES_ROOM,
            _ => MadeRoom::Deleted {
                failed: vec![],
                newly_failed: 0,
            },
        },
        71,
    );
    assert_eq!(stopped, None);
    assert_eq!(released, vec![(71, PathBuf::from("h/s/b1"))]);
}

/// The file is still open after that render: the half minute starts again and
/// the batch stops as before, never holding on.
#[test]
fn a_lapsed_failure_that_fails_again_still_ends_the_hold() {
    let (released, stopped) = held_for_a_render_behind_a_failure(
        |look, _| match look {
            30..70 => NO_DELETION_MAKES_ROOM,
            _ => failed_on("h/older/a"),
        },
        NEVER,
    );
    assert_eq!(released, vec![]);
    let (look, why) = stopped.expect("it stops");
    assert!(matches!(why, Stuck::CannotFit { .. }), "{why:?}");
    assert!((120..130).contains(&look), "at {look}");
}

/// h's take can't be deleted and e's can: the hold turns to e before the
/// minute a hold with nothing rendering lasts, and the clip records there.
#[test]
fn a_delete_that_keeps_failing_turns_the_hold_to_another_drive() {
    let (released, stopped) =
        held_with_kept_takes(50 * GB, (NEVER, 55), |_, volume| match volume {
            "h" => failed_on("h/older/a"),
            _ => MadeRoom::Deleted {
                failed: vec![],
                newly_failed: 0,
            },
        });
    assert_eq!(stopped, None);
    assert_eq!(released, vec![(55, PathBuf::from("e/s/b1"))]);
}

/// Neither h's nor e's take can be deleted: the hold waits for e once, never
/// back and forth, and stops.
#[test]
fn deletes_that_fail_on_every_drive_stop_the_batch() {
    let (released, stopped) = held_with_kept_takes(50 * GB, (NEVER, NEVER), |_, volume| {
        failed_on(if volume == "h" {
            "h/older/a"
        } else {
            "e/older/a"
        })
    });
    assert_eq!(released, vec![]);
    let (look, why) = stopped.expect("it stops");
    assert!(matches!(why, Stuck::CannotFit { .. }), "{why:?}");
    assert!(look < 120, "at {look}");
}

/// With takes kept after their clip, the one recording frees nothing.
#[test]
fn a_recording_take_that_is_kept_is_no_room_to_come() {
    let batch = Batch::new();
    let fx = Fx::default();
    let recording = batch.router(roomy(), &fx).recording_clip(0);
    let frees = |keeps_takes| {
        let mut read = roomy();
        read.keeps_takes = keeps_takes;
        read.takes.insert(PathBuf::from("h/s/b0"), GB);
        batch
            .router(read, &fx)
            .recording_frees(recording.as_ref(), "h")
    };
    assert_eq!(frees(false), 21 * GB);
    assert_eq!(frees(true), 0);
}

/// Once the game holds, the clip just recorded writes nothing more, however
/// much smaller than its estimate it landed.
#[test]
fn a_held_look_expects_nothing_more_from_the_clip_just_recorded() {
    let batch = Batch::new();
    let fx = Fx::default();
    let writing = || {
        let mut read = Drives::free(&[("h/s", Some(10 * GB))]);
        read.takes.insert(PathBuf::from("h/s/b0"), GB);
        let check = batch.router(read, &fx).look(1).check;
        check.expect("h's check").writing_bytes
    };
    assert_eq!(writing(), 19 * GB, "still recording");
    batch.game_holds();
    lock_or_recover(&batch.state).recording = Some(0);
    assert_eq!(writing(), 0);
}

/// The clip recording on e settles during a look, after the look read it as
/// recording: it counts once, as recording, so e isn't said to have room to
/// come that it won't.
#[test]
fn a_take_that_settles_during_a_look_counts_once() {
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![block("e/s/b0", "e"), block("h/s/b1", "h")]);
    batch.recorded(0);
    batch.game_holds();
    lock_or_recover(&batch.state).recording = Some(0);
    let fx = Fx::default();
    // Block 1 is short on e by 15 GB; the take there holds `bytes`.
    let look = |bytes| {
        let mut read = Drives::free(&[
            ("h/s", None),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(10 * GB)),
        ]);
        read.takes.insert(PathBuf::from("e/s/b0"), bytes);
        batch.router(read, &fx).look(1).check
    };
    let check = look(16 * GB).expect("the hold for e");
    assert_eq!(check.reclaimable_bytes, 16 * GB);
    assert_eq!(look(10 * GB), None);
}

/// Neither the takes already recorded on a drive nor the one recording there
/// free enough alone, but together they do: that drive will have room, the
/// clip's own (it is only short, with no line) or another (the hold is for it).
#[test]
fn recorded_takes_and_the_one_recording_count_together() {
    for (volume, own) in [("h", true), ("e", false)] {
        let batch = Batch::new();
        *write_or_recover(&batch.blocks) = Arc::new(vec![
            block(&format!("{volume}/s/b0"), volume),
            block("h/s/b1", "h"),
            block(&format!("{volume}/s/b2"), volume),
        ]);
        batch.recorded(2);
        // 45 GB needed there and 10 free: 35 short. One frees 21, the other 20.
        let mut read = Drives::free(&[
            ("h/s", own.then_some(10 * GB)),
            ("d/s", Some(12 * GB)),
            ("e/s", Some(10 * GB)),
        ]);
        read.takes
            .insert(PathBuf::from(format!("{volume}/s/b0")), GB);
        read.takes
            .insert(PathBuf::from(format!("{volume}/s/b2")), 20 * GB);
        let fx = Fx::default();
        let check = batch.router(read, &fx).check(1).expect("the batch holds");
        if own {
            assert_eq!(check.waiting_on, None);
            assert!(fx.lines.borrow().is_empty(), "{:?}", fx.lines);
            assert!(lock_or_recover(&batch.state).route_notes.is_empty());
        } else {
            assert_eq!(check.waiting_on, e_drive());
            assert_eq!(check.reclaimable_bytes, 41 * GB);
        }
    }
}

/// A hold for a drive only the clip recording there will free says what that
/// take frees, not the shortfall again.
#[test]
fn a_hold_for_the_recording_takes_room_says_what_it_frees() {
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![block("e/s/b0", "e"), block("h/s/b1", "h")]);
    let mut read = Drives::free(&[
        ("h/s", None),
        ("d/s", Some(12 * GB)),
        ("e/s", Some(30 * GB)),
    ]);
    read.takes.insert(PathBuf::from("e/s/b0"), GB);
    let fx = Fx::default();
    let check = batch.router(read, &fx).check(1).expect("the batch holds");
    let lines = holding_lines(2, &batch.folder(1), &check);
    // 20 GB still to write, 20 for the clip and 5 kept free, of 30.
    let why = crate::messages::capture::room_hold_short_reclaimable("15.0 GB", "21.0 GB");
    assert!(lines[0].contains(&why), "{lines:?}");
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

/// The room-check worker after a clip starts (`room_start::run_checks`) on
/// the real router (#2014): block 0 has just started on h, and `scene(n)`
/// gives the drives the check (n = 0) and the n-th look at block 1's drive
/// after it find, and what happened before that look. After `looks` looks
/// the batch ends.
struct Started<'a, S> {
    batch: &'a Batch,
    fx: &'a Fx,
    scene: S,
    looks: usize,
    looked: Cell<usize>,
    /// Each hold raised: where, and the other drive it waits for.
    raised: RefCell<Vec<(usize, Option<OtherDrive>)>>,
    /// Each hold's first line: where, and whether it named what it needs
    /// (`false`: the clip's drive is gone).
    holding: RefCell<Vec<(usize, bool)>>,
    /// How many of the holds raised get their watcher run (`start_watch`).
    watches: Cell<usize>,
    /// The looks the watchers let their holds go at, counted as `scene`
    /// counts them, and the clip's folder.
    released: RefCell<Vec<(usize, PathBuf)>>,
    /// Watchers started and not run yet.
    pending: RefCell<Vec<WatchStart>>,
}

impl<'a, S: Fn(usize, &Batch) -> Drives> Started<'a, S> {
    fn new(batch: &'a Batch, fx: &'a Fx, looks: usize, scene: S) -> Self {
        Self {
            batch,
            fx,
            scene,
            looks,
            looked: Cell::new(0),
            raised: RefCell::default(),
            holding: RefCell::default(),
            watches: Cell::new(0),
            released: RefCell::default(),
            pending: RefCell::default(),
        }
    }

    /// The first `watches` holds raised get their watcher run.
    fn watching_holds(self, watches: usize) -> Self {
        self.watches.set(watches);
        self
    }

    fn run(&self) {
        {
            let mut state = lock_or_recover(&self.batch.state);
            state.checking = true;
            state.check_wanted = true;
        }
        super::super::room_start::run_checks(self);
        self.run_watchers();
    }

    /// Each hold's watcher, run once the worker that raised it ended, as the
    /// app's thread may; each look is the next of the worker's. A watcher
    /// that lets its hold go hands its clip's drive watch to a new worker,
    /// as the app's does (`AfterClip::start_watch`).
    fn run_watchers(&self) {
        loop {
            let start = self.pending.borrow_mut().pop();
            let Some(start) = start else {
                return;
            };
            let renders = Cell::new(false);
            let env = Watched::new(self.batch, self.fx, &renders, |_, batch: &Batch| {
                let look = self.looked.get() + 1;
                self.looked.set(look);
                (self.scene)(look, batch)
            });
            run_watch(&env, start);
            // A watcher ends on the look it lets go at: the scene's count then.
            let at = self.looked.get();
            self.released
                .borrow_mut()
                .extend(env.released.take().into_iter().map(|(_, f)| (at, f)));
            super::super::room_start::after_watch(self);
        }
    }

    fn drives(&self) -> Drives {
        (self.scene)(self.looked.get(), self.batch)
    }
}

impl<S: Fn(usize, &Batch) -> Drives> super::super::room_start::StartEnv for Started<'_, S> {
    fn state(&self) -> &Mutex<State> {
        &self.batch.state
    }
    fn cancel(&self) -> &AtomicBool {
        &self.batch.cancel
    }
    fn block_count(&self) -> usize {
        read_or_recover(&self.batch.blocks).len()
    }
    fn measure(&self, next: usize) -> Option<Check> {
        self.batch.router(self.drives(), self.fx).check(next)
    }
    fn raise_hold(&self, at: usize, waiting_on: Option<&OtherDrive>, _: bool) {
        self.raised.borrow_mut().push((at, waiting_on.cloned()));
    }
    fn send_holding(&self, next: usize, check: Option<&Check>) {
        self.holding.borrow_mut().push((next, check.is_some()));
    }
    fn send_slipped(&self, _: usize, _: &[usize], _: usize, _: Option<&Check>) {}
    /// Keeps the hold's watcher for [`Started::run_watchers`], as many
    /// times as `watches` allows.
    fn start_watch(&self, start: WatchStart) {
        if let Some(left) = self.watches.get().checked_sub(1) {
            self.watches.set(left);
            self.pending.borrow_mut().push(start);
        }
    }
    fn wait_for_drive_look(&self) {
        let look = self.looked.get() + 1;
        self.looked.set(look);
        if look > self.looks {
            lock_or_recover(&self.batch.state).finished = true;
        }
    }
    fn drive_is_there(&self, next: usize) -> bool {
        read_or_recover(&self.batch.blocks)
            .get(next)
            .is_none_or(|b| self.drives().drive_is_there(b))
    }
    /// The app's own note (`CaptureRoom::note_drive_gone`), on these drives.
    fn note_drive_gone(&self) {
        let blocks = Arc::clone(&read_or_recover(&self.batch.blocks));
        super::super::note_recording_drive_gone(&self.batch.state, &blocks, |b| {
            self.drives().drive_is_there(b)
        });
    }
    fn forget_free_space(&self) {}
}

/// h with room for block 1, d full, e roomy; `h_there`: h is plugged in.
fn h_then_gone(h_there: bool) -> Drives {
    Drives::free(&[
        ("h/s", h_there.then_some(200 * GB)),
        ("d/s", Some(12 * GB)),
        ("e/s", Some(400 * GB)),
    ])
}

/// #2014, the case seen in #1946's step 41: block 1's drive passes the check
/// as block 0 starts, and is unplugged while block 0 records. The worker
/// sees it go and sends block 1 to e before it starts; it never records
/// toward the missing drive.
#[test]
fn a_drive_unplugged_while_the_clip_before_records_sends_its_clip_elsewhere() {
    let batch = Batch::new();
    let fx = Fx::default();
    let env = Started::new(&batch, &fx, 6, |look, _: &Batch| h_then_gone(look < 3));
    env.run();
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
    assert!(env.raised.borrow().is_empty(), "no hold needed");
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("which can't be read now"), "{lines:?}");
    assert!(lines[0].contains("records to e/s"), "{lines:?}");
    assert!(!lines[0].contains(MAY_BE_LOST), "moved in time: {lines:?}");
    assert!(!batch.moved_late(1), "moved in time");
}

/// What a move's line adds when the game may have started the clip first.
const MAY_BE_LOST: &str = "may have started it before the move";

/// #2014: unplugged just after block 0 stopped, in the seek before block 1:
/// the game may start block 1 at any moment, but on h it would record into
/// nothing whole, so it is sent to e at once rather than waiting for a hold
/// that would reach the game only after it started.
#[test]
fn a_drive_unplugged_after_the_clip_before_stopped_still_sends_its_clip_elsewhere() {
    let batch = Batch::new();
    let fx = Fx::default();
    let env = Started::new(&batch, &fx, 6, |look, batch: &Batch| {
        if look == 2 {
            batch.clip_before_stops();
        }
        h_then_gone(look < 3)
    });
    env.run();
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
    assert!(env.raised.borrow().is_empty(), "no hold needed");
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(MAY_BE_LOST), "{lines:?}");
    assert!(
        batch.moved_late(1),
        "a take that never settles is lost to the move"
    );
}

/// #2014: with h the only capture drive, nothing can take block 1: the
/// batch holds before it, waiting for h, instead of going on to record it
/// into nothing.
#[test]
fn a_drive_unplugged_with_no_other_capture_drive_holds_the_batch() {
    let mut batch = Batch::new();
    batch.drives.truncate(1);
    let fx = Fx::default();
    let env = Started::new(&batch, &fx, 6, |look, _: &Batch| h_then_gone(look < 3));
    env.run();
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
    assert_eq!(*env.raised.borrow(), vec![(1, None)]);
    assert_eq!(*env.holding.borrow(), vec![(1, false)]);
    assert_eq!(lock_or_recover(&batch.state).watching, Some(1));
    assert_eq!(env.looked.get(), 3, "the watch ends once the hold is on");
}

/// #2014: the worker stops watching block 1's drive once the clip starts:
/// it has its files open there, and the check after it is for block 2.
#[test]
fn the_drive_watch_ends_when_its_clip_starts() {
    let batch = Batch::new();
    *write_or_recover(&batch.blocks) = Arc::new(vec![
        block("h/s/b0", "h"),
        block("h/s/b1", "h"),
        block("h/s/b2", "h"),
    ]);
    let fx = Fx::default();
    let env = Started::new(&batch, &fx, 9, |look, batch: &Batch| {
        if look == 2 {
            let mut state = lock_or_recover(&batch.state);
            state.next_start = 2;
            state.next_stop = 1;
        }
        // h goes once block 1 has started: too late to move it.
        h_then_gone(look < 3)
    });
    env.run();
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"), "started on h");
    assert_eq!(env.looked.get(), 2, "no look after the clip started");
    assert!(env.raised.borrow().is_empty(), "{:?}", env.raised);
}

/// h is there with its free space unknown (a share Windows lists no volume
/// for); d full, e roomy.
fn h_unmeasured() -> Drives {
    let mut read = h_then_gone(false);
    read.unmeasured.push("h/s");
    read
}

/// #2014: only a drive that isn't there may lose its clip after the clip
/// before stopped. One whose free space is only unknown is still there, so
/// a move then could split a take that would record whole: it waits for the
/// game to hold, as any move after the clip before stopped does.
#[test]
fn a_drive_with_its_free_space_unknown_moves_its_clip_only_while_that_is_safe() {
    let batch = Batch::new();
    batch.clip_before_stops();
    let fx = Fx::default();
    let check = batch.router(h_unmeasured(), &fx).check(1).expect("a hold");
    assert_eq!(check.waiting_on, e_drive());
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"), "not moved yet");
    batch.game_holds();
    let look = batch.router(h_unmeasured(), &fx).look(1);
    assert!(look.check.expect("e's").resume());
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
}

/// #2014: with no other capture drive, a drive whose free space is only
/// unknown lets the batch go unheld, as no hold is raised on a guess
/// (#1613); only one that isn't there holds it.
#[test]
fn a_drive_with_its_free_space_unknown_is_let_go_unheld() {
    let mut batch = Batch::new();
    batch.drives.truncate(1);
    let fx = Fx::default();
    let look = batch.router(h_unmeasured(), &fx).look(1);
    assert_eq!(look.check, None);
    assert!(!look.drive_gone);
    let gone = batch.router(h_then_gone(false), &fx).look(1);
    assert!(gone.drive_gone);
}

/// #2014: a drive unplugged, its hold lifted once it is back, then unplugged
/// again before its clip starts: the clip's drive is watched after the hold
/// too, so the second time holds the batch again rather than letting the
/// clip record into nothing.
#[test]
fn a_drive_unplugged_again_after_its_hold_ended_holds_the_batch_again() {
    let mut batch = Batch::new();
    batch.drives.truncate(1);
    let fx = Fx::default();
    // 0-1: h there; 2-3: gone, a hold; 4: back, the hold ends; then gone.
    let env = Started::new(&batch, &fx, 8, |look, _: &Batch| {
        h_then_gone(look < 2 || look == 4)
    })
    .watching_holds(1);
    env.run();
    assert_eq!(*env.released.borrow(), vec![(4, PathBuf::from("h/s/b1"))]);
    assert_eq!(*env.raised.borrow(), vec![(1, None), (1, None)]);
    assert_eq!(*env.holding.borrow(), vec![(1, false), (1, false)]);
}

/// #2014: clip 1's drive is watched from the batch's start: unplugged
/// during the launch or the first seek, clip 1 is sent to another capture
/// drive before it starts.
#[test]
fn a_drive_unplugged_before_the_first_clip_sends_it_elsewhere() {
    let batch = Batch::new();
    {
        let mut state = lock_or_recover(&batch.state);
        state.next_start = 0;
        state.recording = None;
        state.checking = true;
    }
    let fx = Fx::default();
    let env = Started::new(&batch, &fx, 4, |look, _: &Batch| h_then_gone(look < 2));
    super::super::room_start::watch_then_check(&env, 0);
    assert_eq!(batch.folder(0), PathBuf::from("e/s/b0"));
    assert!(env.raised.borrow().is_empty(), "no hold needed");
    let lines = fx.lines.borrow();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("Clip 1 "), "{lines:?}");
    assert!(lines[0].contains(MAY_BE_LOST), "{lines:?}");
    assert!(
        !lines[0].contains("clip before"),
        "clip 1 has none: {lines:?}"
    );
    assert!(batch.moved_late(0));
}

/// h with room, its letter held by `volume` (`h`: the clip's own).
fn h_relettered(volume: &'static str) -> Drives {
    let mut read = h_then_gone(true);
    read.relettered.push(("h/s", volume));
    read
}

/// #2014: the clip's own volume on the drive's letter keeps its clip.
#[test]
fn the_clips_own_volume_on_the_letter_keeps_its_clip() {
    let batch = Batch::new();
    let fx = Fx::default();
    let check = batch.router(h_relettered("h"), &fx).check(1).expect("room");
    assert!(check.resume());
    assert_eq!(batch.folder(1), PathBuf::from("h/s/b1"));
}

/// #2014: another volume on the drive's letter (another stick plugged in
/// as h) is not the clip's drive, though its free space reads: the clip is
/// sent elsewhere.
#[test]
fn another_volume_on_the_drives_letter_sends_its_clip_elsewhere() {
    let batch = Batch::new();
    let fx = Fx::default();
    batch.router(h_relettered("h2"), &fx).check(1);
    assert_eq!(batch.folder(1), PathBuf::from("e/s/b1"));
}

/// #2014: another volume on the drive's letter, and no other capture drive:
/// the clip's drive counts as gone, so the batch holds for it.
#[test]
fn another_volume_on_the_only_drives_letter_counts_as_gone() {
    let mut batch = Batch::new();
    batch.drives.truncate(1);
    let fx = Fx::default();
    let look = batch.router(h_relettered("h2"), &fx).look(1);
    assert!(look.drive_gone && look.check.is_none(), "{look:?}");
}

/// #2014: a take settling on a drive that is gone waits for the drive, and
/// keeps no hold from stopping: a drive gone for good would else hold the
/// batch for ever. On a drive that is there it still keeps the hold from
/// giving up.
#[test]
fn a_take_settling_on_a_gone_drive_does_not_hold_up_a_stop() {
    let mut batch = Batch::new();
    batch.drives.truncate(1);
    batch.game_holds();
    lock_or_recover(&batch.state).settling = vec![0];
    let fx = Fx::default();
    let gone = batch.router(h_then_gone(false), &fx).look(1);
    assert!(gone.drive_gone && !gone.settling, "{gone:?}");
    let there = batch.router(h_then_gone(true), &fx).look(1);
    assert!(there.settling, "{there:?}");
}
