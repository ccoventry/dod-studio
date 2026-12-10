use super::super::room_check::{KeptRoom, measure_room};
use super::super::{ClipFigure, RoomBlock};
use super::*;
use crate::render_manager::TakeRender;
use native::hlcr::capture_room::RoomDecision;
use native::hlcr::take_cleanup::{AfterFinish, CleanupPolicy};
use std::cell::{Cell, RefCell};

const GB: u64 = 1024 * 1024 * 1024;

/// 16 GB free, 15 kept free: block 1's 5 GB clip is 4 GB short. The takes in
/// `kept` are finished; every walk checks the state is unlocked.
struct Kept<'a> {
    state: &'a Mutex<State>,
    kept: RefCell<Vec<(&'static str, &'static str, u64)>>,
    /// What block 0's row in the Render tab says, if it has one.
    row: Option<&'static str>,
    /// What block 0's take measures.
    raw: u64,
    walks: Cell<usize>,
    sized: RefCell<Vec<PathBuf>>,
}

impl<'a> Kept<'a> {
    fn new(state: &'a Mutex<State>, kept: &[(&'static str, &'static str, u64)]) -> Self {
        Self {
            state,
            kept: RefCell::new(kept.to_vec()),
            row: None,
            raw: 10 * GB,
            walks: Cell::new(0),
            sized: RefCell::default(),
        }
    }

    fn unlocked(&self) {
        assert!(self.state.try_lock().is_ok(), "read with the state locked");
    }

    fn decide(&self) -> RoomDecision {
        self.decide_with(KeptRoom::Count)
    }

    fn decide_with(&self, kept: KeptRoom) -> RoomDecision {
        measure_room(self.state, &blocks(), 1, None, kept, self)
            .expect("a check")
            .decision
    }
}

impl RoomDrive for Kept<'_> {
    fn free_bytes(&self, _: &Path) -> Option<u64> {
        Some(16 * GB)
    }
    fn headroom_bytes(&self, _: &Path) -> u64 {
        15 * GB
    }
    fn policy(&self) -> CleanupPolicy {
        CleanupPolicy {
            after_finish: AfterFinish::Delete,
            only_when_space_needed: true,
        }
    }
    fn exports_on(&self, _: &str) -> bool {
        true
    }
    fn exports_reserved_on(&self, _: &str) -> u64 {
        0
    }
    fn take_bytes(&self, _: &Path) -> u64 {
        self.raw
    }
    fn renders_under(&self, _: &Path) -> Vec<TakeRender> {
        self.row
            .map(|status| TakeRender {
                status: status.into(),
                output_path: String::new(),
                output_size_bytes: None,
            })
            .into_iter()
            .collect()
    }
    fn deleting_under(&self, _: &Path) -> bool {
        false
    }
    fn kept_takes(&self) -> Vec<KeptTake> {
        self.unlocked();
        self.walks.set(self.walks.get() + 1);
        self.kept
            .borrow()
            .iter()
            .map(|&(folder, volume, _)| KeptTake {
                folder: PathBuf::from(folder),
                volume: volume.into(),
            })
            .collect()
    }
    fn deletion_bytes(&self, folder: &Path) -> Option<u64> {
        self.unlocked();
        self.sized.borrow_mut().push(folder.to_path_buf());
        self.kept
            .borrow()
            .iter()
            .find(|(f, _, _)| Path::new(f) == folder)
            .map(|&(_, _, bytes)| bytes)
            .filter(|&bytes| bytes > 0)
    }
}

fn blocks() -> Vec<RoomBlock> {
    ["F:/s/b0", "F:/s/b1"]
        .into_iter()
        .map(|folder| RoomBlock {
            folder: PathBuf::from(folder),
            volume: "f".into(),
            planned_bytes: Some(5 * GB),
            figure: ClipFigure::Planned(5 * GB),
            start_tick: 0,
            stop_tick: 0,
            take_key: String::new(),
            source_streak_indices: vec![],
            link: None,
        })
        .collect()
}

const CANNOT_FIT: RoomDecision = RoomDecision::CannotFit {
    short_bytes: 4 * GB,
};

fn hold(reclaimable_bytes: u64) -> RoomDecision {
    RoomDecision::Hold {
        short_bytes: 4 * GB,
        reclaimable_bytes,
    }
}

