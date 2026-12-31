//! The room-check worker after a clip starts (#1614), run against the real
//! `State` with a fake drive: clips that start while it measures move the
//! batch on exactly as `START_RECORD` does in a running batch.

use super::super::{RoomBlock, room_blocks};
use super::*;
use native::patch::types::CaptureBlock;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

const GB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
enum Event {
    Measured(usize),
    Raised(usize),
    Holding(usize),
    /// The hold began for a clip whose drive can't be read (#2014).
    HoldingForDrive(usize),
    /// The worker looked at the clip's drive (#2014).
    LookedAtDrive(usize),
    /// The worker dropped the cached free space (#2014).
    Forgot,
    Slipped {
        from: usize,
        slipped: Vec<usize>,
        at: usize,
    },
    Watch(WatchStart),
}

/// What one measure does meanwhile (clips starting, a cancel) and finds.
struct Walk {
    starts: Vec<i64>,
    cancel: bool,
    finish: bool,
    fits: bool,
    waiting_on: Option<OtherDrive>,
    /// The clip's drive isn't there, and no other drive took it: the
    /// measure finds nothing.
    gone: bool,
    /// The clip's drive is there, but its free space can't be read (a
    /// share Windows lists no volume for): the measure finds nothing.
    unmeasured: bool,
}

fn walk(fits: bool) -> Walk {
    Walk {
        starts: vec![],
        cancel: false,
        finish: false,
        fits,
        waiting_on: None,
        gone: false,
        unmeasured: false,
    }
}

/// The clip's drive isn't there, and no other capture drive takes it.
fn drive_gone() -> Walk {
    Walk {
        gone: true,
        ..short()
    }
}

/// The clip's drive is there, its free space unknown.
fn unmeasured() -> Walk {
    Walk {
        unmeasured: true,
        ..short()
    }
}

/// What happens before one look at the clip's drive, and what it finds.
struct DriveLook {
    starts: Vec<i64>,
    there: bool,
}

fn there() -> DriveLook {
    DriveLook {
        starts: vec![],
        there: true,
    }
}

fn gone() -> DriveLook {
    DriveLook {
        starts: vec![],
        there: false,
    }
}

/// The next clip starts before the look.
fn clip_starts(tick: i64) -> DriveLook {
    DriveLook {
        starts: vec![tick],
        there: true,
    }
}

fn short() -> Walk {
    walk(false)
}

fn other_drive() -> OtherDrive {
    OtherDrive {
        folder: PathBuf::from("e/s/b1"),
        volume: "e".into(),
    }
}

/// The clip can't record to its own drive and waits for another.
fn waits_for_other_drive() -> Walk {
    Walk {
        waiting_on: Some(other_drive()),
        ..short()
    }
}

fn room() -> Walk {
    walk(true)
}

struct Fake {
    blocks: Vec<RoomBlock>,
    state: Mutex<State>,
    cancel: AtomicBool,
    walks: RefCell<VecDeque<Walk>>,
    events: RefCell<Vec<Event>>,
    /// What `START_RECORD` answered for each clip started during a walk:
    /// `Some` would start a second worker.
    started_workers: RefCell<Vec<Option<usize>>>,
    /// The other drive each raised hold was handed.
    raised_for: RefCell<Vec<Option<OtherDrive>>>,
    /// Whether each raised hold was for a clip whose drive is gone.
    raised_gone: RefCell<Vec<bool>>,
    /// The looks at the clip's drive between the check and its start, in
    /// order; with none left, the batch ends.
    drive_looks: RefCell<VecDeque<DriveLook>>,
    /// What the coming look at the clip's drive finds.
    drive_there: std::cell::Cell<bool>,
    /// How many times a gone drive was noted (#2014).
    noted_gone: std::cell::Cell<usize>,
}

fn block(start: i32) -> CaptureBlock {
    CaptureBlock {
        demo_name: "d".into(),
        block_index: 0,
        drive_index: 0,
        take_folder: PathBuf::from("x"),
        take_key: String::new(),
        source_streak_indices: vec![],
        start_tick: start,
        end_tick: start + 100,
        record_start_tick: start,
        record_stop_tick: start + 100,
        ramped_gaps: 0,
        plan: None,
        planned_bytes: None,
        route_link: None,
    }
}

