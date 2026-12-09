//! How long Render While Capturing batches hold for room with each clip's
//! drive fixed by the plan (#1480) against sent to another drive when it
//! can't record to its own (#1489), in #1480's reviewers' render-clock model:
//!
//! - recording 1 GB takes 1 time unit, rendering it takes `r`;
//! - one render at a time, in record order, each starting once its take is
//!   recorded; a take is deleted the moment its render ends;
//! - each clip's room is checked when the clip before it starts, that clip
//!   counted whole on its drive (`capture_room_manager`'s check); without
//!   room the batch holds after that clip until the drive has it.
//!
//! With live picking, as the app does it (`capture_room_route`): a clip that
//! can never fit its drive at the check (`capture_room::decide`'s
//! `CannotFit`: the takes there that renders will free don't cover it, the
//! clip recording now counted whole) goes to the drive with the most room
//! now (`capture_drive::pick_drive`), if one has it; any clip the batch holds
//! for goes there at any moment of the hold. A clip short only until renders
//! catch up stays at the check: they often free the room before the clip
//! before ends. The plan is #1480's own (`DriveBudget::allocate`).
//!
//! `cargo test -p native --release --lib live_route_sweep -- --ignored
//! --nocapture` prints the tables the PR quotes.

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

/// A big demo first, then small ones: 2-4 drives of 300-960 GB, one demo of
/// 3-6 clips of 150-300 GB, then 20-60 demos of 1-3 clips of 5-40 GB (the
/// shape #1946's review added).
fn big_then_small(seed: u64) -> Batch {
    let mut d = Draw::new(seed);
    let drives = d.between(2, 4) as usize;
    let capacity = (0..drives).map(|_| d.between(300, 960) * GB).collect();
    let mut demos: Vec<Vec<u64>> = vec![
        (0..d.between(3, 6))
            .map(|_| d.between(150, 300) * GB)
            .collect(),
    ];
    for _ in 0..d.between(20, 60) {
        demos.push(
            (0..d.between(1, 3))
                .map(|_| d.between(5, 40) * GB)
                .collect(),
        );
    }
    Batch { capacity, demos }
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

/// Which drives a model run records to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Rule {
    /// dev: each clip stays on its planned drive and the batch holds.
    Planned,
    /// This PR: a clip that can never fit at the check, or that the batch
    /// holds for, goes to the drive with the most room.
    Live,
}

/// One model run's figures.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Run {
    /// Total hold time (time units).
    held: f64,
    /// Clips that recorded to another drive than planned.
    moved: usize,
    /// Of those, the ones sent there at the check (`CannotFit`).
    moved_at_check: usize,
    /// The batch's recording time (time units), what an extra hold is
    /// weighed against.
    recording: f64,
}

/// One batch through the model with `rule`, at render/record ratio `r`.
fn run(capacity: &[u64], routed: &[(usize, u64)], r: f64, rule: Rule) -> Run {
    let mut takes: Vec<Take> = Vec::new();
    let mut renderer_free = 0.0f64;
    let mut now = 0.0f64;
    let mut out = Run::default();
    let units = |bytes: u64| bytes as f64 / GB as f64;
    let mut previous: Option<(usize, u64, f64)> = None;
    for &(planned, bytes) in routed {
        let stay =
            |rooms: &[Option<DriveRoom>]| rooms[planned].filter(|r| r.fits()).map(|_| planned);
        let pick = |rooms: &[Option<DriveRoom>]| match rule {
            Rule::Live => pick_drive(Some(planned), rooms),
            Rule::Planned => stay(rooms),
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
                let mut chosen = stay(&at_check);
                if chosen.is_none() && rule == Rule::Live {
                    // `decide`'s CannotFit on the planned drive: the takes
                    // there not yet deleted don't cover the shortfall.
                    let room = at_check[planned].expect("every model drive reads");
                    let short = room.needed_bytes - room.free_bytes;
                    let reclaimable: u64 = takes
                        .iter()
                        .filter(|k| k.drive == planned && k.deleted_at > prev_start)
                        .map(|k| k.bytes)
                        .sum();
                    if reclaimable < short
                        && let Some(d) = pick_drive(Some(planned), &at_check)
                    {
                        out.moved_at_check += 1;
                        chosen = Some(d);
                    }
                }
                match chosen {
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
                        out.held += t - now;
                        now = t;
                        d
                    }
                }
            }
        };
        out.moved += usize::from(drive != planned);
        let start = now;
        now += units(bytes);
        out.recording += units(bytes);
        let render_start = renderer_free.max(now);
        renderer_free = render_start + r * units(bytes);
        takes.push(Take {
            drive,
            bytes,
            deleted_at: renderer_free,
        });
        previous = Some((drive, bytes, start));
    }
    out
}

/// One shape's sweep at render/record ratio `r`.
#[derive(Debug, Default)]
struct Row {
    batches: usize,
    /// Total hold time on dev and live (time units).
    dev: f64,
    live: f64,
    holding_dev: usize,
    holding_live: usize,
    moved: usize,
    moved_at_check: usize,
    /// For each batch that holds longer live than on dev, the extra hold as
    /// a share of its recording time, smallest first.
    extra_shares: Vec<f64>,
}

impl Row {
    fn longer(&self) -> usize {
        self.extra_shares.len()
    }

