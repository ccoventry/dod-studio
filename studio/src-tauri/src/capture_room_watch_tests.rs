//! The hold watcher's decisions, run against a fake drive and clock (#1613).
//! The watch itself lives in the real `State`, so a clip starting mid-hold
//! moves it exactly as `START_RECORD` does in a running batch.

use super::super::{RoomBlock, State, room_blocks};
use super::*;
use native::patch::types::CaptureBlock;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

const GB: u64 = 1024 * 1024 * 1024;
/// A look the watcher keeps going past is a bug in the test or the loop.
const MAX_LOOKS: usize = 500;

#[derive(Debug, Clone, PartialEq)]
enum Event {
    Moved(usize),
    MadeRoom(usize),
    Released(usize),
    ReleaseRefused(usize),
    GoingOn(usize),
    Stopped(usize, Stuck),
    Status { held: bool, short: u64 },
    EndUnreleased,
    Cleared,
}

/// What the drive shows at one look; may start a clip (its record tick) the
/// way a `START_RECORD` racing the hold does.
struct Scene {
    look: Look,
    clip_starts: Option<i64>,
}

struct Fake {
    blocks: Vec<RoomBlock>,
    state: RefCell<State>,
    clock: Cell<Instant>,
    cancelled: Cell<bool>,
    renders_pending: bool,
    looks: Cell<usize>,
    scene: Box<dyn Fn(usize, usize) -> Scene>,
    events: RefCell<Vec<Event>>,
    /// Each move's block it left and the last look at it.
    moves: RefCell<Vec<(usize, Option<Check>)>>,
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
            renders_pending: true,
            looks: Cell::new(0),
            scene: Box::new(scene),
            events: RefCell::new(Vec::new()),
            moves: RefCell::new(Vec::new()),
        }
    }

    fn idle(mut self) -> Self {
        self.renders_pending = false;
        self
    }

    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }

    fn run(&self) -> Vec<Event> {
        run_watch(self);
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
    fn send_moved(&self, from: usize, next: usize, last: Option<&Check>) {
        self.moves.borrow_mut().push((from, last.cloned()));
        self.push(Event::Moved(next));
    }
    fn look(&self, next: usize) -> Look {
        let n = self.looks.get();
        self.looks.set(n + 1);
        if n >= MAX_LOOKS {
            self.cancelled.set(true);
        }
        let scene = (self.scene)(next, n);
        if let Some(tick) = scene.clip_starts {
            self.state
                .borrow_mut()
                .clip_started(&self.blocks, Some(tick), true);
        }
        scene.look
    }
    fn make_room(&self, next: usize, _check: &Check) {
        self.push(Event::MadeRoom(next));
    }
    fn release(&self, next: usize) -> bool {
        let ended = self.state.borrow_mut().end_watch(next);
        self.push(if ended {
            Event::Released(next)
        } else {
            Event::ReleaseRefused(next)
        });
        ended
    }
    fn has_pending_renders(&self) -> bool {
        self.renders_pending
    }
    fn send_going_on(&self, next: usize, _free_bytes: u64, _waited: Duration) {
        self.push(Event::GoingOn(next));
    }
    fn stop_batch(&self, next: usize, why: Stuck) {
        self.push(Event::Stopped(next, why));
        self.cancelled.set(true);
    }
    fn send_status(&self, held: bool, short_bytes: u64, _eta_secs: Option<f64>) {
        self.push(Event::Status {
            held,
            short: short_bytes,
        });
    }
    fn end_unreleased(&self) {
        self.state.borrow_mut().watching = None;
        self.push(Event::EndUnreleased);
    }
    fn send_cleared(&self) {
        self.push(Event::Cleared);
    }
}

fn check(decision: RoomDecision, resume: bool, needed: u64, free: u64) -> Check {
    Check {
        decision,
        resume,
        needed,
        free,
        next_bytes: GB,
        writing: 0,
    }
}

fn fits() -> Look {
    Look {
        held: true,
        settling: false,
        check: Some(check(RoomDecision::Continue, true, 20 * GB, 30 * GB)),
    }
}

fn short_by_4_gb() -> Look {
    Look {
        held: true,
        settling: false,
        check: Some(check(
            RoomDecision::Hold {
                short_bytes: 4 * GB,
                reclaimable_bytes: 10 * GB,
            },
            false,
            20 * GB,
            16 * GB,
        )),
    }
}

fn cannot_fit() -> Look {
    Look {
        check: Some(check(
            RoomDecision::CannotFit {
                short_bytes: 4 * GB,
            },
            false,
            20 * GB,
            16 * GB,
        )),
        ..short_by_4_gb()
    }
}

fn unreadable() -> Look {
    Look {
        held: true,
        settling: false,
        check: None,
    }
}

fn scene(look: Look) -> Scene {
    Scene {
        look,
        clip_starts: None,
    }
}

