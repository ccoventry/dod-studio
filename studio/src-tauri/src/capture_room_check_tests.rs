use super::super::{ClipFigure, State};
use super::*;
use native::hlcr::capture_room::RoomDecision;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

const GB: u64 = 1024 * 1024 * 1024;

fn block(folder: &str, volume: &str) -> RoomBlock {
    RoomBlock {
        folder: PathBuf::from(folder),
        volume: volume.into(),
        drive_name: super::super::lines::drive_label(Path::new(folder)),
        planned_bytes: Some(5 * GB),
        figure: ClipFigure::Planned(5 * GB),
        start_tick: 0,
        stop_tick: 0,
        take_key: String::new(),
        source_streak_indices: vec![],
        link: None,
        plan: None,
    }
}

/// Blocks 0 and 1 recorded on drive `f`, block 2 next on `f`, block 3 on `g`.
fn blocks() -> Vec<RoomBlock> {
    vec![
        block("f/b0", "f"),
        block("f/b1", "f"),
        block("f/b2", "f"),
        block("g/b3", "g"),
    ]
}

fn finished() -> TakeRender {
    TakeRender {
        status: "Finished".into(),
        output_path: String::new(),
        output_size_bytes: Some(1),
    }
}

/// A drive whose every read checks the batch's state is unlocked, the way
/// the event loop finds it while a check walks the takes (#1614).
struct FakeDrive<'a> {
    state: &'a Mutex<State>,
    takes: HashMap<PathBuf, u64>,
    renders: HashMap<PathBuf, Vec<TakeRender>>,
    /// Folders walked, in order.
    walked: RefCell<Vec<PathBuf>>,
    /// Every take's files are being deleted.
    deleting: bool,
    /// Runs during the first walk: something the event loop does meanwhile.
    meanwhile: RefCell<Option<Box<dyn FnOnce(&Mutex<State>) + 'a>>>,
}

impl<'a> FakeDrive<'a> {
    fn new(state: &'a Mutex<State>, takes: &[(&str, u64)]) -> Self {
        Self {
            state,
            takes: takes
                .iter()
                .map(|&(f, bytes)| (PathBuf::from(f), bytes))
                .collect(),
            renders: HashMap::new(),
            walked: RefCell::new(vec![]),
            deleting: false,
            meanwhile: RefCell::new(None),
        }
    }

    fn unlocked(&self) {
        assert!(
            self.state.try_lock().is_ok(),
            "the drive is read with the batch's state locked"
        );
    }
}

impl RoomDrive for FakeDrive<'_> {
    fn free_bytes(&self, _: &Path) -> Option<u64> {
        self.unlocked();
        Some(16 * GB)
    }

    fn headroom_bytes(&self, _: &Path) -> u64 {
        self.unlocked();
        15 * GB
    }

    fn policy(&self) -> CleanupPolicy {
        self.unlocked();
        CleanupPolicy {
            after_finish: AfterFinish::Delete,
            only_when_space_needed: false,
        }
    }

    fn exports_on(&self, _: &str) -> bool {
        self.unlocked();
        false
    }

    fn exports_reserved_on(&self, _: &str) -> u64 {
        self.unlocked();
        0
    }

    fn take_bytes(&self, folder: &Path) -> u64 {
        self.unlocked();
        self.walked.borrow_mut().push(folder.to_path_buf());
        if let Some(meanwhile) = self.meanwhile.borrow_mut().take() {
            meanwhile(self.state);
        }
        self.takes.get(folder).copied().unwrap_or(0)
    }

    fn renders_under(&self, folder: &Path) -> Vec<TakeRender> {
        self.unlocked();
        self.renders.get(folder).cloned().unwrap_or_default()
    }

    fn deleting_under(&self, _: &Path) -> bool {
        self.unlocked();
        self.deleting
    }

    fn kept_takes(&self) -> Vec<KeptTake> {
        panic!("takes go as their clips finish: none is kept to look for")
    }

    fn deletion_bytes(&self, _: &Path) -> Option<u64> {
        panic!("takes go as their clips finish: none is kept to size")
    }

    /// Every drive of these checks is plugged in.
    fn drive_is_there(&self, _: &RoomBlock) -> bool {
        self.unlocked();
        true
    }
}