impl Fake {
    /// A batch of `clips` clips (record ticks 100, 300, 500, ...) whose
    /// first clip just started, so its worker runs; `walks` are what its
    /// measures find, in order.
    fn new(clips: i32, walks: Vec<Walk>) -> Self {
        let blocks = room_blocks(&(0..clips).map(|i| block(100 + 200 * i)).collect::<Vec<_>>());
        let mut state = State::default();
        assert_eq!(state.clip_started(&blocks, Some(100), true), Some(0));
        Self {
            blocks,
            state: Mutex::new(state),
            cancel: AtomicBool::new(false),
            walks: RefCell::new(walks.into()),
            events: RefCell::new(vec![]),
            started_workers: RefCell::new(vec![]),
            raised_for: RefCell::new(vec![]),
            raised_gone: RefCell::new(vec![]),
            drive_looks: RefCell::new(VecDeque::new()),
            drive_there: std::cell::Cell::new(true),
            noted_gone: std::cell::Cell::new(0),
        }
    }

    /// The same batch before its first clip starts, with the worker the
    /// room starts to watch clip 1's drive (#2014).
    fn before_the_first_clip(clips: i32, walks: Vec<Walk>) -> Self {
        let fake = Self::new(clips, walks);
        *fake.state() = State {
            checking: true,
            ..State::default()
        };
        fake
    }

    /// The looks at the clip's drive after the first check.
    fn with_drive_looks(self, looks: Vec<DriveLook>) -> Self {
        *self.drive_looks.borrow_mut() = looks.into();
        self
    }

    fn start_clip(&self, tick: i64) {
        let worker = self.state().clip_started(&self.blocks, Some(tick), true);
        self.started_workers.borrow_mut().push(worker);
    }

    fn run(&self) -> Vec<Event> {
        run_checks(self);
        self.events.borrow().clone()
    }

    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        lock_or_recover(&self.state)
    }
}

impl StartEnv for Fake {
    fn state(&self) -> &Mutex<State> {
        &self.state
    }

    fn cancel(&self) -> &AtomicBool {
        &self.cancel
    }

    fn block_count(&self) -> usize {
        self.blocks.len()
    }

    fn measure(&self, next: usize) -> Option<Check> {
        assert!(
            self.state.try_lock().is_ok(),
            "measured with the state locked"
        );
        self.push(Event::Measured(next));
        let walk = self.walks.borrow_mut().pop_front().expect("a walk left");
        for tick in walk.starts {
            self.start_clip(tick);
        }
        if walk.cancel {
            self.cancel.store(true, Ordering::Relaxed);
        }
        if walk.finish {
            self.state().finished = true;
        }
        if walk.gone || walk.unmeasured {
            self.drive_there.set(!walk.gone);
            return None;
        }
        let decision = if walk.fits {
            RoomDecision::Continue
        } else {
            RoomDecision::Hold {
                short_bytes: GB,
                reclaimable_bytes: 2 * GB,
            }
        };
        Some(Check {
            decision,
            resume_bytes: if walk.fits { GB } else { 2 * GB },
            needed_bytes: 2 * GB,
            free_bytes: GB,
            next_clip_bytes: GB,
            writing_bytes: 0,
            reclaimable_bytes: 0,
            finished_takes: 0,
            render_awaited: false,
            waiting_on: walk.waiting_on,
            kept_uncounted: false,
        })
    }

    fn raise_hold(&self, at: usize, waiting_on: Option<&OtherDrive>, drive_gone: bool) {
        assert!(
            self.state.try_lock().is_err(),
            "the hold is raised under the state lock"
        );
        self.raised_for.borrow_mut().push(waiting_on.cloned());
        self.raised_gone.borrow_mut().push(drive_gone);
        self.push(Event::Raised(at));
    }

    fn send_holding(&self, next: usize, check: Option<&Check>) {
        self.push(if check.is_some() {
            Event::Holding(next)
        } else {
            Event::HoldingForDrive(next)
        });
    }

    fn send_slipped(&self, from: usize, slipped: &[usize], at: usize, _check: Option<&Check>) {
        self.push(Event::Slipped {
            from,
            slipped: slipped.to_vec(),
            at,
        });
    }

    fn start_watch(&self, start: WatchStart) {
        self.push(Event::Watch(start));
    }

    fn wait_for_drive_look(&self) {
        let Some(look) = self.drive_looks.borrow_mut().pop_front() else {
            self.state().finished = true;
            return;
        };
        for tick in look.starts {
            self.start_clip(tick);
        }
        self.drive_there.set(look.there);
    }