    fn worst_share(&self) -> f64 {
        self.extra_shares.last().copied().unwrap_or(0.0)
    }

    fn median_share(&self) -> f64 {
        self.extra_shares
            .get(self.extra_shares.len() / 2)
            .copied()
            .unwrap_or(0.0)
    }

    fn over(&self, share: f64) -> usize {
        self.extra_shares.iter().filter(|&&s| s > share).count()
    }
}

fn sweep(shape: fn(u64) -> Batch, batches: u64, r: f64) -> Row {
    let mut row = Row::default();
    for seed in 0..batches {
        let batch = shape(seed);
        let Some(routed) = plan(&batch) else {
            continue;
        };
        let dev = run(&batch.capacity, &routed, r, Rule::Planned);
        let live = run(&batch.capacity, &routed, r, Rule::Live);
        row.dev += dev.held;
        row.live += live.held;
        if live.held > dev.held + 1e-6 {
            row.extra_shares
                .push((live.held - dev.held) / live.recording.max(1.0));
        }
        row.holding_dev += usize::from(dev.held > 0.0);
        row.holding_live += usize::from(live.held > 0.0);
        row.moved += live.moved;
        row.moved_at_check += live.moved_at_check;
        row.batches += 1;
    }
    row.extra_shares.sort_by(f64::total_cmp);
    row
}

const SHAPES: [(&str, fn(u64) -> Batch, u64); 4] = [
    ("tight", tight, 2000),
    ("generic", generic, 2000),
    ("wsod (#1438 drives)", wsod, 300),
    ("big then small", big_then_small, 2000),
];

/// The model itself: a plan that fits never holds or moves; two clips on a
/// drive that holds one, with an empty drive beside it, hold on dev and
/// move live; and a clip that can never fit its drive at the check moves
/// there and then.
#[test]
fn the_model_holds_only_where_a_drive_is_short() {
    let roomy = [(0, 100 * GB), (0, 100 * GB)];
    for rule in [Rule::Planned, Rule::Live] {
        let out = run(&[1000 * GB], &roomy, 4.0, rule);
        assert_eq!((out.held, out.moved), (0.0, 0));
    }

    // Drive 0 holds one 100 GB clip at a time; drive 1 is empty. Clip 1
    // waits for clip 0's render on dev (it records for 100 units, renders
    // for 200 more): 200 units held. Live, it moves to drive 1 at the check:
    // with clip 0 recording there, nothing on drive 0 can free its room.
    let tight = [(0, 100 * GB), (0, 100 * GB)];
    let capacity = [150 * GB, 1000 * GB];
    let dev = run(&capacity, &tight, 2.0, Rule::Planned);
    assert_eq!((dev.held, dev.moved), (200.0, 0));
    let live = run(&capacity, &tight, 2.0, Rule::Live);
    assert_eq!((live.held, live.moved, live.moved_at_check), (0.0, 1, 1));
}

/// A clip short only until renders catch up stays at the check and moves
/// once the batch holds: three 60 GB clips on a 150 GB drive, the first
/// rendered by the time the third is checked.
#[test]
fn a_clip_short_only_until_renders_catch_up_moves_only_once_held() {
    let routed = [(0, 60 * GB), (0, 60 * GB), (0, 60 * GB)];
    let capacity = [150 * GB, 1000 * GB];
    let live = run(&capacity, &routed, 1.0, Rule::Live);
    assert_eq!(live.moved_at_check, 0, "{live:?}");
}

/// The ceilings the sweep the PR quotes stays under, so a rule change that
/// raises them fails here: live picking never holds longer in total than
/// the plan's drives, in any shape, at any render speed, and no batch holds
/// longer by more than a quarter of its recording time.
#[test]
fn live_picking_never_holds_longer_in_total() {
    for (name, shape, _) in SHAPES {
        for r in [0.5, 1.0, 2.0, 4.0] {
            let row = sweep(shape, 60, r);
            assert!(row.batches > 0, "{name}");
            assert!(
                row.live <= row.dev + 1e-6,
                "{name} r {r}: {} > {}",
                row.live,
                row.dev
            );
            assert!(
                row.worst_share() <= 0.25,
                "{name} r {r}: a batch holds {:.1}% of its recording time longer",
                row.worst_share() * 100.0
            );
        }
    }
}

#[test]
#[ignore = "the full sweep: run in release with --ignored --nocapture"]
fn print_the_hold_time_sweep() {
    println!(
        "| shape | r | batches | hold dev / live (M units) | batches holding dev / live | clips moved (at the check) | longer than dev | median / worst extra (% of recording) | over 1% / 5% |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
    for (name, shape, batches) in SHAPES {
        for r in [0.5, 1.0, 2.0, 4.0] {
            let row = sweep(shape, batches, r);
            println!(
                "| {name} | {r} | {} | {:.2} / {:.2} | {} / {} | {} ({}) | {} | {:.2}% / {:.1}% | {} / {} |",
                row.batches,
                row.dev / 1e6,
                row.live / 1e6,
                row.holding_dev,
                row.holding_live,
                row.moved,
                row.moved_at_check,
                row.longer(),
                row.median_share() * 100.0,
                row.worst_share() * 100.0,
                row.over(0.01),
                row.over(0.05),
            );
        }
    }
}
