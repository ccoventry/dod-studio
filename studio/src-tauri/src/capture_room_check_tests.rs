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
        planned_bytes: Some(5 * GB),
        figure: ClipFigure::Planned(5 * GB),
        start_tick: 0,
        stop_tick: 0,
        take_key: String::new(),
        source_streak_indices: vec![],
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
        false
    }
}

/// Takes 0 and 1 recorded and just handed over (their renders are coming).
fn recorded_state() -> State {
    let mut state = State {
        settling: 2,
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
    let check = check_room(&state, &blocks, 2, 0, &drive).expect("a check");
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
    state.settling = 1;
    state.take_settled(3, None, Some(2 * GB), false);
    let state = Mutex::new(state);
    let blocks = blocks();
    let drive = FakeDrive::new(&state, &[("f/b0", GB), ("f/b1", GB), ("g/b3", GB)]);
    assert!(check_room(&state, &blocks, 2, 0, &drive).is_some());
    assert!(!drive.walked.borrow().contains(&PathBuf::from("g/b3")));
    let walked = drive.walked.borrow().len();
    assert_eq!(check_room(&state, &blocks, 4, 0, &drive), None);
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
        settling: 2,
        ..State::default()
    };
    first.take_settled(0, None, Some(3 * GB), false);
    let state = Mutex::new(first);
    let blocks = blocks();
    let drive = FakeDrive::new(&state, &[("f/b0", 3 * GB), ("f/b1", 4 * GB)]);
    *drive.meanwhile.borrow_mut() = Some(Box::new(|state: &Mutex<State>| {
        lock_or_recover(state).take_settled(1, None, Some(4 * GB), false);
    }));
    let check = check_room(&state, &blocks, 2, 0, &drive).expect("a check");
    assert_eq!(
        check.decision,
        RoomDecision::CannotFit {
            short_bytes: 4 * GB
        }
    );
    assert_eq!(lock_or_recover(&state).recorded.len(), 2);
    let check = check_room(&state, &blocks, 2, 0, &drive).expect("a check");
    assert_eq!(
        check.decision,
        RoomDecision::Hold {
            short_bytes: 4 * GB,
            reclaimable_bytes: 7 * GB
        }
    );
}

/// What the walk found about finished renders goes back into the state
/// after it: a take seen all finished keeps the first time it was seen so,
/// one a retry queued again is forgotten, and a deleted take is left as it
/// was.
#[test]
fn the_walk_notes_finished_renders_after_it() {
    let earlier = Instant::now() - Duration::from_secs(30);
    let mut seeded = recorded_state();
    seeded.finished_seen.insert(0, earlier);
    seeded.finished_seen.insert(1, earlier);
    let state = Mutex::new(seeded);
    let blocks = blocks();
    let mut drive = FakeDrive::new(&state, &[("f/b0", 3 * GB), ("f/b1", 4 * GB)]);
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
    check_room(&state, &blocks, 2, 0, &drive).expect("a check");
    {
        let state = lock_or_recover(&state);
        assert_eq!(state.finished_seen.get(&0), Some(&earlier));
        assert_eq!(state.finished_seen.get(&1), None);
    }

    // Take 0 deleted (its folder now under `GONE_BELOW_BYTES`): not walked
    // into the decision, and its note is left alone.
    let drive = FakeDrive::new(&state, &[("f/b1", 4 * GB)]);
    check_room(&state, &blocks, 2, 0, &drive).expect("a check");
    assert_eq!(
        lock_or_recover(&state).finished_seen.get(&0),
        Some(&earlier)
    );
}
