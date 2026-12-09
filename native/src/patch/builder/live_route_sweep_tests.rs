//! How long Render While Capturing batches hold for room with each clip's
//! drive fixed by the plan (#1480) against picked when the clip before it
//! starts (#1489), in #1480's reviewers' render-clock model:
//!
//! - recording 1 GB takes 1 time unit, rendering it takes `r`;
//! - one render at a time, in record order, each starting once its take is
//!   recorded; a take is deleted the moment its render ends;
//! - each clip's room is checked when the clip before it starts, that clip
//!   counted whole on its drive (`capture_room_manager`'s check); without
//!   room the batch holds after that clip until the drive has it.
//!
//! With live picking a clip the batch holds for goes to the drive with the
//! most room (`capture_drive::pick_drive`) at any moment of the hold. The
//! check itself never moves a clip here: the plan always fits once every
//! take rendered, so the check's `CannotFit` move never comes up. The plan is #1480's own (`DriveBudget::allocate`).
//!
//! `cargo test -p native --release --lib live_route_sweep -- --ignored
//! --nocapture` prints the table the PR quotes.

use super::alloc::{DriveBudget, FAILOVER_THRESHOLD};
use crate::hlcr::capture_drive::{DriveRoom, pick_drive};

const GB: u64 = 1_000_000_000;

/// One batch: each drive's free space at the start, and each demo's clips.
struct Batch {
    capacity: Vec<u64>,
    demos: Vec<Vec<u64>>,
}

/// xorshift, the same draws for the same seed.
struct Draw(u64);

impl Draw {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(2_654_435_761).wrapping_add(1))
    }

    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }

    fn between(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
}

/// #1480's "tight" shape: 1-4 drives of 150-350 GB, 20-60 demos of 1-4
/// clips of 60-140 GB.
fn tight(seed: u64) -> Batch {
    let mut d = Draw::new(seed);
    let drives = d.between(1, 4) as usize;
    Batch {
        capacity: (0..drives).map(|_| d.between(150, 350) * GB).collect(),
        demos: (0..d.between(20, 60))
            .map(|_| {
                (0..d.between(1, 4))
                    .map(|_| d.between(60, 140) * GB)
                    .collect()
            })
            .collect(),
    }
}

/// #1480's "generic" shape: 1-4 drives of 60-960 GB, 1-40 demos of 1-6
/// clips of 5-150 GB.
fn generic(seed: u64) -> Batch {
    let mut d = Draw::new(seed);
    let drives = d.between(1, 4) as usize;
    Batch {
        capacity: (0..drives).map(|_| d.between(60, 960) * GB).collect(),
        demos: (0..d.between(1, 40))
            .map(|_| {
                (0..d.between(1, 6))
                    .map(|_| d.between(5, 150) * GB)
                    .collect()
            })
            .collect(),
    }
}

/// #1438's layout, the one #1489 starts from: D: E: F: G: H: with 540,
/// 1068, 160, 743 and 1998 GB (C: kept free), 67 demos of 1-6 clips of
/// 40-260 GB, more than the drives hold at once.
fn wsod(seed: u64) -> Batch {
    let mut d = Draw::new(seed);
    Batch {
        capacity: [540, 1068, 160, 743, 1998].iter().map(|g| g * GB).collect(),
        demos: (0..67)
            .map(|_| {
                (0..d.between(1, 6))
                    .map(|_| d.between(40, 260) * GB)
                    .collect()
            })
            .collect(),
    }
}

/// Each clip's planned drive and size in record order, by #1480's planner;
/// `None` when it refuses the batch.
fn plan(batch: &Batch) -> Option<Vec<(usize, u64)>> {
    let dirs: Vec<std::path::PathBuf> = (0..batch.capacity.len())
        .map(|i| std::path::PathBuf::from(format!("sweep_drive_{i}")))
        .collect();
    let mut budget = DriveBudget::snapshot(&dirs, |p| {
        let i = dirs.iter().position(|d| d == p)?;
        Some(batch.capacity[i])
    });
    let config = crate::patch::types::PatcherConfig {
        render_while_capturing: true,
        ..Default::default()
    };
    let mut routed = Vec::new();
    for clips in &batch.demos {
        let mut pairs = budget.allocate(clips, &config).ok()?;
        pairs.sort_unstable();
        routed.extend(pairs.iter().map(|&(b, d)| (d, clips[b])));
    }
    Some(routed)
}