    fn drive_is_there(&self, next: usize) -> bool {
        assert!(
            self.state.try_lock().is_ok(),
            "the drive is read with the state locked"
        );
        self.push(Event::LookedAtDrive(next));
        self.drive_there.get()
    }

    fn note_drive_gone(&self) {
        assert!(
            self.state.try_lock().is_ok(),
            "the recording clip's drive is read with the state locked"
        );
        self.noted_gone.set(self.noted_gone.get() + 1);
    }

    fn forget_free_space(&self) {
        self.push(Event::Forgot);
    }
}

fn watch(next: usize, announced: bool) -> Event {
    Event::Watch(WatchStart {
        next,
        announced,
        waiting_on: None,
        drive_gone: false,
    })
}

/// The watch of a hold that waits for the clip's drive to be back (#2014).
fn watch_for_drive(next: usize) -> Event {
    Event::Watch(WatchStart {
        next,
        announced: true,
        waiting_on: None,
        drive_gone: true,
    })
}

/// A hold for another drive's room (#1489) puts that drive's renders first
/// as it is raised, and its watcher starts knowing so.
#[test]
fn a_hold_for_another_drive_is_raised_for_that_drive() {
    let fake = Fake::new(3, vec![waits_for_other_drive()]);
    let events = fake.run();
    assert_eq!(*fake.raised_for.borrow(), vec![Some(other_drive())]);
    assert_eq!(
        events.last(),
        Some(&Event::Watch(WatchStart {
            next: 1,
            announced: true,
            waiting_on: Some(other_drive()),
            drive_gone: false,
        }))
    );
}

/// The clip that waited for the other drive started meanwhile: the hold is
/// for the clip after it, on that clip's own drive.
#[test]
fn a_hold_that_landed_further_on_is_not_for_the_other_drive() {
    let fake = Fake::new(
        4,
        vec![Walk {
            starts: vec![300],
            ..waits_for_other_drive()
        }],
    );
    let events = fake.run();
    assert_eq!(*fake.raised_for.borrow(), vec![None]);
    assert_eq!(events.last(), Some(&watch(2, false)));
}

#[test]
fn a_clip_short_of_room_holds_the_batch_where_it_was_measured() {
    let fake = Fake::new(3, vec![short()]);
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::Raised(1),
            Event::Holding(1),
            watch(1, true)
        ]
    );
    assert_eq!(fake.state().watching, Some(1));
    assert!(!fake.state().checking);
}

/// With room, nothing holds; the worker watches the clip's drive until the
/// clip starts, and checks the boundary after it then, without a second
/// worker (#2014).
#[test]
fn a_clip_with_room_starts_no_hold_and_its_start_is_checked_by_the_same_worker() {
    let fake =
        Fake::new(3, vec![room(), short()]).with_drive_looks(vec![there(), clip_starts(300)]);
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::LookedAtDrive(1),
            Event::Measured(2),
            Event::Raised(2),
            Event::Holding(2),
            watch(2, true)
        ]
    );
    assert_eq!(*fake.started_workers.borrow(), vec![None]);
    assert!(!fake.state().checking);
}

/// Once the batch ends, the worker stops watching and a later start (of the
/// next batch's state) starts a worker again.
#[test]
fn the_drive_watch_ends_with_the_batch() {
    let fake = Fake::new(3, vec![room()]);
    assert_eq!(fake.run(), vec![Event::Measured(1)]);
    let mut state = fake.state();
    assert_eq!(state.watching, None);
    assert!(!state.checking);
    assert_eq!(state.clip_started(&fake.blocks, Some(300), true), Some(1));
}

/// #2014: the clip's drive is unplugged after the check, while the clip
/// before records: the worker sees it go and checks the boundary again,
/// which sends the clip elsewhere or holds the batch, before the clip starts.
/// On a drive that is there, it only looks.
#[test]
fn a_drive_that_goes_after_the_check_is_checked_again_before_the_clip_starts() {
    let fake = Fake::new(3, vec![room(), room()]).with_drive_looks(vec![there(), there(), gone()]);
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::LookedAtDrive(1),
            Event::LookedAtDrive(1),
            Event::LookedAtDrive(1),
            Event::Forgot,
            Event::Measured(1),
        ]
    );
}

