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
}

fn walk(fits: bool) -> Walk {
    Walk {
        starts: vec![],
        cancel: false,
        finish: false,
        fits,
        waiting_on: None,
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
        }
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
            let worker = self.state().clip_started(&self.blocks, Some(tick), true);
            self.started_workers.borrow_mut().push(worker);
        }
        if walk.cancel {
            self.cancel.store(true, Ordering::Relaxed);
        }
        if walk.finish {
            self.state().finished = true;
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

    fn raise_hold(&self, at: usize, waiting_on: Option<&OtherDrive>) {
        assert!(
            self.state.try_lock().is_err(),
            "the hold is raised under the state lock"
        );
        self.raised_for.borrow_mut().push(waiting_on.cloned());
        self.push(Event::Raised(at));
    }

    fn send_holding(&self, next: usize, _check: &Check) {
        self.push(Event::Holding(next));
    }

    fn send_slipped(&self, from: usize, slipped: &[usize], at: usize, _check: &Check) {
        self.push(Event::Slipped {
            from,
            slipped: slipped.to_vec(),
            at,
        });
    }

    fn start_watch(&self, start: WatchStart) {
        self.push(Event::Watch(start));
    }
}

fn watch(next: usize, announced: bool) -> Event {
    Event::Watch(WatchStart {
        next,
        announced,
        waiting_on: None,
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

/// With room, nothing holds, the worker ends, and the next clip's start
/// starts a new one.
#[test]
fn a_clip_with_room_starts_no_hold_and_the_next_start_checks_again() {
    let fake = Fake::new(3, vec![room()]);
    assert_eq!(fake.run(), vec![Event::Measured(1)]);
    let mut state = fake.state();
    assert_eq!(state.watching, None);
    assert!(!state.checking);
    assert_eq!(state.clip_started(&fake.blocks, Some(300), true), Some(1));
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
