//! The hold watcher's decisions, run against a fake drive and clock (#1613).
//! The watch itself lives in the real `State`, so a clip starting mid-hold
//! moves it exactly as `START_RECORD` does in a running batch.

use super::super::{RoomBlock, State, room_blocks};
use super::*;
use crate::take_cleanup_manager::Shortfall;
use native::patch::types::CaptureBlock;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

const GB: u64 = 1024 * 1024 * 1024;
/// A look the watcher keeps going past is a bug in the test or the loop.
const MAX_LOOKS: usize = 500;

#[derive(Debug, Clone, PartialEq)]
enum Event {
    Moved(usize),
    Boundary(usize),
    MadeRoom(usize),
    Released(usize),
    ReleaseRefused(usize),
    GoingOn {
        next: usize,
        free: u64,
        waited: Duration,
    },
    GoingOnWithoutSpare {
        next: usize,
        free: u64,
        waited: Duration,
    },
    ReleasedUnmeasured(usize, Duration),
    Stopped(usize, Stuck),
    StoppedDriveGone(usize),
    /// The hold landed on a clip whose drive is gone (#2014).
    BoundaryDriveGone(usize),
    /// The clip's gone drive can be read again (#2014).
    DriveBack(usize),
    /// A look found the clip's drive gone: the status the app shows
    /// (#2014).
    DriveGone {
        next: usize,
        held: bool,
        stops_in: Option<Duration>,
    },
    /// The cached free space was dropped for a fresh look (#2014).
    Forgot,
    /// The volume the hold now waits for; `None`: the clip's own.
    DriveChanged(Option<String>),
    TriedOtherDrives,
    Status {
        state: HoldState,
        short: u64,
        eta: Option<f64>,
    },
    EndUnreleased,
    Cleared,
}

/// What the drive shows at one look; may start a clip (its record tick) the
/// way a `START_RECORD` racing the hold does, during the look or just before
/// the release that follows it, and may change whether anything is
/// rendering.
struct Scene {
    look: Look,
    clip_starts: Option<i64>,
    /// A second clip starting in the same look, after `clip_starts`.
    also_starts: Option<i64>,
    /// A clip starting after the look, just before the release it leads to.
    starts_before_release: Option<i64>,
    renders: Option<bool>,
}

struct Fake {
    blocks: Vec<RoomBlock>,
    state: RefCell<State>,
    clock: Cell<Instant>,
    cancelled: Cell<bool>,
    renders_pending: Cell<bool>,
    looks: Cell<usize>,
    scene: Box<dyn Fn(usize, usize) -> Scene>,
    events: RefCell<Vec<Event>>,
    /// Each move's block it left, the blocks that started, and the last
    /// look at the block it left.
    moves: RefCell<Vec<(usize, Vec<usize>, Option<Check>)>>,
    /// Whether each move left a block whose drive was gone (#2014).
    moved_gone: RefCell<Vec<bool>>,
    /// The tick of a clip that starts just before the next release.
    start_at_release: Cell<Option<i64>>,
    /// A newer hold that starts on this block as soon as this watch ends,
    /// before the watcher clears its line.
    hold_after_end: Cell<Option<usize>>,
    /// What take clean-up answers at look number `n` (from 0): `Some`, no
    /// deletion makes room by that much.
    cleanup_short: RefCell<Box<dyn Fn(usize) -> Option<Shortfall>>>,
    /// Whether clean-up answers at look number `n` that no deletion makes
    /// room for a clip to spare (`Asked::NoSpare`), when `cleanup_short` has
    /// nothing to say.
    no_spare: RefCell<Box<dyn Fn(usize) -> bool>>,
    /// Each clean-up request: whether it said its shortfall, as
    /// `take_cleanup_manager::make_room` decides it.
    short_reports: RefCell<Vec<bool>>,
    /// The batch is cancelled while clean-up runs on this look (from 0).
    cancel_at_look: Cell<Option<usize>>,
    /// A clip that can't fit gets one more look, at the other drives.
    other_drives: Cell<bool>,
    /// Clean-up asked on this look (from 0) takes this long.
    slow_clean_up: Cell<Option<(usize, Duration)>>,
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
    /// A batch of three clips (record ticks 100, 300, 500), held before
    /// block 1 while block 0 records. `scene(next, look)` is what look
    /// number `look` (from 0) at block `next` finds.
    fn new(scene: impl Fn(usize, usize) -> Scene + 'static) -> Self {
        Self {
            blocks: room_blocks(&[block(100), block(300), block(500)]),
            state: RefCell::new(State {
                watching: Some(1),
                recording: Some(0),
                next_start: 1,
                ..State::default()
            }),
            clock: Cell::new(Instant::now()),
            cancelled: Cell::new(false),
            renders_pending: Cell::new(true),
            looks: Cell::new(0),
            scene: Box::new(scene),
            events: RefCell::new(Vec::new()),
            moves: RefCell::new(Vec::new()),
            moved_gone: RefCell::new(Vec::new()),
            start_at_release: Cell::new(None),
            hold_after_end: Cell::new(None),
            cleanup_short: RefCell::new(Box::new(|_| None)),
            no_spare: RefCell::new(Box::new(|_| false)),
            short_reports: RefCell::new(Vec::new()),
            cancel_at_look: Cell::new(None),
            other_drives: Cell::new(false),
            slow_clean_up: Cell::new(None),
        }
    }

    fn start_clip(&self, tick: i64) {
        self.state
            .borrow_mut()
            .clip_started(&self.blocks, Some(tick), true);
    }

    /// The watch ended: a newer hold may start right away, as a clip's
    /// `START_RECORD` does once no watcher runs.
    fn watch_ended(&self) {
        if let Some(next) = self.hold_after_end.get() {
            self.state.borrow_mut().start_watch(next);
        }
    }

    fn idle(self) -> Self {
        self.renders_pending.set(false);
        self
    }

    /// Clean-up refuses the clip to spare on every look.
    fn refuse_spare(&self) {
        *self.no_spare.borrow_mut() = Box::new(|_| true);
    }

    fn statuses(events: &[Event]) -> usize {
        events
            .iter()
            .filter(|e| matches!(e, Event::Status { .. }))
            .count()
    }

    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }

    /// Runs a watch begun for the block the state waits on, its boundary
    /// already said by the hold's first line.
    fn run(&self) -> Vec<Event> {
        let next = self.state.borrow().watching.expect("a hold to watch");
        self.run_from(WatchStart {
            next,
            announced: true,
            waiting_on: None,
            drive_gone: false,
        })
    }

    fn run_from(&self, start: WatchStart) -> Vec<Event> {
        run_watch(self, start);
        self.events.borrow().clone()
    }
}