fn measure(
    state: &Mutex<State>,
    blocks: &[RoomBlock],
    next: usize,
    drive: &FakeDrive,
) -> Option<Check> {
    let boundary = Boundary {
        next,
        recording: None,
        kept: KeptRoom::Count,
    };
    measure_room(state, blocks, boundary, drive)
}

/// Takes 0 and 1 recorded and just handed over (their renders are coming).
fn recorded_state() -> State {
    let mut state = State {
        settling: vec![0, 1],
        ..State::default()
    };
    state.take_settled(0, None, Some(3 * GB), false);
    state.take_settled(1, None, Some(4 * GB), false);
    state
}

/// #1614: the check walks every recorded take on the drive, reads the free
/// space, the settings and the Render tab with the state unlocked, so the
/// capture event loop never waits behind it. Locked, every read here fails.
#[test]
fn the_room_check_reads_the_drive_with_the_state_unlocked() {
    let state = Mutex::new(recorded_state());
    let blocks = blocks();
    let drive = FakeDrive::new(&state, &[("f/b0", 3 * GB), ("f/b1", 4 * GB)]);
    let check = measure(&state, &blocks, 2, &drive).expect("a check");
    // 16 free, 15 kept free, a 5 GB clip: 4 short, both takes count.
    assert_eq!(
        check.decision,
        RoomDecision::Hold {
            short_bytes: 4 * GB,
            reclaimable_bytes: 7 * GB
        }
    );
    assert_eq!(
        *drive.walked.borrow(),
        vec![PathBuf::from("f/b0"), PathBuf::from("f/b1")]
    );
}

/// Only takes on the checked drive are walked; after the last block there
/// is nothing to check and nothing is walked.
#[test]
fn the_room_check_walks_only_the_checked_drive() {
    let mut state = recorded_state();
    state.settling = vec![3];
    state.take_settled(3, None, Some(2 * GB), false);
    let state = Mutex::new(state);
    let blocks = blocks();
    let drive = FakeDrive::new(&state, &[("f/b0", GB), ("f/b1", GB), ("g/b3", GB)]);
    assert!(measure(&state, &blocks, 2, &drive).is_some());
    assert!(!drive.walked.borrow().contains(&PathBuf::from("g/b3")));
    let walked = drive.walked.borrow().len();
    assert_eq!(measure(&state, &blocks, 4, &drive), None);
    assert_eq!(drive.walked.borrow().len(), walked);
}

/// #1614: a take that settles while the check walks the drive (the event
/// loop takes the lock meanwhile) stays recorded; this check prices the
/// takes it copied out, and the next one counts the new take too. The
/// watcher read `settling` before this check copied `recorded` (`look`), so
/// it saw the take still settling and gives up on nothing this look.
#[test]
fn a_take_settling_during_the_walk_is_kept_and_counted_next_look() {
    let mut first = State {
        settling: vec![0, 1],
        ..State::default()
    };
    first.take_settled(0, None, Some(3 * GB), false);
    let state = Mutex::new(first);
    let blocks = blocks();
    let drive = FakeDrive::new(&state, &[("f/b0", 3 * GB), ("f/b1", 4 * GB)]);
    *drive.meanwhile.borrow_mut() = Some(Box::new(|state: &Mutex<State>| {
        lock_or_recover(state).take_settled(1, None, Some(4 * GB), false);
    }));
    let check = measure(&state, &blocks, 2, &drive).expect("a check");
    assert_eq!(
        check.decision,
        RoomDecision::CannotFit {
            short_bytes: 4 * GB
        }
    );
    assert_eq!(lock_or_recover(&state).recorded.len(), 2);
    let check = measure(&state, &blocks, 2, &drive).expect("a check");
    assert_eq!(
        check.decision,
        RoomDecision::Hold {
            short_bytes: 4 * GB,
            reclaimable_bytes: 7 * GB
        }
    );
}