/// One recorded take: its drive, size, and when its render ends.
struct Take {
    drive: usize,
    bytes: u64,
    deleted_at: f64,
}

/// What the batch holds on `drive` at `t`: the takes not yet deleted, and
/// the clip recording then, counted whole.
fn on_disk(takes: &[Take], recording: Option<(usize, u64)>, drive: usize, t: f64) -> u64 {
    let kept: u64 = takes
        .iter()
        .filter(|k| k.drive == drive && k.deleted_at > t)
        .map(|k| k.bytes)
        .sum();
    kept + recording.filter(|&(d, _)| d == drive).map_or(0, |(_, b)| b)
}

/// Every drive's room for a clip of `bytes` at `t`.
fn rooms(
    capacity: &[u64],
    takes: &[Take],
    recording: Option<(usize, u64)>,
    bytes: u64,
    t: f64,
) -> Vec<Option<DriveRoom>> {
    (0..capacity.len())
        .map(|d| {
            Some(DriveRoom {
                free_bytes: capacity[d].saturating_sub(on_disk(takes, recording, d, t)),
                needed_bytes: bytes + FAILOVER_THRESHOLD,
            })
        })
        .collect()
}

/// The batch's total hold time (time units), with each clip's drive the
/// plan's (`live` false) or picked as it comes up (`live` true), and how
/// many clips moved.
fn hold_time(capacity: &[u64], routed: &[(usize, u64)], r: f64, live: bool) -> (f64, usize) {
    let mut takes: Vec<Take> = Vec::new();
    let mut renderer_free = 0.0f64;
    let mut now = 0.0f64;
    let mut held = 0.0;
    let mut moved = 0;
    let units = |bytes: u64| bytes as f64 / GB as f64;
    let mut previous: Option<(usize, u64, f64)> = None;
    for &(planned, bytes) in routed {
        let stay =
            |rooms: &[Option<DriveRoom>]| rooms[planned].filter(|r| r.fits()).map(|_| planned);
        // Live, a clip moves only once the batch holds for it: renders
        // often free its room before the clip before ends.
        let pick = |rooms: &[Option<DriveRoom>]| {
            if live {
                pick_drive(planned, rooms)
            } else {
                stay(rooms)
            }
        };
        let drive = match previous {
            None => planned,
            Some((prev_drive, prev_bytes, prev_start)) => {
                // The check at the clip before's start, it counted whole.
                let at_check = rooms(
                    capacity,
                    &takes,
                    Some((prev_drive, prev_bytes)),
                    bytes,
                    prev_start,
                );
                match stay(&at_check) {
                    Some(d) => d,
                    None => {
                        // Held after the clip before ends, until a render
                        // frees room: a look at every delete.
                        let mut times: Vec<f64> = takes
                            .iter()
                            .map(|k| k.deleted_at)
                            .filter(|&t| t > now)
                            .collect();
                        times.sort_by(f64::total_cmp);
                        let mut found = None;
                        for t in std::iter::once(now).chain(times) {
                            if let Some(d) = pick(&rooms(capacity, &takes, None, bytes, t)) {
                                found = Some((d, t));
                                break;
                            }
                        }
                        let (d, t) =
                            found.expect("a clip the plan placed fits once every take rendered");
                        held += t - now;
                        now = t;
                        d
                    }
                }
            }
        };
        moved += usize::from(drive != planned);
        let start = now;
        now += units(bytes);
        let render_start = renderer_free.max(now);
        renderer_free = render_start + r * units(bytes);
        takes.push(Take {
            drive,
            bytes,
            deleted_at: renderer_free,
        });
        previous = Some((drive, bytes, start));
    }
    (held, moved)
}