impl WatchEnv for Fake {
    fn now(&self) -> Instant {
        self.clock.get()
    }
    fn pause(&self) {
        self.clock.set(self.clock.get() + Duration::from_secs(1));
    }
    fn is_over(&self) -> bool {
        self.cancelled.get()
    }
    fn watching(&self) -> Option<usize> {
        self.state.borrow().watching
    }
    fn take_slipped(&self) -> Vec<usize> {
        self.state.borrow_mut().take_slipped()
    }
    fn send_moved(
        &self,
        from: usize,
        slipped: &[usize],
        next: usize,
        last: Option<&Check>,
        drive_gone: bool,
    ) {
        self.moves
            .borrow_mut()
            .push((from, slipped.to_vec(), last.cloned()));
        self.moved_gone.borrow_mut().push(drive_gone);
        self.push(Event::Moved(next));
    }
    fn send_boundary(&self, next: usize, _check: &Check) {
        self.push(Event::Boundary(next));
    }
    fn send_boundary_drive_gone(&self, next: usize) {
        self.push(Event::BoundaryDriveGone(next));
    }
    fn send_drive_back(&self, next: usize) {
        self.push(Event::DriveBack(next));
    }
    fn send_drive_gone_status(&self, next: usize, held: bool, stops_in: Option<Duration>) {
        self.push(Event::DriveGone {
            next,
            held,
            stops_in,
        });
    }
    fn forget_free_space(&self) {
        self.push(Event::Forgot);
    }
    fn look(&self, next: usize) -> Look {
        let n = self.looks.get();
        self.looks.set(n + 1);
        // Cancels the batch at the limit; a watcher that looks on past it
        // ignores the cancel, and fails here rather than running for ever.
        assert!(
            n <= MAX_LOOKS + 1,
            "the watcher kept looking after the batch was cancelled"
        );
        if n >= MAX_LOOKS {
            self.cancelled.set(true);
        }
        let scene = (self.scene)(next, n);
        scene
            .clip_starts
            .into_iter()
            .chain(scene.also_starts)
            .for_each(|tick| self.start_clip(tick));
        self.start_at_release.set(scene.starts_before_release);
        if let Some(renders) = scene.renders {
            self.renders_pending.set(renders);
        }
        scene.look
    }
    fn make_room(&self, next: usize, _check: &Check, said: Option<Shortfall>) -> Asked {
        self.push(Event::MadeRoom(next));
        let look = self.looks.get().saturating_sub(1);
        if let Some((at, takes)) = self.slow_clean_up.get()
            && at == look
        {
            self.clock.set(self.clock.get() + takes);
        }
        if self.cancel_at_look.get() == Some(look) {
            self.cancelled.set(true);
        }
        match (self.cleanup_short.borrow())(look) {
            Some(fall) => {
                self.short_reports
                    .borrow_mut()
                    .push(fall.worth_saying_after(said.as_ref()));
                Asked::Short(fall)
            }
            None if (self.no_spare.borrow())(look) => Asked::NoSpare,
            None => Asked::Other,
        }
    }
    fn release(&self, next: usize) -> bool {
        if let Some(tick) = self.start_at_release.take() {
            self.start_clip(tick);
        }
        let ended = self.state.borrow_mut().end_watch(next);
        self.push(if ended {
            Event::Released(next)
        } else {
            Event::ReleaseRefused(next)
        });
        if ended {
            self.watch_ended();
        }
        ended
    }
    fn has_pending_renders(&self) -> bool {
        self.renders_pending.get()
    }
    fn send_going_on(&self, next: usize, free_bytes: u64, waited: Duration) {
        self.push(Event::GoingOn {
            next,
            free: free_bytes,
            waited,
        });
    }
    fn send_going_on_without_spare(&self, next: usize, free_bytes: u64, waited: Duration) {
        self.push(Event::GoingOnWithoutSpare {
            next,
            free: free_bytes,
            waited,
        });
    }
    fn send_released_unmeasured(&self, next: usize, waited: Duration) {
        self.push(Event::ReleasedUnmeasured(next, waited));
    }
    fn send_drive_changed(&self, _next: usize, check: &Check) {
        let volume = check.waiting_on.as_ref().map(|d| d.volume.clone());
        self.push(Event::DriveChanged(volume));
    }
    fn try_other_drives(&self, _next: usize) -> bool {
        let first = self.other_drives.take();
        if first {
            self.push(Event::TriedOtherDrives);
        }
        first
    }
    fn stop_batch(&self, next: usize, _check: &Check, why: Stuck) {
        self.push(Event::Stopped(next, why));
        self.cancelled.set(true);
    }
    fn stop_batch_drive_gone(&self, next: usize) {
        self.push(Event::StoppedDriveGone(next));
        self.cancelled.set(true);
    }
    fn send_status(&self, state: HoldState, short_bytes: u64, eta_secs: Option<f64>) {
        self.push(Event::Status {
            state,
            short: short_bytes,
            eta: eta_secs,
        });
    }
    fn end_unreleased(&self) {
        self.state.borrow_mut().watching = None;
        self.push(Event::EndUnreleased);
        self.watch_ended();
    }
    fn send_cleared(&self) {
        if self.state.borrow().hold_line_is_stale() {
            self.push(Event::Cleared);
        }
    }
}

/// A look whose hold resumes at the clip's own room: no extra clip's worth
/// is waited for.
fn check(decision: RoomDecision, needed_bytes: u64, free_bytes: u64) -> Check {
    Check {
        decision,
        resume_bytes: needed_bytes,
        needed_bytes,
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

fn fits() -> Look {
    Look {
        held: true,
        settling: false,
        check: Some(check(RoomDecision::Continue, 20 * GB, 30 * GB)),
        drive_gone: false,
        moved: false,
    }
}

fn short_with_free(free_bytes: u64) -> Look {
    Look {
        held: true,
        settling: false,
        check: Some(check(
            RoomDecision::Hold {
                short_bytes: 20 * GB - free_bytes.min(20 * GB),
                reclaimable_bytes: 10 * GB,
            },
            20 * GB,
            free_bytes,
        )),
        drive_gone: false,
        moved: false,
    }
}

fn short_by_4_gb() -> Look {
    short_with_free(16 * GB)
}

fn cannot_fit_with_free(free_bytes: u64) -> Look {
    Look {
        check: Some(check(
            RoomDecision::CannotFit {
                short_bytes: 4 * GB,
            },
            20 * GB,
            free_bytes,
        )),
        ..short_by_4_gb()
    }
}

fn cannot_fit() -> Look {
    cannot_fit_with_free(16 * GB)
}

/// No clip is left after the one recording: nothing to hold for.
fn nothing_left() -> Look {
    Look {
        held: true,
        settling: false,
        check: None,
        drive_gone: false,
        moved: false,
    }
}

/// The clip's drive can't be read, and no other capture drive takes it
/// (#2014).
fn drive_gone(held: bool) -> Look {
    Look {
        held,
        settling: false,
        check: None,
        drive_gone: true,
        moved: false,
    }
}

fn scene(look: Look) -> Scene {
    Scene {
        look,
        clip_starts: None,
        also_starts: None,
        starts_before_release: None,
        renders: None,
    }
}

fn held_short(short: u64) -> Event {
    Event::Status {
        state: HoldState::Held,
        short,
        eta: None,
    }
}

#[test]
fn a_hold_that_has_room_lets_the_batch_go() {
    let fake = Fake::new(|_, _| scene(fits()));
    assert_eq!(
        fake.run(),
        vec![
            Event::Released(1),
            Event::GoingOn {
                next: 1,
                free: 30 * GB,
                waited: Duration::ZERO
            },
            Event::Cleared
        ]
    );
    assert_eq!(fake.state.borrow().watching, None);
}

#[test]
fn a_hold_short_of_room_makes_room_and_waits_until_renders_free_it() {
    let fake = Fake::new(|_, n| scene(if n < 2 { short_by_4_gb() } else { fits() }));
    assert_eq!(
        fake.run(),
        vec![
            Event::MadeRoom(1),
            held_short(4 * GB),
            // Nothing changed a second later: clean-up isn't asked again.
            held_short(4 * GB),
            Event::Released(1),
            // What was free when it went on, and how long it held.
            Event::GoingOn {
                next: 1,
                free: 30 * GB,
                waited: Duration::from_secs(2)
            },
            Event::Cleared,
        ]
    );
}

/// The status line says about how long the hold lasts, from how fast
/// renders are freeing the drive: 1 GB a second here.
#[test]
fn a_hold_whose_drive_is_freeing_says_how_long_it_has_left() {
    let fake = Fake::new(|_, n| {
        scene(if n < 3 {
            short_with_free((10 + n as u64) * GB)
        } else {
            fits()
        })
    });
    let etas: Vec<Option<f64>> = fake
        .run()
        .iter()
        .filter_map(|e| match e {
            Event::Status { eta, .. } => Some(*eta),
            _ => None,
        })
        .collect();
    assert_eq!(etas, vec![None, Some(9.0), Some(8.0)]);
}

/// #1497: the block the hold waited for starts recording just before the
/// release, so the release is refused and the watch goes on before the
/// clip after it, where the hold now lands.
#[test]
fn a_release_refused_by_a_clip_starting_moves_the_watch_to_the_next_boundary() {
    let fake = Fake::new(|next, _| Scene {
        starts_before_release: (next == 1).then_some(300),
        ..scene(fits())
    });
    assert_eq!(
        fake.run(),
        vec![
            Event::ReleaseRefused(1),
            Event::Moved(2),
            Event::Boundary(2),
            Event::Released(2),
            Event::GoingOn {
                next: 2,
                free: 30 * GB,
                waited: Duration::ZERO
            },
            Event::Cleared,
        ]
    );
    assert_eq!(fake.state.borrow().recording, Some(1));
}

/// No clip left to hold for: no "going on" line claims room was found, and
/// the end of the hold is still logged (#1613).
#[test]
fn a_look_with_no_clip_left_lets_the_batch_go() {
    let fake = Fake::new(|_, n| {
        scene(if n < 2 {
            short_by_4_gb()
        } else {
            nothing_left()
        })
    });
    let events = fake.run();
    assert_eq!(
        events[events.len() - 3..],
        [
            Event::Released(1),
            Event::ReleasedUnmeasured(1, Duration::from_secs(2)),
            Event::Cleared
        ]
    );
}

/// #2014: a clip whose drive is gone, with no other drive to take it, is
/// never let go to record into nothing: the hold lasts until the drive can
/// be read again, and then goes on as any other.
#[test]
fn a_hold_for_a_gone_drive_lasts_until_it_can_be_read_again() {
    let fake = Fake::new(|_, n| scene(if n < 3 { drive_gone(true) } else { fits() }));
    let events = fake.run();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::ReleasedUnmeasured(..))),
        "{events:?}"
    );
    let gone = |left| Event::DriveGone {
        next: 1,
        held: true,
        stops_in: Some(Duration::from_secs(left)),
    };
    assert_eq!(
        events,
        vec![
            gone(60),
            gone(59),
            gone(58),
            Event::DriveBack(1),
            Event::Released(1),
            Event::GoingOn {
                next: 1,
                free: 30 * GB,
                waited: Duration::from_secs(3)
            },
            Event::Cleared,
        ]
    );
}