/// The caller counts the take recording itself. One that settled since the
/// caller read the state is in `recorded` by now, and left out here, so it
/// never counts twice.
#[test]
fn the_take_the_caller_counts_as_recording_is_left_out() {
    let state = Mutex::new(recorded_state());
    let blocks = blocks();
    let drive = FakeDrive::new(&state, &[("f/b0", 3 * GB), ("f/b1", 4 * GB)]);
    let recording = RecordingClip {
        index: 1,
        volume: "f".into(),
        folder: PathBuf::from("f/b1"),
        still_writes: 0,
    };
    let boundary = Boundary {
        next: 2,
        recording: Some(&recording),
        kept: KeptRoom::Count,
    };
    let check = measure_room(&state, &blocks, boundary, &drive).expect("a check");
    assert_eq!(check.reclaimable_bytes, 3 * GB);
    assert_eq!(*drive.walked.borrow(), vec![PathBuf::from("f/b0")]);
}

/// A state with takes 0 and 1 seen all finished 30 s ago, and a drive
/// where take 0's renders are finished and take 1's queued again.
fn seen_finished(earlier: Instant) -> Mutex<State> {
    let mut seeded = recorded_state();
    seeded.finished_seen.insert(0, earlier);
    seeded.finished_seen.insert(1, earlier);
    Mutex::new(seeded)
}

fn renders_drive(state: &Mutex<State>) -> FakeDrive<'_> {
    let mut drive = FakeDrive::new(state, &[("f/b0", 3 * GB), ("f/b1", 4 * GB)]);
    drive
        .renders
        .insert(PathBuf::from("f/b0"), vec![finished()]);
    drive.renders.insert(
        PathBuf::from("f/b1"),
        vec![TakeRender {
            status: "Queued".into(),
            ..finished()
        }],
    );
    drive
}

/// #1697: a take queued again, or handed over with no row yet, still has a
/// render to come; one whose renders all finished doesn't, unless its files
/// are being deleted, which frees room as well.
#[test]
fn a_check_says_whether_a_take_still_awaits_its_render() {
    let state = seen_finished(Instant::now());
    let mut drive = renders_drive(&state);
    let awaited = |drive: &FakeDrive| {
        measure(&state, &blocks(), 2, drive)
            .expect("a check")
            .render_awaited
    };
    assert!(awaited(&drive), "take 1 is queued again");
    drive.renders.remove(Path::new("f/b1"));
    assert!(awaited(&drive), "take 1 was just handed over");
    drive
        .renders
        .insert(PathBuf::from("f/b1"), vec![finished()]);
    assert!(!awaited(&drive), "both takes are finished");
    drive.deleting = true;
    assert!(awaited(&drive), "finished, and being deleted");
}

/// A take still seen all finished after the walk keeps the first time it was
/// seen so.
#[test]
fn the_walk_keeps_when_a_finished_take_was_first_seen() {
    let earlier = Instant::now() - Duration::from_secs(30);
    let state = seen_finished(earlier);
    measure(&state, &blocks(), 2, &renders_drive(&state)).expect("a check");
    assert_eq!(
        lock_or_recover(&state).finished_seen.get(&0),
        Some(&earlier)
    );
}

/// A take a retry queued again is forgotten as finished.
#[test]
fn the_walk_forgets_a_take_queued_again() {
    let state = seen_finished(Instant::now() - Duration::from_secs(30));
    measure(&state, &blocks(), 2, &renders_drive(&state)).expect("a check");
    assert_eq!(lock_or_recover(&state).finished_seen.get(&1), None);
}

/// A deleted take (its folder now under `GONE_BELOW_BYTES`) is not walked
/// into the decision, and its note is left alone.
#[test]
fn the_walk_leaves_a_deleted_take_as_it_was() {
    let earlier = Instant::now() - Duration::from_secs(30);
    let state = seen_finished(earlier);
    let drive = FakeDrive::new(&state, &[("f/b1", 4 * GB)]);
    measure(&state, &blocks(), 2, &drive).expect("a check");
    assert_eq!(
        lock_or_recover(&state).finished_seen.get(&0),
        Some(&earlier)
    );
}