/// One shape's sweep at render/record ratio `r`: total hold time on dev and
/// with live picking (millions of units), batches holding longer live than
/// on dev, batches that hold at all on each, and clips moved.
struct Row {
    dev: f64,
    live: f64,
    longer: usize,
    holding_dev: usize,
    holding_live: usize,
    moved: usize,
    batches: usize,
    /// The most a batch held longer live than on dev, as a share of its
    /// dev hold.
    worst_extra: f64,
}

fn sweep(shape: fn(u64) -> Batch, batches: u64, r: f64) -> Row {
    let mut row = Row {
        dev: 0.0,
        live: 0.0,
        longer: 0,
        holding_dev: 0,
        holding_live: 0,
        moved: 0,
        batches: 0,
        worst_extra: 0.0,
    };
    for seed in 0..batches {
        let batch = shape(seed);
        let Some(routed) = plan(&batch) else {
            continue;
        };
        let (dev, _) = hold_time(&batch.capacity, &routed, r, false);
        let (live, moved) = hold_time(&batch.capacity, &routed, r, true);
        row.dev += dev;
        row.live += live;
        row.longer += usize::from(live > dev + 1e-6);
        if live > dev + 1e-6 {
            row.worst_extra = row.worst_extra.max((live - dev) / dev.max(1.0));
        }
        row.holding_dev += usize::from(dev > 0.0);
        row.holding_live += usize::from(live > 0.0);
        row.moved += moved;
        row.batches += 1;
    }
    row
}

/// The model itself: a plan that fits never holds or moves, and two clips
/// on a drive that holds one, with an empty drive beside it, hold on dev
/// and move live.
#[test]
fn the_model_holds_only_where_a_drive_is_short() {
    let roomy = [(0, 100 * GB), (0, 100 * GB)];
    assert_eq!(hold_time(&[1000 * GB], &roomy, 4.0, false), (0.0, 0));
    assert_eq!(hold_time(&[1000 * GB], &roomy, 4.0, true), (0.0, 0));

    // Drive 0 holds one 100 GB clip at a time; drive 1 is empty. Clip 1
    // waits for clip 0's render on dev (it records for 100 units, renders
    // for 200 more): 200 units held. Live, it moves to drive 1.
    let tight = [(0, 100 * GB), (0, 100 * GB)];
    let capacity = [150 * GB, 1000 * GB];
    assert_eq!(hold_time(&capacity, &tight, 2.0, false), (200.0, 0));
    assert_eq!(hold_time(&capacity, &tight, 2.0, true), (0.0, 1));
}

/// Live picking holds no longer in total than the plan's drives in any of
/// the shapes, at any render speed; a quick run of the sweep the PR quotes.
#[test]
fn live_picking_never_holds_longer_in_total() {
    for (name, shape) in [
        ("tight", tight as fn(u64) -> Batch),
        ("generic", generic),
        ("wsod", wsod),
    ] {
        for r in [0.5, 1.0, 2.0, 4.0] {
            let row = sweep(shape, 25, r);
            assert!(row.batches > 0, "{name}");
            assert!(
                row.live <= row.dev + 1e-6,
                "{name} r {r}: {} > {}",
                row.live,
                row.dev
            );
        }
    }
}

#[test]
#[ignore = "the full sweep: run in release with --ignored --nocapture"]
fn print_the_hold_time_sweep() {
    println!(
        "| shape | r | batches | hold dev (M units) | hold live (M units) | batches holding dev / live | longer live than dev | worst extra hold | clips moved |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
    for (name, shape, batches) in [
        ("tight", tight as fn(u64) -> Batch, 2000),
        ("generic", generic, 2000),
        ("wsod (#1438 drives)", wsod, 300),
    ] {
        for r in [0.5, 1.0, 2.0, 4.0] {
            let row = sweep(shape, batches, r);
            println!(
                "| {name} | {r} | {} | {:.2} | {:.2} | {} / {} | {} | {:.1}% | {} |",
                row.batches,
                row.dev / 1e6,
                row.live / 1e6,
                row.holding_dev,
                row.holding_live,
                row.longer,
                row.worst_extra * 100.0,
                row.moved
            );
        }
    }
}