/// The events but the drive-gone statuses sent at every look.
fn without_drive_statuses(events: Vec<Event>) -> Vec<Event> {
    events
        .into_iter()
        .filter(|e| !matches!(e, Event::DriveGone { .. }))
        .collect()
}

/// #2014: a drive that stays gone stops the batch a minute after the game
/// holds, naming the drive, rather than holding for ever.
#[test]
fn a_drive_gone_for_a_minute_with_the_game_held_stops_the_batch() {
    let fake = Fake::new(|_, _| scene(drive_gone(true)));
    let events = without_drive_statuses(fake.run());
    assert_eq!(
        events,
        vec![
            Event::StoppedDriveGone(1),
            Event::EndUnreleased,
            Event::Cleared
        ]
    );
    assert_eq!(fake.looks.get(), 61, "the first look plus a minute of them");
}

/// #2014: the minute counts only once the game holds: while the clip before
/// still records, stopping would cut it.
#[test]
fn a_drive_gone_before_the_game_holds_starts_no_minute() {
    let fake = Fake::new(|_, n| scene(drive_gone(n >= 100)));
    let events = without_drive_statuses(fake.run());
    assert_eq!(
        events,
        vec![
            Event::StoppedDriveGone(1),
            Event::EndUnreleased,
            Event::Cleared
        ]
    );
    assert_eq!(fake.looks.get(), 161);
}

/// #2014: nor while the clip before's take still settles, with the game
/// held: stopping then leaves that take unhanded, so no minute and no
/// countdown until it has settled.
#[test]
fn a_drive_gone_while_a_take_settles_starts_no_minute() {
    let fake = Fake::new(|_, n| {
        scene(Look {
            settling: n < 100,
            ..drive_gone(true)
        })
    });
    let events = fake.run();
    let early: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::DriveGone { held, stops_in, .. } => Some((*held, *stops_in)),
            _ => None,
        })
        .take(100)
        .collect();
    assert_eq!(early, vec![(true, None); 100]);
    assert!(events.contains(&Event::StoppedDriveGone(1)), "{events:?}");
    assert_eq!(fake.looks.get(), 161);
}

/// #2014: the app is told at every look that the clip's drive is gone, and
/// once the game holds, how long the batch waits for it before it stops.
#[test]
fn a_drive_gone_status_counts_down_only_once_the_game_holds() {
    let fake = Fake::new(|_, n| scene(if n < 4 { drive_gone(n >= 2) } else { fits() }));
    let statuses: Vec<_> = fake
        .run()
        .into_iter()
        .filter_map(|e| match e {
            Event::DriveGone { held, stops_in, .. } => Some((held, stops_in)),
            _ => None,
        })
        .collect();
    let secs = |s| Some(Duration::from_secs(s));
    assert_eq!(
        statuses,
        [
            (false, None),
            (false, None),
            (true, secs(60)),
            (true, secs(59))
        ]
    );
}

/// #2014: a drive plugged back in reads as there with its free space
/// unknown until the disk list is read again: the watch drops the cache
/// and looks once more, and goes on with the room measured.
#[test]
fn a_drive_back_with_its_free_space_unknown_is_looked_at_again() {
    let fake = Fake::new(|_, n| {
        scene(match n {
            0 => drive_gone(true),
            1 => nothing_left(),
            _ => fits(),
        })
    });
    assert_eq!(
        without_drive_statuses(fake.run()),
        vec![
            Event::DriveBack(1),
            Event::Forgot,
            Event::Released(1),
            Event::GoingOn {
                next: 1,
                free: 30 * GB,
                waited: Duration::from_secs(1)
            },
            Event::Cleared,
        ]
    );
    assert_eq!(fake.looks.get(), 3);
}

/// #2014: still unknown on the second look (a share Windows lists no
/// volume for): the batch goes on unheld, since no hold is raised on a
/// guess (#1613).
#[test]
fn a_drive_back_still_unmeasured_is_let_go() {
    let fake = Fake::new(|_, n| {
        scene(if n == 0 {
            drive_gone(true)
        } else {
            nothing_left()
        })
    });
    assert_eq!(
        without_drive_statuses(fake.run()),
        vec![
            Event::DriveBack(1),
            Event::Forgot,
            Event::Released(1),
            Event::ReleasedUnmeasured(1, Duration::from_secs(1)),
            Event::Cleared,
        ]
    );
}

/// #2014: a hold that landed past its check's boundary on a clip whose
/// drive is gone says so on its first look, not a room figure.
#[test]
fn a_hold_that_landed_on_a_gone_drive_says_so_first() {
    let fake = Fake::new(|_, n| scene(if n == 0 { drive_gone(true) } else { fits() }));
    let events = fake.run_from(WatchStart {
        next: 1,
        announced: false,
        waiting_on: None,
        drive_gone: false,
    });
    assert_eq!(events[0], Event::BoundaryDriveGone(1));
    assert!(!events.contains(&Event::Boundary(1)), "{events:?}");
}