#[test]
fn a_hold_that_has_room_lets_the_batch_go() {
    let fake = Fake::new(|_, _| scene(fits()));
    assert_eq!(
        fake.run(),
        vec![Event::Released(1), Event::GoingOn(1), Event::Cleared]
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
            Event::Status {
                held: true,
                short: 4 * GB
            },
            Event::MadeRoom(1),
            Event::Status {
                held: true,
                short: 4 * GB
            },
            Event::Released(1),
            Event::GoingOn(1),
            Event::Cleared,
        ]
    );
}

/// #1497: the block the hold waited for starts recording just before the
/// release, so the release is refused and the watch goes on before the
/// clip after it, where the hold now lands.
#[test]
fn a_release_refused_by_a_clip_starting_moves_the_watch_to_the_next_boundary() {
    let fake = Fake::new(|next, _| Scene {
        look: fits(),
        clip_starts: (next == 1).then_some(300),
    });
    assert_eq!(
        fake.run(),
        vec![
            Event::ReleaseRefused(1),
            Event::Moved(2),
            Event::Released(2),
            Event::GoingOn(2),
            Event::Cleared,
        ]
    );
    assert_eq!(fake.state.borrow().recording, Some(1));
}

/// A drive that can't be read, or no clip left: the batch isn't held on a
/// guess, and no "going on" line claims room was found.
#[test]
fn a_look_that_cannot_measure_lets_the_batch_go() {
    let fake = Fake::new(|_, _| scene(unreadable()));
    assert_eq!(fake.run(), vec![Event::Released(1), Event::Cleared]);
}

#[test]
fn a_look_that_cannot_measure_while_a_clip_starts_moves_the_watch_on() {
    let fake = Fake::new(|next, _| Scene {
        look: if next == 1 { unreadable() } else { fits() },
        clip_starts: (next == 1).then_some(300),
    });
    assert_eq!(
        fake.run(),
        vec![
            Event::ReleaseRefused(1),
            Event::Moved(2),
            Event::Released(2),
            Event::GoingOn(2),
            Event::Cleared,
        ]
    );
}

/// #1613: a clip that starts while the hold waits for its room records
/// without it; the move hands on the last look at its boundary, for the log.
#[test]
fn a_clip_that_starts_short_of_room_hands_its_shortfall_to_the_move() {
    let fake = Fake::new(|next, n| Scene {
        look: if next == 1 { short_by_4_gb() } else { fits() },
        clip_starts: (next == 1 && n == 2).then_some(300),
    });
    let events = fake.run();
    assert!(events.contains(&Event::Moved(2)));
    assert_eq!(*fake.moves.borrow(), vec![(1, short_by_4_gb().check)]);
}

/// A move before any look could measure the drive has no shortfall to say.
#[test]
fn a_move_with_nothing_measured_hands_no_shortfall() {
    let fake = Fake::new(|next, _| Scene {
        look: if next == 1 { unreadable() } else { fits() },
        clip_starts: (next == 1).then_some(300),
    });
    fake.run();
    assert_eq!(*fake.moves.borrow(), vec![(1, None)]);
}

/// #1613: the log says what the clip that slipped past a hold started with.
#[test]
fn the_moved_on_line_names_the_shortfall_and_drive() {
    use crate::messages::capture::{RoomShortfall, room_hold_moved_on};
    assert_eq!(
        room_hold_moved_on(
            2,
            3,
            Some(RoomShortfall {
                needed: "20.0 GB",
                free: "16.0 GB",
                drive: "F:".into(),
            })
        ),
        "[render-while-capturing] Clip 2 started before the hold reached the game, with 16.0 GB free on F: of the 20.0 GB the hold waited for; holding before clip 3 instead until it has room"
    );
    assert_eq!(
        room_hold_moved_on::<&str>(2, 3, None),
        "[render-while-capturing] Clip 2 started before the hold reached the game; holding before clip 3 instead until it has room"
    );
}

/// What a moved watch measured for the last block doesn't count for the
/// new one: its "can't fit" run starts over.
#[test]
fn a_moved_watch_starts_its_cannot_fit_run_over() {
    let fake = Fake::new(|next, n| Scene {
        look: cannot_fit(),
        clip_starts: (next == 1 && n == 15).then_some(300),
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
    let waited = events
        .iter()
        .filter(|e| matches!(e, Event::Status { .. }))
        .count();
    assert_eq!(
        waited as u64,
        native::hlcr::capture_room::STOP_DEBOUNCE.as_secs()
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
    let waited = events
        .iter()
        .filter(|e| matches!(e, Event::Status { .. }))
        .count();
    assert_eq!(waited as u64, IDLE_HOLD_LIMIT.as_secs());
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
        held: false,
        short: 4 * GB
    }));
}

#[test]
fn a_cancelled_batch_ends_the_watch_with_the_hold_on() {
    let fake = Fake::new(|_, _| scene(fits()));
    fake.cancelled.set(true);
    assert_eq!(fake.run(), vec![Event::EndUnreleased, Event::Cleared]);
    assert_eq!(fake.state.borrow().watching, None);
}