/// Finished takes of older batches count on their own drive only, sized no
/// further than the clip and one to spare need (9 GB).
#[test]
fn older_finished_takes_on_the_drive_count_until_there_is_enough() {
    let state = Mutex::new(State::default());
    let drive = Kept::new(
        &state,
        &[
            ("G:/old/a", "g", 50 * GB),
            ("F:/old/b", "f", 6 * GB),
            ("F:/old/c", "f", 6 * GB),
            ("F:/old/d", "f", 6 * GB),
        ],
    );
    assert_eq!(drive.decide(), hold(12 * GB));
    assert_eq!(
        *drive.sized.borrow(),
        vec![PathBuf::from("F:/old/b"), PathBuf::from("F:/old/c")]
    );
}

/// Nothing kept there, or a take the delete would refuse: it can't fit.
#[test]
fn a_take_clean_up_would_refuse_is_no_room() {
    let state = Mutex::new(State::default());
    assert_eq!(Kept::new(&state, &[]).decide(), CANNOT_FIT);
    let state = Mutex::new(State::default());
    let refused = Kept::new(&state, &[("F:/old/b", "f", 0)]);
    assert_eq!(refused.decide(), CANNOT_FIT);
}

/// Before the hold is up the walk is left out.
#[test]
fn a_check_that_leaves_kept_takes_out_never_looks_for_them() {
    let state = Mutex::new(State::default());
    let drive = Kept::new(&state, &[("F:/old/b", "f", 6 * GB)]);
    assert_eq!(drive.decide_with(KeptRoom::LeaveOut), CANNOT_FIT);
    assert_eq!(drive.walks.get(), 0);
}

/// One walk serves the looks of the next seconds; then the folders are
/// walked again, and a take finished since is found.
#[test]
fn the_list_of_kept_takes_is_used_for_a_while_then_made_again() {
    let state = Mutex::new(State::default());
    let drive = Kept::new(&state, &[]);
    assert_eq!(drive.decide(), CANNOT_FIT);
    drive.kept.borrow_mut().push(("F:/old/b", "f", 6 * GB));
    assert_eq!(drive.decide(), CANNOT_FIT);
    assert_eq!(drive.walks.get(), 1);
    if let Some((at, _)) = lock_or_recover(&state).kept.listed.as_mut() {
        *at = at.checked_sub(LIST_AGAIN).expect("a clock that old");
    }
    assert_eq!(drive.decide(), hold(6 * GB));
    assert_eq!(drive.walks.get(), 2);
}

/// Block 0's take, handed over long ago.
fn recorded_long_ago() -> Mutex<State> {
    let mut state = State {
        settling: 1,
        ..State::default()
    };
    state.take_settled(0, None, Some(10 * GB), false);
    let long_ago = Instant::now().checked_sub(Duration::from_secs(600));
    state
        .handed_over
        .insert(0, long_ago.expect("a clock that old"));
    Mutex::new(state)
}

/// The batch's own take counts once and whole (its clip is written), also
/// when its finished row was cleared from the Render tab, and however its
/// folder is spelled; one whose render failed isn't kept for room at all.
#[test]
fn a_finished_take_whose_row_was_cleared_still_counts() {
    let state = recorded_long_ago();
    let drive = Kept::new(&state, &[("f:/S/b0/take0000", "f", 10 * GB)]);
    assert_eq!(drive.decide(), hold(10 * GB));

    let state = recorded_long_ago();
    let mut failed = Kept::new(&state, &[]);
    failed.row = Some("Error");
    assert_eq!(failed.decide(), CANNOT_FIT);
}

/// A finished take of this batch the check already counted isn't added again as a
/// kept one: 3 GB can't make up 4, twice 3 would.
#[test]
fn a_take_already_counted_is_not_counted_again_as_kept() {
    let mut state = State {
        settling: 1,
        ..State::default()
    };
    state.take_settled(0, None, Some(3 * GB), false);
    state.handed_over.insert(0, Instant::now());
    let state = Mutex::new(state);
    let mut drive = Kept::new(&state, &[("F:/s/b0/take0000", "f", 3 * GB)]);
    drive.row = Some("Finished");
    drive.raw = 3 * GB;
    assert_eq!(drive.decide(), CANNOT_FIT);
    assert_eq!(drive.walks.get(), 1);
}

/// The first failure is the one that counts, however often clean-up tries.
#[test]
fn a_failed_delete_counts_from_its_first_try() {
    let state = Mutex::new(State::default());
    let drive = Kept::new(&state, &[("F:/old/b", "f", 6 * GB)]);
    let folder = PathBuf::from("f:/OLD/b");
    lock_or_recover(&state).kept.note_failed([&folder]);
    assert_eq!(drive.decide(), hold(6 * GB), "it is tried again");
    lock_or_recover(&state)
        .kept
        .failed_ago("F:/old/b", FINISHED_GRACE);
    lock_or_recover(&state).kept.note_failed([&folder]);
    assert_eq!(drive.decide(), CANNOT_FIT);
}