/// #2014: a clip that starts while its hold waits for its gone drive is
/// moved past with the drive-gone lines, not room ones.
#[test]
fn a_move_from_a_gone_drive_says_so() {
    let fake = Fake::new(|next, n| Scene {
        clip_starts: (next == 1 && n == 0).then_some(300),
        ..scene(if next == 1 { drive_gone(true) } else { fits() })
    });
    let events = fake.run_from(WatchStart {
        next: 1,
        announced: true,
        waiting_on: None,
        drive_gone: true,
    });
    assert_eq!(events[0], Event::Moved(2), "{events:?}");
    assert_eq!(*fake.moved_gone.borrow(), vec![true]);
}

/// #2014: a look that sent the clip to another drive says nothing about
/// its gone drive: it is never said to be back.
#[test]
fn a_look_that_moved_the_clip_does_not_say_its_drive_is_back() {
    let moved = || Look {
        moved: true,
        ..fits()
    };
    let fake = Fake::new(move |_, n| scene(if n == 0 { drive_gone(true) } else { moved() }));
    let events = fake.run();
    assert!(!events.contains(&Event::DriveBack(1)), "{events:?}");
    assert!(events.contains(&Event::Released(1)), "{events:?}");
}

/// #2014: looks for another drive the hold waits for say nothing about the
/// clip's gone drive; the first later look at its own drive says it is back.
#[test]
fn a_look_for_another_drive_does_not_say_the_clips_drive_is_back() {
    let fake = Fake::new(|_, n| {
        scene(match n {
            0 => drive_gone(true),
            1..=3 => on_e(short_by_4_gb()),
            _ => fits(),
        })
    });
    let events = fake.run();
    let back: Vec<_> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| **e == Event::DriveBack(1))
        .map(|(i, _)| i)
        .collect();
    let to_own = events
        .iter()
        .position(|e| *e == Event::DriveChanged(None))
        .expect("the hold goes back to the clip's own drive");
    assert_eq!(
        back,
        [to_own - 1],
        "only once its own drive is looked at: {events:?}"
    );
}

/// #2014: a drive that drops again between two looks
/// that found it there with its free space unknown gets its second look
/// again, rather than being let go unmeasured.
#[test]
fn a_drive_that_flaps_while_it_mounts_is_looked_at_again_each_time() {
    let fake = Fake::new(|_, n| {
        scene(match n {
            0 | 2 => drive_gone(true),
            1 | 3 => nothing_left(),
            _ => fits(),
        })
    });
    let events = without_drive_statuses(fake.run());
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::ReleasedUnmeasured(..))),
        "{events:?}"
    );
    assert_eq!(events.iter().filter(|e| **e == Event::Forgot).count(), 2);
    assert!(
        events.iter().any(|e| matches!(e, Event::GoingOn { .. })),
        "{events:?}"
    );
    // A drive that goes again after it was said back is said gone again.
    let said: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, Event::DriveBack(_) | Event::BoundaryDriveGone(_)))
        .collect();
    assert_eq!(
        said,
        [
            &Event::DriveBack(1),
            &Event::BoundaryDriveGone(1),
            &Event::DriveBack(1)
        ],
        "{events:?}"
    );
}

/// #2014: "can't fit" must last for every look of its run; looks that find
/// the drive gone end the run, so the first look back starts it over instead
/// of stopping the batch at once.
#[test]
fn a_gone_drive_starts_the_cannot_fit_count_over() {
    let fake = Fake::new(|_, n| {
        scene(match n {
            0 => cannot_fit(),
            1..=25 => drive_gone(true),
            26 => cannot_fit(),
            _ => fits(),
        })
    });
    let events = fake.run();
    assert!(
        !events.iter().any(|e| matches!(e, Event::Stopped(..))),
        "{events:?}"
    );
    assert!(events.contains(&Event::Released(1)), "{events:?}");
}

/// #2014: the idle stop likewise: a minute idle counted across 59 gone looks
/// does not stop the batch.
#[test]
fn a_gone_drive_starts_the_idle_count_over() {
    let fake = Fake::new(|_, n| {
        scene(match n {
            0 | 60 => short_by_4_gb(),
            1..=59 => drive_gone(true),
            _ => fits(),
        })
    })
    .idle();
    let events = fake.run();
    assert!(
        !events.iter().any(|e| matches!(e, Event::Stopped(..))),
        "{events:?}"
    );
    assert!(events.contains(&Event::Released(1)), "{events:?}");
}

/// #2014 with #1697: clean-up's refusal of the clip to spare from before the
/// drive went is not one of two in a row with the one after it is back, so
/// the hold asks again and goes on a look later.
#[test]
fn a_gone_drive_starts_the_refused_spare_over() {
    let fake = Fake::new(|_, n| {
        scene(match n {
            1..=5 => drive_gone(true),
            _ => waiting_for_extra(20 * GB),
        })
    })
    .idle();
    fake.refuse_spare();
    let events = fake.run();
    assert_eq!(made_room(&events), 3, "looks 0, 6 and 7: {events:?}");
    assert!(
        events.contains(&going_on_without_spare(Duration::from_secs(7))),
        "{events:?}"
    );
}

/// #2014 with #1697: a drive that stays gone stops the batch a minute after
/// the game holds, whatever clean-up answered before it went.
#[test]
fn a_refused_spare_then_a_gone_drive_still_stops_after_its_minute() {
    let fake = Fake::new(|_, n| {
        scene(if n == 0 {
            waiting_for_extra(20 * GB)
        } else {
            drive_gone(true)
        })
    })
    .idle();
    fake.refuse_spare();
    let events = fake.run();
    assert!(!events.contains(&Event::Released(1)), "{events:?}");
    assert_eq!(made_room(&events), 1, "{events:?}");
    let gone = events
        .iter()
        .filter(|e| matches!(e, Event::DriveGone { .. }))
        .count();
    assert_eq!(gone as u64, DRIVE_GONE_LIMIT.as_secs(), "{events:?}");
    assert!(events.contains(&Event::StoppedDriveGone(1)), "{events:?}");
}

#[test]
fn a_look_that_cannot_measure_while_a_clip_starts_moves_the_watch_on() {
    let fake = Fake::new(|next, _| Scene {
        starts_before_release: (next == 1).then_some(300),
        ..scene(if next == 1 { nothing_left() } else { fits() })
    });
    assert_eq!(
        fake.run(),
        vec![
            // The first unmeasured look is looked at again, cache dropped.
            Event::Forgot,
            Event::ReleaseRefused(1),
            Event::Moved(2),
            Event::Boundary(2),
            Event::Released(2),
            Event::GoingOn {
                next: 2,
                free: 30 * GB,
                waited: Duration::ZERO
            },
            Event::Cleared,
        ]
    );
}

/// #1613: a clip that starts while the hold waits for its room records
/// without it; the move hands on the last look at its boundary, for the log.
#[test]
fn a_clip_that_starts_short_of_room_hands_its_shortfall_to_the_move() {
    let fake = Fake::new(|next, n| Scene {
        clip_starts: (next == 1 && n == 2).then_some(300),
        ..scene(if next == 1 { short_by_4_gb() } else { fits() })
    });
    let events = fake.run();
    assert!(events.contains(&Event::Moved(2)));
    assert_eq!(
        *fake.moves.borrow(),
        vec![(1, vec![1], short_by_4_gb().check)]
    );
    assert_eq!(*fake.moved_gone.borrow(), vec![false], "a room move");
}

/// #1613: a look taken as the clip it waits for starts can count that clip
/// twice (once as recording, once as the next): it makes no room and is not
/// what the clip started with; the look before it is.
#[test]
fn a_look_overtaken_by_a_clip_starting_is_dropped() {
    let fake = Fake::new(|next, n| match (next, n) {
        (1, 0) => scene(short_by_4_gb()),
        (1, _) => Scene {
            clip_starts: Some(300),
            // The doubled figure: 8 GB short.
            ..scene(short_with_free(12 * GB))
        },
        _ => scene(fits()),
    });
    let events = fake.run();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::MadeRoom(_)))
            .count(),
        1
    );
    assert_eq!(
        *fake.moves.borrow(),
        vec![(1, vec![1], short_by_4_gb().check)]
    );
}