/// #2014: a look that finds the next clip's drive gone
/// notes it, so the clip recording on that drive is judged as written while
/// it went; looks that find the drive there note nothing.
#[test]
fn a_gone_look_by_the_drive_watch_is_noted() {
    let fake = Fake::new(3, vec![room(), room()]).with_drive_looks(vec![there(), gone()]);
    fake.run();
    assert_eq!(fake.noted_gone.get(), 1);
}

#[test]
fn looks_that_find_the_drive_there_note_nothing() {
    let fake = Fake::new(3, vec![room()]).with_drive_looks(vec![there(), there()]);
    fake.run();
    assert_eq!(fake.noted_gone.get(), 0);
}

/// The check that finds the drive gone (no measure) notes it too.
#[test]
fn a_check_that_finds_the_drive_gone_notes_it() {
    let fake = Fake::new(3, vec![drive_gone()]);
    fake.run();
    assert_eq!(fake.noted_gone.get(), 1);
}

/// #2014: a drive that can't be read, with no other capture drive to take
/// the clip, holds the batch before it (until the drive can be read again)
/// rather than letting it record into nothing.
#[test]
fn a_clip_whose_drive_is_gone_with_nowhere_to_go_holds_the_batch() {
    let fake = Fake::new(3, vec![drive_gone()]);
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::LookedAtDrive(1),
            Event::Raised(1),
            Event::HoldingForDrive(1),
            watch_for_drive(1)
        ]
    );
    assert_eq!(*fake.raised_for.borrow(), vec![None]);
    assert_eq!(*fake.raised_gone.borrow(), vec![true]);
}

/// #2014: the same found by the drive watch after a check that had room.
#[test]
fn a_drive_that_goes_with_nowhere_to_go_holds_the_batch() {
    let fake = Fake::new(3, vec![room(), drive_gone()]).with_drive_looks(vec![gone()]);
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::LookedAtDrive(1),
            Event::Forgot,
            Event::Measured(1),
            Event::LookedAtDrive(1),
            Event::Raised(1),
            Event::HoldingForDrive(1),
            watch_for_drive(1)
        ]
    );
}

/// #2014: clip 1's drive is watched from the batch's start, since the
/// launch, the load and the first seek take as long as any clip: one
/// unplugged then holds the batch before clip 1, the cached free space
/// dropped before the check so it reads the drive as it is now.
#[test]
fn a_drive_gone_before_the_first_clip_holds_the_batch_before_it() {
    let fake =
        Fake::before_the_first_clip(3, vec![drive_gone()]).with_drive_looks(vec![there(), gone()]);
    watch_then_check(&fake, 0);
    assert_eq!(
        *fake.events.borrow(),
        vec![
            Event::LookedAtDrive(0),
            Event::LookedAtDrive(0),
            Event::Forgot,
            Event::Measured(0),
            Event::LookedAtDrive(0),
            Event::Raised(0),
            Event::HoldingForDrive(0),
            watch_for_drive(0)
        ]
    );
    assert_eq!(*fake.raised_gone.borrow(), vec![true]);
}

/// #2014: once clip 1 starts, the worker that watched its drive checks the
/// boundary after it, as a worker a clip start began would; no second
/// worker starts.
#[test]
fn the_first_clips_watch_hands_over_to_the_check_after_it() {
    let fake = Fake::before_the_first_clip(3, vec![short()])
        .with_drive_looks(vec![there(), clip_starts(100)]);
    watch_then_check(&fake, 0);
    assert_eq!(
        *fake.events.borrow(),
        vec![
            Event::LookedAtDrive(0),
            Event::Measured(1),
            Event::Raised(1),
            Event::Holding(1),
            watch(1, true)
        ]
    );
    assert_eq!(*fake.started_workers.borrow(), vec![None]);
}

/// #2014: a hold that ended with its clip still to start leaves that clip's
/// drive to the worker: a drive unplugged after the hold lifted is seen and
/// holds the batch again, rather than going unwatched.
#[test]
fn a_clip_whose_hold_ended_has_its_drive_watched_again() {
    let fake = Fake::new(3, vec![drive_gone()]).with_drive_looks(vec![there(), gone()]);
    {
        let mut state = fake.state();
        state.check_wanted = false;
        state.start_watch(1);
        state.release_watch(1);
    }
    assert_eq!(
        fake.run(),
        vec![
            Event::LookedAtDrive(1),
            Event::LookedAtDrive(1),
            Event::Forgot,
            Event::Measured(1),
            Event::LookedAtDrive(1),
            Event::Raised(1),
            Event::HoldingForDrive(1),
            watch_for_drive(1)
        ]
    );
}

