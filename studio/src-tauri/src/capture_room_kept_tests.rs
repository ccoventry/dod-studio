use super::super::room_check::{Boundary, KeptRoom, measure_room};
use super::super::watch::Check;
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
        self.check(KeptRoom::Count).decision
    }

    fn check(&self, kept: KeptRoom) -> Check {
        let boundary = Boundary {
            next: 1,
            recording: None,
            kept,
        };
        measure_room(self.state, &blocks(), boundary, self).expect("a check")
    }

    /// Clean-up was asked for room on `volume` and failed on `failed`.
    fn asked(&self, volume: &str, failed: &[&str]) {
        let made = MadeRoom::Deleted {
            failed: failed.iter().map(PathBuf::from).collect(),
            newly_failed: failed.len(),
        };
        let asked = lock_or_recover(self.state)
            .kept
            .asked(volume, Instant::now(), made);
        assert_eq!(asked, Asked::Other);
    }

    fn wait(&self, by: Duration) {
        lock_or_recover(self.state).kept.age(by);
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
    /// Every drive of these holds is plugged in.
    fn drive_is_there(&self, _: &RoomBlock) -> bool {
        true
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
            drive_name: "F:".into(),
            planned_bytes: Some(5 * GB),
            figure: ClipFigure::Planned(5 * GB),
            start_tick: 0,
            stop_tick: 0,
            take_key: String::new(),
            source_streak_indices: vec![],
            link: None,
            plan: None,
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
/// further than the clip needs (4 GB). The hold waits for, and asks clean-up
/// for, that clip alone: none goes for a clip to spare.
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
    let check = drive.check(KeptRoom::Count);
    assert_eq!(check.decision, hold(6 * GB));
    assert_eq!(check.resume_bytes, check.needed_bytes);
    assert_eq!(check.cleanup_pieces(), (vec![5 * GB], None));
    assert_eq!(*drive.sized.borrow(), vec![PathBuf::from("F:/old/b")]);
}

/// Nothing kept there, or a take the delete would refuse: it can't fit.
#[test]
fn a_take_clean_up_would_refuse_is_no_room() {
    let state = Mutex::new(State::default());
    assert_eq!(Kept::new(&state, &[]).decide(), CANNOT_FIT);
    let state = Mutex::new(State::default());
    let refused = Kept::new(&state, &[("F:/old/b", "f", 0)]);
    assert_eq!(refused.decide(), CANNOT_FIT);
    // This batch's own, whose size is already known.
    let state = recorded_long_ago();
    let refused = Kept::new(&state, &[("F:/s/b0/take0000", "f", 0)]);
    assert_eq!(refused.decide(), CANNOT_FIT);
    assert_eq!(refused.sized.borrow().len(), 1, "asked, and refused");
}

/// Before the hold is up the walk is left out, and the check says so.
#[test]
fn a_check_that_leaves_kept_takes_out_never_looks_for_them() {
    let state = Mutex::new(State::default());
    let drive = Kept::new(&state, &[("F:/old/b", "f", 6 * GB)]);
    let check = drive.check(KeptRoom::LeaveOut);
    assert_eq!(check.decision, CANNOT_FIT);
    assert!(check.kept_uncounted);
    assert_eq!(drive.walks.get(), 0);
    assert!(!drive.check(KeptRoom::Count).kept_uncounted);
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
    drive.wait(REASK_EVERY);
    assert_eq!(drive.decide(), hold(6 * GB));
    assert_eq!(drive.walks.get(), 2);
}

/// Block 0's take, handed over long ago.
fn recorded_long_ago() -> Mutex<State> {
    let mut state = State {
        settling: vec![0],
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

/// A finished take of this batch the check already counted isn't added again
/// as a kept one (3 GB can't make up 4, twice 3 would), nor sized again.
#[test]
fn a_take_already_counted_is_not_counted_again_as_kept() {
    let mut state = State {
        settling: vec![0],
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
    assert!(drive.sized.borrow().is_empty());
}

/// b alone on F:, enough for the clip.
fn one_kept(state: &Mutex<State>) -> Kept<'_> {
    Kept::new(state, &[("F:/old/b", "f", 6 * GB)])
}

/// b is the oldest, c the next: both on F:, either enough for the clip.
fn two_kept(state: &Mutex<State>) -> Kept<'_> {
    Kept::new(
        state,
        &[("F:/old/b", "f", 6 * GB), ("F:/old/c", "f", 6 * GB)],
    )
}

/// The first failure is the one that counts, however often clean-up tries.
#[test]
fn a_failed_delete_counts_from_its_first_try() {
    let state = Mutex::new(State::default());
    let drive = one_kept(&state);
    drive.asked("f", &["f:/OLD/b"]);
    assert_eq!(drive.decide(), hold(6 * GB), "it is tried again");
    drive.wait(FAILED_GRACE);
    drive.asked("f", &["f:/OLD/b"]);
    assert_eq!(drive.decide(), CANNOT_FIT);
}

/// #1988: clean-up tries the takes behind one whose delete failed lately, so
/// only the failing take stops counting; the one behind it is still room, and
/// the failing one isn't even sized.
#[test]
fn only_the_take_clean_up_keeps_failing_on_stops_counting() {
    let state = Mutex::new(State::default());
    let drive = two_kept(&state);
    drive.asked("f", &["F:/old/b"]);
    drive.wait(FAILED_GRACE);
    drive.asked("f", &["F:/old/b"]);
    assert_eq!(drive.decide(), hold(6 * GB));
    assert_eq!(*drive.sized.borrow(), vec![PathBuf::from("F:/old/c")]);
}

/// This batch's own take that has only just finished still counts while
/// clean-up fails on an older take: clean-up gets to it first now (#1988).
/// Before, it was no room, and held the batch to the minute after which a
/// hold nothing renders for stops (step 49 of #1946's review).
#[test]
fn a_take_just_finished_behind_a_failing_one_still_counts() {
    let state = recorded_long_ago();
    let mut drive = two_kept(&state);
    drive.row = Some("Finished");
    drive.asked("f", &["F:/old/b"]);
    assert_eq!(drive.decide(), hold(10 * GB));
    drive.wait(FAILED_GRACE);
    assert_eq!(drive.decide(), hold(10 * GB));
}

/// This batch's own finished take, when it is the one clean-up keeps failing
/// on, is no room; its render still to come is.
#[test]
fn a_take_of_this_batch_clean_up_keeps_failing_on_is_no_room() {
    let state = recorded_long_ago();
    let mut drive = Kept::new(&state, &[]);
    drive.row = Some("Finished");
    drive.asked("f", &["F:/s/b0/take0000"]);
    assert_eq!(drive.decide(), hold(10 * GB));
    drive.wait(FAILED_GRACE);
    assert_eq!(drive.decide(), CANNOT_FIT);
    drive.row = Some("Rendering");
    assert_eq!(drive.decide(), hold(0), "its render still comes");
}

/// A take counts again once clean-up no longer fails on it: an ask there got
/// by without it. One for another drive says nothing about it.
#[test]
fn a_delete_that_stopped_failing_counts_again() {
    let state = Mutex::new(State::default());
    let drive = one_kept(&state);
    drive.asked("f", &["F:/old/b"]);
    drive.wait(Duration::from_secs(600));
    drive.asked("g", &["G:/old/a"]);
    assert_eq!(drive.decide(), CANNOT_FIT, "G: was asked, not F:");
    drive.asked("f", &[]);
    assert_eq!(drive.decide(), hold(6 * GB));
}

/// A take that failed in an earlier hold gets another chance in the next one:
/// the file may have been closed meanwhile, with no ask since to tell.
#[test]
fn a_new_hold_counts_a_take_that_failed_before() {
    let state = Mutex::new(State::default());
    let drive = one_kept(&state);
    drive.asked("f", &["F:/old/b"]);
    drive.wait(Duration::from_secs(600));
    assert_eq!(drive.decide(), CANNOT_FIT);
    lock_or_recover(&state).start_watch(1);
    assert_eq!(drive.decide(), hold(6 * GB));
}

/// What the watch hears: a shortfall as it is, anything else as nothing to
/// say. One such ask leaves a failure noted; once none on that drive has
/// failed on the take for two asks' time, it counts again, as its file may be
/// closed by now. Asks on another drive never clear it.
#[test]
fn a_failure_lapses_once_asks_there_stop_trying_the_take() {
    let state = Mutex::new(State::default());
    let drive = one_kept(&state);
    drive.asked("f", &["F:/old/b"]);
    drive.wait(FAILED_GRACE);
    drive.asked("f", &["F:/old/b"]);
    assert_eq!(drive.decide(), CANNOT_FIT);
    let fall = crate::take_cleanup_manager::Shortfall {
        needed_bytes: 2,
        available_bytes: 1,
        moved_takes: 0,
    };
    let asked = |volume, made| {
        lock_or_recover(&state)
            .kept
            .asked(volume, Instant::now(), made)
    };
    drive.wait(REASK_EVERY);
    assert_eq!(asked("f", MadeRoom::Short(fall)), Asked::Short(fall));
    assert_eq!(asked("f", MadeRoom::Nothing), Asked::Other);
    assert_eq!(asked("f", MadeRoom::OnlyFallbackFits), Asked::NoSpare);
    assert_eq!(drive.decide(), CANNOT_FIT, "tried one ask ago");
    drive.wait(REASK_EVERY);
    asked("g", MadeRoom::Short(fall));
    assert_eq!(drive.decide(), CANNOT_FIT, "G: was asked, not F:");
    asked("f", MadeRoom::Short(fall));
    assert_eq!(drive.decide(), hold(6 * GB));
}