/// #1613: two clips that start between two looks each get their line: the
/// move names both, the one the hold looked at first.
#[test]
fn two_clips_starting_in_one_look_are_both_named() {
    let fake = Fake::new(|next, n| match (next, n) {
        (1, 0) => scene(short_by_4_gb()),
        (1, _) => Scene {
            clip_starts: Some(300),
            also_starts: Some(500),
            ..scene(short_by_4_gb())
        },
        _ => scene(nothing_left()),
    });
    fake.run();
    assert_eq!(
        *fake.moves.borrow(),
        vec![(1, vec![1, 2], short_by_4_gb().check)]
    );
}

/// #1613: a watch that ends as a newer hold starts leaves the newer hold's
/// "holding" line up; with no newer hold, the line is cleared.
#[test]
fn a_finished_watch_never_clears_a_newer_holds_line() {
    let fake = Fake::new(|_, _| scene(fits()));
    fake.hold_after_end.set(Some(2));
    let events = fake.run();
    assert_eq!(
        events.last(),
        Some(&Event::GoingOn {
            next: 1,
            free: 30 * GB,
            waited: Duration::ZERO
        })
    );
    assert!(!events.contains(&Event::Cleared));

    let stopped = Fake::new(|_, _| scene(cannot_fit()));
    stopped.hold_after_end.set(Some(2));
    assert!(!stopped.run().contains(&Event::Cleared));
}

/// A move before any look could measure the drive has no shortfall to say.
#[test]
fn a_move_with_nothing_measured_hands_no_shortfall() {
    let fake = Fake::new(|next, _| Scene {
        clip_starts: (next == 1).then_some(300),
        ..scene(if next == 1 { nothing_left() } else { fits() })
    });
    fake.run();
    assert_eq!(*fake.moves.borrow(), vec![(1, vec![1], None)]);
}

/// Each move hands on the look at the boundary it leaves: a second move
/// with nothing measured at its block hands on nothing, not the first
/// block's look.
#[test]
fn a_second_move_hands_on_only_its_own_boundary_look() {
    let fake = Fake::new(|next, n| match next {
        1 => Scene {
            clip_starts: (n == 2).then_some(300),
            ..scene(short_by_4_gb())
        },
        2 => Scene {
            clip_starts: Some(500),
            ..scene(nothing_left())
        },
        _ => scene(nothing_left()),
    });
    fake.run();
    assert_eq!(
        *fake.moves.borrow(),
        vec![(1, vec![1], short_by_4_gb().check), (2, vec![2], None)]
    );
}

/// #1613: after a move, the log says once what the new boundary needs; the
/// first hold's is said when it starts, so it isn't said again.
#[test]
fn a_moved_watch_says_once_what_the_new_boundary_needs() {
    let fake = Fake::new(|next, n| Scene {
        clip_starts: (next == 1 && n == 2).then_some(300),
        ..scene(if n < 6 { short_by_4_gb() } else { fits() })
    });
    let events = fake.run();
    let said: Vec<&Event> = events
        .iter()
        .filter(|e| matches!(e, Event::Boundary(_)))
        .collect();
    assert_eq!(said, vec![&Event::Boundary(2)]);
}

/// What a moved watch measured for the last block doesn't count for the
/// new one: its "can't fit" run starts over.
#[test]
fn a_moved_watch_starts_its_cannot_fit_run_over() {
    let fake = Fake::new(|next, n| Scene {
        clip_starts: (next == 1 && n == 15).then_some(300),
        ..scene(cannot_fit())
    });
    let events = fake.run();
    let moved_at = events.iter().position(|e| *e == Event::Moved(2));
    let stopped_at = events.iter().position(|e| matches!(e, Event::Stopped(..)));
    assert!(moved_at.is_some());
    assert_eq!(
        events[stopped_at.expect("stops")],
        Event::Stopped(
            2,
            Stuck::CannotFit {
                short_bytes: 4 * GB
            }
        )
    );
    // 15 looks before the move, then a full debounce after it.
    assert!(fake.looks.get() > 15 + 20);
}

#[test]
fn a_hold_that_cannot_fit_stops_the_batch_once_it_has_lasted() {
    let fake = Fake::new(|_, _| scene(cannot_fit()));
    let events = fake.run();
    assert_eq!(
        events[events.len() - 3..],
        [
            Event::Stopped(
                1,
                Stuck::CannotFit {
                    short_bytes: 4 * GB
                }
            ),
            Event::EndUnreleased,
            Event::Cleared,
        ]
    );
    // Not on the first "can't fit": it must last `STOP_DEBOUNCE`.
    assert_eq!(
        Fake::statuses(&events) as u64,
        native::hlcr::capture_room::STOP_DEBOUNCE.as_secs()
    );
}

/// A drive whose free space keeps rising is being freed: "can't fit" starts
/// its 20 s over at each rise, and only runs out once the rise stops.
#[test]
fn a_drive_that_keeps_freeing_restarts_the_cannot_fit_wait() {
    // Still short at its most free: the clip needs 50 GB, and the resume
    // figure follows it (a look with the room would go on).
    let fake = Fake::new(|_, n| {
        let mut look = cannot_fit_with_free((16 + n.min(30) as u64) * GB);
        if let Some(check) = look.check.as_mut() {
            check.needed_bytes = 50 * GB;
            check.resume_bytes = 50 * GB;
        }
        scene(look)
    });
    let events = fake.run();
    assert!(matches!(
        events[events.len() - 3],
        Event::Stopped(1, Stuck::CannotFit { .. })
    ));
    // Rising until look 30, then a full debounce from there.
    assert_eq!(
        Fake::statuses(&events) as u64,
        30 + native::hlcr::capture_room::STOP_DEBOUNCE.as_secs()
    );
}

#[test]
fn a_hold_with_nothing_rendering_stops_the_batch_after_the_idle_limit() {
    let fake = Fake::new(|_, _| scene(short_by_4_gb())).idle();
    let events = fake.run();
    assert_eq!(
        events[events.len() - 3],
        Event::Stopped(
            1,
            Stuck::Idle {
                short_bytes: 4 * GB
            }
        )
    );
    assert_eq!(Fake::statuses(&events) as u64, IDLE_HOLD_LIMIT.as_secs());
}

/// The stop's minute starts once the batch may stop: nothing rendering while
/// the clip before records, or while its take settles, doesn't count, as the
/// render waited for can't be queued yet (#1489).
#[test]
fn the_idle_stop_counts_only_looks_on_which_the_batch_may_stop() {
    let fake = Fake::new(|_, n| {
        scene(Look {
            held: n >= 80,
            settling: (80..85).contains(&n),
            ..short_by_4_gb()
        })
    })
    .idle();
    let events = fake.run();
    assert!(matches!(
        events[events.len() - 3],
        Event::Stopped(1, Stuck::Idle { .. })
    ));
    assert_eq!(
        Fake::statuses(&events) as u64,
        85 + IDLE_HOLD_LIMIT.as_secs()
    );
}

/// A take still being deleted after the last render (thousands of files) is
/// room coming: the stop's minute starts over while free space rises.
#[test]
fn a_drive_still_freeing_restarts_the_idle_stop() {
    let fake = Fake::new(|_, n| {
        let mut look = short_with_free((16 + n.min(90) as u64) * GB);
        if let Some(check) = look.check.as_mut() {
            check.needed_bytes = 200 * GB;
            check.resume_bytes = 200 * GB;
        }
        scene(look)
    })
    .idle();
    let events = fake.run();
    assert!(matches!(
        events[events.len() - 3],
        Event::Stopped(1, Stuck::Idle { .. })
    ));
    assert_eq!(
        Fake::statuses(&events) as u64,
        90 + IDLE_HOLD_LIMIT.as_secs()
    );
}