/// #2014: a drive that is there with only its free space unknown (a share
/// Windows lists no volume for) is not a gone drive: the batch goes on
/// unheld, as no hold is raised on a guess (#1613).
#[test]
fn a_drive_there_with_its_free_space_unknown_holds_nothing() {
    let fake = Fake::new(3, vec![unmeasured()]);
    assert_eq!(
        fake.run(),
        vec![Event::Measured(1), Event::LookedAtDrive(1)]
    );
    assert_eq!(fake.state().watching, None);
}

/// #2014: the last clip's boundary has no clip after it: nothing is held for.
#[test]
fn a_boundary_past_the_last_clip_is_not_a_drive_gone() {
    let fake = Fake::new(1, vec![drive_gone()]);
    assert_eq!(fake.run(), vec![Event::Measured(1)]);
    assert_eq!(fake.state().watching, None);
}

/// B1 of #1637's review: a walk slower than a clip. Clip 2 starts while the
/// check for its boundary walks: the hold goes to the boundary the batch is
/// at now (before block 2) and says clip 2 slipped. Dropping it, the old
/// shape, left every walk slower than a clip without a hold for good.
#[test]
fn a_clip_starting_during_the_walk_moves_the_hold_to_the_boundary_after_it() {
    let fake = Fake::new(
        4,
        vec![Walk {
            starts: vec![300],
            ..short()
        }],
    );
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::Raised(2),
            Event::Slipped {
                from: 1,
                slipped: vec![1],
                at: 2
            },
            watch(2, false)
        ]
    );
    assert_eq!(fake.state().watching, Some(2));
}

/// Two clips start during one walk: both get their line, and the hold lands
/// after the newer.
#[test]
fn every_clip_starting_during_the_walk_is_said_and_the_hold_lands_after_the_last() {
    let fake = Fake::new(
        4,
        vec![Walk {
            starts: vec![300, 500],
            ..short()
        }],
    );
    let events = fake.run();
    assert_eq!(
        events[2],
        Event::Slipped {
            from: 1,
            slipped: vec![1, 2],
            at: 3
        }
    );
    assert_eq!(fake.state().watching, Some(3));
}

/// B3 of #1637's review: a clip starting while the worker walks starts no
/// second worker; the one running checks the newest boundary next, once.
#[test]
fn clips_starting_during_a_walk_are_checked_by_the_same_worker_at_the_newest_boundary() {
    let fake = Fake::new(
        4,
        vec![
            Walk {
                starts: vec![300, 500],
                ..room()
            },
            short(),
        ],
    );
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::Measured(3),
            Event::Raised(3),
            Event::Holding(3),
            watch(3, true)
        ]
    );
    assert_eq!(*fake.started_workers.borrow(), vec![None, None]);
}

/// The batch's last clip starts during the walk: no boundary is left to hold
/// at, so the clip's line is said and nothing holds.
#[test]
fn the_last_clip_starting_during_the_walk_leaves_nothing_to_hold_for() {
    let fake = Fake::new(
        3,
        vec![Walk {
            starts: vec![300, 500],
            ..short()
        }],
    );
    assert_eq!(
        fake.run(),
        vec![
            Event::Measured(1),
            Event::Slipped {
                from: 1,
                slipped: vec![1, 2],
                at: 3
            }
        ]
    );
    assert_eq!(fake.state().watching, None);
}

/// B4 of #1637's review: a batch cancelled while the check walks starts no
/// hold, says nothing and starts no watcher.
#[test]
fn a_batch_cancelled_during_the_walk_starts_no_hold() {
    let fake = Fake::new(
        3,
        vec![Walk {
            cancel: true,
            ..short()
        }],
    );
    assert_eq!(fake.run(), vec![Event::Measured(1)]);
    assert_eq!(fake.state().watching, None);
    assert!(!fake.state().checking);
}

/// A batch that ended while the check walked starts no hold either.
#[test]
fn a_batch_ending_during_the_walk_starts_no_hold() {
    let fake = Fake::new(
        3,
        vec![Walk {
            finish: true,
            ..short()
        }],
    );
    assert_eq!(fake.run(), vec![Event::Measured(1)]);
    assert_eq!(fake.state().watching, None);
}