/// Clean-up takes longer than either stop waits, and makes the room: the
/// look before it is never what stops the batch; the next one goes on.
#[test]
fn a_slow_clean_up_that_makes_room_never_stops_the_batch() {
    for look in [short_by_4_gb as fn() -> Look, cannot_fit] {
        let fake = Fake::new(move |_, n| scene(if n <= 10 { look() } else { fits() })).idle();
        fake.slow_clean_up.set(Some((10, Duration::from_secs(90))));
        let events = fake.run();
        assert!(events.contains(&Event::Released(1)), "{events:?}");
        assert!(!events.iter().any(|e| matches!(e, Event::Stopped(..))));
    }
}

/// A render that comes back (a retry queued) restarts the idle clock: the
/// hold gives up only after a full minute with nothing rendering again.
#[test]
fn a_render_coming_back_restarts_the_idle_limit() {
    let fake = Fake::new(|_, n| Scene {
        renders: Some(n == 40),
        ..scene(short_by_4_gb())
    })
    .idle();
    let events = fake.run();
    assert!(matches!(
        events[events.len() - 3],
        Event::Stopped(1, Stuck::Idle { .. })
    ));
    // Idle from look 41 on, so it gives up at look 41 + 60.
    assert_eq!(
        Fake::statuses(&events) as u64,
        41 + IDLE_HOLD_LIMIT.as_secs()
    );
}

/// A take still settling has an unlearned size: no hold gives up while one
/// is, however long "can't fit" lasts.
#[test]
fn a_hold_never_gives_up_while_a_take_is_settling() {
    let fake = Fake::new(|_, _| {
        scene(Look {
            settling: true,
            ..cannot_fit()
        })
    })
    .idle();
    let events = fake.run();
    assert!(!events.iter().any(|e| matches!(e, Event::Stopped(..))));
    assert_eq!(
        events[events.len() - 2..],
        [Event::EndUnreleased, Event::Cleared]
    );
}

/// Until the game says it holds, the clip before is still recording: the
/// hold can't give up yet, and the status says "holding", not "held".
#[test]
fn a_hold_the_game_has_not_reached_never_gives_up() {
    let fake = Fake::new(|_, _| {
        scene(Look {
            held: false,
            ..cannot_fit()
        })
    })
    .idle();
    let events = fake.run();
    assert!(!events.iter().any(|e| matches!(e, Event::Stopped(..))));
    assert!(events.contains(&Event::Status {
        state: HoldState::Holding,
        short: 4 * GB,
        eta: None,
    }));
}

#[test]
fn a_cancelled_batch_ends_the_watch_with_the_hold_on() {
    let fake = Fake::new(|_, _| scene(fits()));
    fake.cancelled.set(true);
    assert_eq!(fake.run(), vec![Event::EndUnreleased, Event::Cleared]);
    assert_eq!(fake.state.borrow().watching, None);
}

#[test]
fn a_hold_state_has_the_name_the_frontend_words_it_by() {
    assert_eq!(HoldState::of(false), HoldState::Holding);
    assert_eq!(HoldState::of(true), HoldState::Held);
    assert_eq!(HoldState::Holding.wire_name(), "holding");
    assert_eq!(HoldState::Held.wire_name(), "held");
}

/// #1614: the room check begins the hold for block 1 and lets go of the
/// lock; block 1's clip starts before the watcher's first look and moves
/// the watch to block 2. The watcher, begun for block 1, reports that move
/// with its lines instead of starting on block 2 as if nothing slipped.
#[test]
fn a_clip_starting_before_the_first_look_moves_the_watch_with_its_lines() {
    let fake = Fake::new(|_, _| scene(fits()));
    fake.start_clip(300);
    assert_eq!(fake.state.borrow().watching, Some(2));
    let events = fake.run_from(WatchStart {
        next: 1,
        announced: true,
        waiting_on: None,
        drive_gone: false,
    });
    assert_eq!(events[0], Event::Moved(2));
    assert_eq!(*fake.moves.borrow(), vec![(1, vec![1], None)]);
    assert_eq!(events[1], Event::Boundary(2));
}

/// #1614: a hold that landed past the boundary its check measured (clips
/// slipped while it walked) says what its own boundary needs on the first
/// look.
#[test]
fn a_hold_that_landed_further_on_says_its_boundary_on_the_first_look() {
    let fake = Fake::new(|_, _| scene(fits()));
    let events = fake.run_from(WatchStart {
        next: 1,
        announced: false,
        waiting_on: None,
        drive_gone: false,
    });
    assert_eq!(events[0], Event::Boundary(1));
}

/// A hold whose first line said its boundary doesn't say it again.
#[test]
fn a_hold_begun_where_it_was_measured_says_no_boundary_line() {
    let fake = Fake::new(|_, _| scene(fits()));
    let events = fake.run();
    assert!(!events.contains(&Event::Boundary(1)));
}

/// The clip's own room is there (20 GB) but the hold waits for one more
/// clip's worth that kept takes can still free (#1684).
fn waiting_for_extra(free_bytes: u64) -> Look {
    let mut check = check(RoomDecision::Continue, 20 * GB, free_bytes);
    check.resume_bytes = 21 * GB;
    Look {
        held: true,
        settling: false,
        check: Some(check),
        drive_gone: false,
        moved: false,
    }
}

/// #1684: with the clip's room there and the extra clip's worth missing,
/// clean-up is still asked for room, and the hold goes on once that frees it
/// (here, on the third look).
#[test]
fn a_hold_with_its_clips_room_still_asks_cleanup_for_the_extra() {
    let fake = Fake::new(|_, n| {
        scene(if n < 2 {
            waiting_for_extra(20 * GB)
        } else {
            waiting_for_extra(21 * GB)
        })
    })
    .idle();
    assert_eq!(
        fake.run(),
        vec![
            Event::MadeRoom(1),
            held_short(GB),
            held_short(GB),
            Event::Released(1),
            Event::GoingOn {
                next: 1,
                free: 21 * GB,
                waited: Duration::from_secs(2)
            },
            Event::Cleared,
        ]
    );
}

/// #1684: nothing left running and the extra clip's worth never comes: the
/// clip has its room, so the batch goes on after the idle limit instead of
/// stopping as "needs 0.0 GB more".
#[test]
fn an_idle_hold_with_its_clips_room_goes_on_instead_of_stopping() {
    let fake = Fake::new(|_, _| scene(waiting_for_extra(20 * GB))).idle();
    let events = fake.run();
    assert!(
        !events.iter().any(|e| matches!(e, Event::Stopped(..))),
        "{events:?}"
    );
    assert_eq!(
        events[events.len() - 2..],
        [
            Event::GoingOnWithoutSpare {
                next: 1,
                free: 20 * GB,
                waited: IDLE_HOLD_LIMIT
            },
            Event::Cleared
        ]
    );
    assert!(!events.iter().any(|e| matches!(e, Event::GoingOn { .. })));
    assert_eq!(Fake::statuses(&events) as u64, IDLE_HOLD_LIMIT.as_secs());
}

fn going_on_without_spare(waited: Duration) -> Event {
    Event::GoingOnWithoutSpare {
        next: 1,
        free: 20 * GB,
        waited,
    }
}

/// #1697: clean-up won't delete the finished takes the clip to spare counts
/// on and nothing renders, so the hold ends once it said so on two looks in a
/// row, not after a minute.
#[test]
fn a_hold_whose_spare_clean_up_refuses_goes_on_at_the_next_look() {
    let fake = Fake::new(|_, _| scene(waiting_for_extra(20 * GB))).idle();
    fake.refuse_spare();
    assert_eq!(
        fake.run(),
        vec![
            Event::MadeRoom(1),
            held_short(GB),
            Event::MadeRoom(1),
            Event::Released(1),
            going_on_without_spare(Duration::from_secs(1)),
            Event::Cleared,
        ]
    );
}

/// #1697: a take reads finished a moment before clean-up may delete it, so
/// the refusal its finish brings on is asked again, and the hold goes on with
/// the room that delete makes.
#[test]
fn a_refusal_just_as_a_take_finishes_is_asked_again() {
    let fake = Fake::new(|_, n| {
        let mut look = waiting_for_extra(if n < 5 { 20 * GB } else { 21 * GB });
        if let Some(check) = look.check.as_mut() {
            check.finished_takes = usize::from(n >= 3);
        }
        Scene {
            renders: Some(n < 3),
            ..scene(look)
        }
    });
    *fake.no_spare.borrow_mut() = Box::new(|n| n == 3);
    let events = fake.run();
    assert_eq!(made_room(&events), 3, "looks 0, 3 and 4: {events:?}");
    assert!(
        events.contains(&Event::GoingOn {
            next: 1,
            free: 21 * GB,
            waited: Duration::from_secs(5)
        }),
        "{events:?}"
    );
}

/// #1697: another take finishing between the two answers makes the second one
/// about a new take, so it counts as a first.
#[test]
fn a_take_finishing_between_two_refusals_is_asked_about_again() {
    let fake = Fake::new(|_, n| {
        let mut look = waiting_for_extra(20 * GB);
        if let Some(check) = look.check.as_mut() {
            check.finished_takes = n.min(1);
        }
        scene(look)
    })
    .idle();
    fake.refuse_spare();
    let events = fake.run();
    assert!(
        events.contains(&going_on_without_spare(Duration::from_secs(2))),
        "{events:?}"
    );
}

/// #1697: clean-up reads the drive after the look did. A shortfall means the
/// clip's own room is gone by then, so the clip never goes on the look's
/// older figure, nor on a second one.
#[test]
fn a_shortfall_never_lets_a_clip_go_on_an_older_look() {
    let fake = Fake::new(|_, n| {
        scene(if n < 2 {
            waiting_for_extra(20 * GB)
        } else {
            short_by_4_gb()
        })
    })
    .idle();
    *fake.cleanup_short.borrow_mut() = Box::new(|_| Some(shortfall(GB)));
    let events = fake.run();
    assert!(!events.contains(&Event::Released(1)), "{events:?}");
}

/// #1697: room for the clip on the drive the hold waits for is no room on its
/// own, so a refusal there never lets the batch go.
#[test]
fn a_refused_spare_on_another_drive_never_lets_the_batch_go() {
    let fake = Fake::new(|_, _| scene(on_e(waiting_for_extra(20 * GB)))).idle();
    fake.refuse_spare();
    let events = fake.run();
    assert!(!events.contains(&Event::Released(1)), "{events:?}");
}

/// #1697: a render still queued or running may free the clip to spare, so a
/// refusal ends nothing until it is done.
#[test]
fn a_refused_spare_still_waits_for_a_pending_render() {
    let fake = Fake::new(|_, n| {
        let mut look = waiting_for_extra(20 * GB);
        if let Some(check) = look.check.as_mut() {
            check.finished_takes = usize::from(n >= 5);
        }
        Scene {
            renders: Some(n < 5),
            ..scene(look)
        }
    });
    fake.refuse_spare();
    let events = fake.run();
    assert_eq!(Fake::statuses(&events), 6);
    assert!(
        events.contains(&going_on_without_spare(Duration::from_secs(6))),
        "{events:?}"
    );
}

/// #1697: while the clip before records or its take settles, or a take waits
/// for its row in the Render tab, a render that may free the clip to spare
/// isn't in the list yet. The refusal then ends nothing.
#[test]
fn a_refused_spare_still_waits_for_a_render_that_is_not_queued_yet() {
    let not_yet: [fn(&mut Look); 3] = [
        |look| look.held = false,
        |look| look.settling = true,
        |look| {
            if let Some(check) = look.check.as_mut() {
                check.render_awaited = true;
            }
        },
    ];
    for unready in not_yet {
        let fake = Fake::new(move |_, n| {
            let mut look = waiting_for_extra(20 * GB);
            if n < 5 {
                unready(&mut look);
            }
            scene(look)
        })
        .idle();
        fake.refuse_spare();
        let events = fake.run();
        // Asked again `REASK_EVERY` after the first look, and once more.
        assert!(
            events.contains(&going_on_without_spare(
                REASK_EVERY + Duration::from_secs(1)
            )),
            "{events:?}"
        );
    }
}

/// #1697: a clip short of its own room is not let go by a refusal.
#[test]
fn a_refusal_never_lets_a_clip_without_its_own_room_go() {
    let fake = Fake::new(|_, _| scene(short_by_4_gb())).idle();
    fake.refuse_spare();
    let events = fake.run();
    assert!(
        !events.iter().any(|e| matches!(e, Event::Released(_))),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Stopped(1, Stuck::Idle { .. }))),
        "{events:?}"
    );
}

/// What cleanup is asked for is the figure the release waits for, with the
/// clips alone as the fallback; with no extra, the clips alone (#1684).
#[test]
fn cleanup_is_asked_for_the_figure_the_hold_resumes_at() {
    let mut check = check(RoomDecision::Continue, 20 * GB, 18 * GB);
    check.writing_bytes = GB;
    check.next_clip_bytes = 2 * GB;
    assert_eq!(check.cleanup_pieces(), (vec![3 * GB], None));
    check.resume_bytes = 22 * GB;
    assert_eq!(check.resume_extra_bytes(), 2 * GB);
    assert_eq!(check.cleanup_pieces(), (vec![5 * GB], Some(vec![3 * GB])));
    assert!(!check.resume());
    check.free_bytes = 22 * GB;
    assert!(check.resume());
}

fn made_room(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, Event::MadeRoom(_)))
        .count()
}

/// #1684 review: a hold waiting for its clip to spare asks clean-up once
/// while nothing changes, then again when a take newly finishes, when free
/// space moves, and every `REASK_EVERY` anyway.
#[test]
fn clean_up_is_asked_again_only_when_its_answer_can_change() {
    // 30 looks, the same figures throughout: asked at 0, 10 and 20.
    let fake = Fake::new(|_, n| {
        scene(if n < 30 {
            waiting_for_extra(20 * GB)
        } else {
            fits()
        })
    });
    assert_eq!(made_room(&fake.run()), 3);

    // A take finishes at look 3: asked at 0 and 3 (then 13, 23).
    let fake = Fake::new(|_, n| {
        let mut look = waiting_for_extra(20 * GB);
        if let Some(check) = look.check.as_mut() {
            check.finished_takes = usize::from(n >= 3);
        }
        scene(if n < 5 { look } else { fits() })
    });
    assert_eq!(made_room(&fake.run()), 2);

    // Free space moves by a few MB (another program): not asked again; by
    // `FREEING_BYTES` (a delete): asked again.
    let fake = Fake::new(|_, n| {
        let free = match n {
            0 => 20 * GB,
            1 => 20 * GB + 16 * 1024 * 1024,
            _ => 20 * GB + FREEING_BYTES,
        };
        scene(if n < 4 {
            waiting_for_extra(free)
        } else {
            fits()
        })
    });
    let mut events = fake.run();
    events.retain(|e| matches!(e, Event::MadeRoom(_)));
    assert_eq!(events.len(), 2);
}

/// #1684 review: a hold that no deletion can help says so once at its
/// boundary, not every time it asks; a new boundary says it again.
#[test]
fn a_shortfall_is_said_once_per_boundary() {
    let fake = Fake::new(|next, n| Scene {
        clip_starts: (next == 1 && n == 25).then_some(300),
        ..scene(short_with_free((16 + n as u64 % 2) * GB))
    });
    *fake.cleanup_short.borrow_mut() = Box::new(|_| Some(shortfall(GB)));
    fake.run();
    let reports = fake.short_reports.borrow();
    assert!(reports.len() > 3, "{reports:?}");
    let said = reports.iter().filter(|&&r| r).count();
    assert_eq!(said, 2, "{reports:?}");
    assert!(reports[0]);
}

/// #1684 review: a cancel while clean-up runs ends the watch there: no stop
/// reason and no "going on" for a batch the user cancelled, even when the
/// idle minute runs out while it deletes.
#[test]
fn a_cancel_during_clean_up_says_nothing_more() {
    let last = IDLE_HOLD_LIMIT.as_secs() as usize - 1;
    // Free space moves on that look, so it asks clean-up there.
    let fake = Fake::new(move |_, n| {
        scene(if n == last {
            short_with_free(16 * GB + FREEING_BYTES)
        } else {
            short_by_4_gb()
        })
    })
    .idle();
    fake.cancel_at_look.set(Some(last));
    fake.slow_clean_up.set(Some((last, Duration::from_secs(5))));
    let events = fake.run();
    assert_eq!(fake.looks.get(), last + 1);
    assert!(
        !events.iter().any(|e| matches!(
            e,
            Event::Stopped(..) | Event::GoingOn { .. } | Event::GoingOnWithoutSpare { .. }
        )),
        "{events:?}"
    );
    assert_eq!(
        events[events.len() - 3..],
        [Event::MadeRoom(1), Event::EndUnreleased, Event::Cleared]
    );
}

fn shortfall(available_bytes: u64) -> Shortfall {
    Shortfall {
        needed_bytes: 2 * GB,
        available_bytes,
        moved_takes: 0,
    }
}

/// #1684 round 2: a shortfall whose figures change during one hold is said
/// again; the same figures are not.
#[test]
fn a_changed_shortfall_is_said_again() {
    let fake = Fake::new(|_, n| scene(short_with_free((16 + n as u64 % 2) * GB)));
    *fake.cleanup_short.borrow_mut() =
        Box::new(|n| Some(shortfall(if n < 6 { GB } else { GB / 4 })));
    fake.run();
    let reports = fake.short_reports.borrow();
    assert!(reports.len() > 8, "{reports:?}");
    assert_eq!(reports.iter().filter(|&&r| r).count(), 2, "{reports:?}");
    assert!(reports[0] && reports[6], "{reports:?}");
}

/// #1684 round 2: while the clip before the boundary records, free space
/// falls as fast as what it still has to write. Clean-up plans by the two
/// together, so that alone is no reason to ask again: asked at looks 0 and
/// 10 only. Free space falling on its own (a clip writing past its
/// estimate) asks again each time it passes `FREEING_BYTES`.
#[test]
fn a_clip_recording_is_no_reason_to_ask_clean_up_again() {
    const STEP: u64 = 300 * 1024 * 1024;
    let recording = |n: usize, writing_falls: bool| {
        let mut look = waiting_for_extra(20 * GB);
        if let Some(check) = look.check.as_mut() {
            check.free_bytes = 20 * GB - n as u64 * STEP;
            check.needed_bytes = check.free_bytes;
            check.resume_bytes = check.free_bytes + GB;
            check.writing_bytes = if writing_falls {
                8 * GB - n as u64 * STEP
            } else {
                0
            };
        }
        look
    };
    let fake = Fake::new(move |_, n| scene(if n < 20 { recording(n, true) } else { fits() }));
    assert_eq!(made_room(&fake.run()), 2);
    let fake = Fake::new(move |_, n| scene(if n < 20 { recording(n, false) } else { fits() }));
    assert_eq!(made_room(&fake.run()), 20);
}

fn on_e(mut look: Look) -> Look {
    let check = look.check.as_mut().expect("a measured look");
    check.waiting_on = Some(OtherDrive {
        folder: PathBuf::from("e/s/b1"),
        volume: "e".into(),
    });
    look
}

/// A clip that can't fit its drive for long enough to stop the batch gets a
/// look at the other drives first (#1489): one that will have room is held
/// for, its renders first and clean-up asked there at once.
#[test]
fn a_clip_that_lastingly_cannot_fit_holds_for_another_drive_instead_of_stopping() {
    let fake = Fake::new(|_, n| {
        scene(match n {
            0..=20 => cannot_fit(),
            21..=30 => on_e(short_by_4_gb()),
            _ => fits(),
        })
    });
    fake.other_drives.set(true);
    let events = fake.run();
    let tried = events
        .iter()
        .position(|e| *e == Event::TriedOtherDrives)
        .expect("the other drives are tried");
    assert_eq!(
        events[tried + 1..tried + 3],
        [Event::DriveChanged(Some("e".into())), Event::MadeRoom(1)]
    );
    assert!(!events.iter().any(|e| matches!(e, Event::Stopped(..))));
    assert!(events.contains(&Event::Released(1)));
}

/// No other drive will have room either: the batch stops on that look.
#[test]
fn a_clip_no_drive_will_have_room_for_stops_after_one_more_look() {
    let fake = Fake::new(|_, _| scene(cannot_fit()));
    fake.other_drives.set(true);
    let events = fake.run();
    let tried = events
        .iter()
        .position(|e| *e == Event::TriedOtherDrives)
        .expect("the other drives are tried");
    assert!(matches!(
        events[tried + 1],
        Event::Stopped(1, Stuck::CannotFit { .. })
    ));
}

/// Nothing rendering for nearly the limit on the clip's own drive doesn't
/// count against the drive the hold turns to.
#[test]
fn a_hold_that_turns_to_another_drive_starts_its_idle_wait_over() {
    let fake = Fake::new(|_, n| {
        scene(if n < 50 {
            short_by_4_gb()
        } else {
            on_e(short_by_4_gb())
        })
    })
    .idle();
    let events = fake.run();
    let changed = events
        .iter()
        .position(|e| matches!(e, Event::DriveChanged(_)))
        .expect("the drive changed");
    assert_eq!(Fake::statuses(&events[changed..]), 60);
    assert!(events.iter().any(|e| matches!(e, Event::Stopped(..))));
}

/// Room on the drive the hold waits for is no room on the clip's own: an
/// idle hold never lets the batch go before the clip is sent there.
#[test]
fn an_idle_hold_never_goes_on_for_room_on_another_drive() {
    let fake = Fake::new(|_, _| {
        scene(on_e(Look {
            held: false,
            ..waiting_for_extra(20 * GB)
        }))
    })
    .idle();
    let events = fake.run();
    assert!(!events.contains(&Event::Released(1)), "{events:?}");
}

/// A watcher begun for another drive says no change on its first look.
#[test]
fn a_watch_begun_for_another_drive_sees_no_change() {
    let fake = Fake::new(|_, n| scene(if n < 3 { on_e(short_by_4_gb()) } else { fits() }));
    let waiting_on = on_e(short_by_4_gb()).check.unwrap().waiting_on;
    let events = fake.run_from(WatchStart {
        next: 1,
        announced: true,
        waiting_on,
        drive_gone: false,
    });
    let changes: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, Event::DriveChanged(_)))
        .collect();
    assert_eq!(changes, [&Event::DriveChanged(None)], "only once it moved");
}
