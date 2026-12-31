//! Repairing a damaged demo so it plays to the end (#15).
//!
//! A demo damaged on disk has holes: stretches of bytes no frame header makes
//! sense of. The engine stops (or crashes) at the first one, and so does the
//! analyzer (#811). A repair cuts the holes out and makes each join playable:
//!
//! 1. **Bridge** (`bridge.rs`): walk the frames, cut at each hole, find where
//!    the recording resumes, splice the stretches together.
//! 2. **Joins** (`joins.rs`, `join_state.rs`, `snapshot.rs`): at each join,
//!    a full entity snapshot of what the client held, and a ramp of no-op
//!    frames up to it.
//!    A frame whose view (origin, angles, health) the damage reached, a ramp
//!    frame copying one included, takes a clean frame's (`view_range.rs`).
//! 3. **Entity counts** (`entity_count.rs`): every packet's declared count
//!    restated as the set the engine really builds.
//! 4. **Checks**: the result parses, the engine discards no entity packet, and
//!    every count agrees. A result that fails one is refused, never returned.
//!
//! A demo with no hole can still stop `viewdemo` outside DoD Studio, where the
//! recorder's connection stalled (#2297). Its repair is `old_names.rs` alone:
//! nothing is cut out, and the result is checked against the original. A
//! demo with holes gets that step too, before its joins.
//!
//! Everything here is bytes in, bytes and a report out: no files, no threads,
//! so it also builds for the wasm web analyzer. Why each step is the way it
//! is, and every live crash that taught it: `docs/goldsrc_demo_salvage.md`.

mod bridge;
mod directory;
pub mod entity_carry;
mod entity_count;
mod frame_walk;
mod join_state;
mod joins;
mod old_blocks;
mod old_names;
mod snapshot;
mod view_range;

pub use directory::{lost_directory, lost_directory_with, missing_end, missing_end_with};
pub(crate) use frame_walk::{frames_end, only_zeros_from};
pub use snapshot::JoinReport;

use std::collections::BTreeMap;

use crate::server_frames::stall_stop_secs;
use bridge::{BridgeError, BridgeHooks, Bridged};
use dem::types::Demo;

/// A step of a repair, for a progress line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairStep {
    /// Walking the file for holes and where the recording resumes.
    FindingHoles,
    /// Reading the spliced recording.
    Reading,
    /// Rebuilding what the client holds at each join.
    RebuildingJoins,
    /// Writing the repaired demo.
    Writing,
    /// Reading the result back and checking it.
    Checking,
}

impl RepairStep {
    /// Where this step starts and how much of the whole it is, so one bar can
    /// run through every step. Measured on the four Monday demos: the two
    /// parses are most of a repair.
    fn span(self) -> (f32, f32) {
        match self {
            RepairStep::FindingHoles => (0.0, 0.2),
            RepairStep::Reading => (0.2, 0.3),
            RepairStep::RebuildingJoins => (0.5, 0.05),
            RepairStep::Writing => (0.55, 0.1),
            RepairStep::Checking => (0.65, 0.35),
        }
    }
}

/// Progress through a repair.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct RepairProgress {
    /// The step the repair is in.
    pub step: RepairStep,
    /// Through the whole repair, 0.0 to 1.0.
    pub fraction: f32,
}

/// One hole, in the original recording's time (each frame's own time, the
/// seconds since the recording started).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Hole {
    /// The last moment kept before the hole.
    pub before_secs: f32,
    /// The first moment kept after it.
    pub after_secs: f32,
    /// Recording lost to the hole: `after_secs - before_secs`, or 0 where the
    /// clock steps back across it.
    pub lost_secs: f32,
    /// Bytes of the original file left out at the hole.
    pub bytes_skipped: u64,
}

/// What the checks on a repaired demo found.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct RepairChecks {
    /// The result parses with the strict parser the patcher and the engine's
    /// own reading agree with; the reason when it does not.
    pub parse_error: Option<String>,
    /// Playback frames in the result.
    pub frames: usize,
    /// Packet-entity messages checked.
    pub entity_packets: usize,
    /// Entity packets the engine would throw away (`CL_FlushEntityPacket`):
    /// must be 0.
    pub discarded_packets: usize,
    /// Packets whose declared entity count is not the set the engine carries:
    /// must be 0, or the engine writes past the end of the frame it allocated.
    pub count_disagreements: usize,
}

/// Why a repair was refused.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Refusal {
    /// The repaired demo does not parse.
    DoesNotParse {
        /// Why the parser gave up, in words.
        reason: String,
    },
    /// Fewer frames survived than the bridge kept: a directory entry ends
    /// early.
    FramesLost {
        /// Frames the bridge kept.
        kept: usize,
        /// Frames the repaired demo parses to.
        parsed: usize,
    },
    /// The engine would throw away this many entity packets.
    PacketsDiscarded {
        /// How many packets.
        count: usize,
    },
    /// This many entity counts still disagree with what the engine carries.
    CountsDisagree {
        /// How many counts.
        count: usize,
    },
    /// The demo holds more than one recording (`appenddemo`): its directory
    /// lists two, or its clock starts over. A repair has one playback entry,
    /// where the second would play all at once.
    SeveralRecordings,
    /// `viewdemo` would still stop at a connection stall.
    StillStalls {
        /// Where, on the `viewdemo` clock.
        at_secs: f32,
    },
    /// A join got no snapshot: no frame carrying entity data followed it.
    JoinWithoutSnapshot {
        /// Index of the join, in order.
        join: usize,
    },
}

/// What a repair found and did.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct RepairReport {
    /// The damaged stretches found.
    pub holes: Vec<Hole>,
    /// The recording breaks once more after the last hole (or, with none,
    /// once at all) and the rest could not be read: the repair ends at that
    /// break, which is not one of `holes`. The file may hold more recording
    /// after it that does not parse, or nothing at all.
    pub ends_at_last_hole: bool,
    /// The places where undamaged stretches were joined.
    pub joins: Vec<JoinReport>,
    /// Damaged frames left out at the edges of holes.
    pub edge_frames_dropped: usize,
    /// Frames whose view (origin, angles, health) the damage reached, ramp
    /// frames copying one included, given a clean frame's view.
    pub views_restated: usize,
    /// Updates of a connection stall put right (#2297): each named a packet the
    /// server no longer had, or one `playdemo` throws away.
    pub stall_updates: usize,
    /// Bytes of the original's frames kept, and the original's frames.
    pub bytes_kept: u64,
    /// Bytes in all of the original's frames, with those of an end the file
    /// lacks ([`missing_end`]).
    pub bytes_total: u64,
    /// What the checks of the repaired demo found.
    pub checks: RepairChecks,
}

impl RepairReport {
    /// The original's frames kept, 0 to 100.
    pub fn percent_kept(&self) -> f32 {
        if self.bytes_total == 0 {
            return 100.0;
        }
        (self.bytes_kept as f64 / self.bytes_total as f64 * 100.0) as f32
    }

    /// Seconds of recording lost to all holes, 0 when there are none.
    pub fn seconds_lost(&self) -> f32 {
        // Folds from +0.0, not `.sum()`: std's float sum starts from -0.0,
        // which an empty report would return and log as "-0 s" (#2138).
        self.holes.iter().fold(0.0, |total, h| total + h.lost_secs)
    }
}

/// What a repair came to.
#[derive(Clone, Debug, PartialEq)]
pub enum RepairOutcome {
    /// The frames walk to the end, the directory reads and no connection
    /// stall stops `viewdemo`: there is nothing to repair.
    NotDamaged,
    /// The repaired demo, which passed every check.
    Repaired {
        /// The repaired demo file.
        bytes: Vec<u8>,
        /// What the repair found and did.
        report: RepairReport,
    },
    /// A result was built and failed a check, so it is not returned.
    Refused {
        /// What the repair found and did.
        report: RepairReport,
        /// Every check the result failed.
        reasons: Vec<Refusal>,
    },
}

/// Why a demo cannot be repaired at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepairError {
    /// The file's signon (the start every demo needs) does not read, so there
    /// is nothing to build on.
    NoSignon,
    /// The recording before the first hole does not parse.
    NothingParses,
    /// The spliced recording does not parse; the reason in words.
    DoesNotParse(String),
    /// The joined recording does not fit its own delta tables, so it cannot
    /// be written back out (#1510); the reason in words.
    DoesNotWrite(String),
    /// The caller asked to stop.
    Cancelled,
}

impl std::fmt::Display for RepairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RepairError::NoSignon => f.write_str("the start of the demo does not read"),
            RepairError::NothingParses => {
                f.write_str("the recording before the first hole does not read")
            }
            RepairError::DoesNotParse(why) => {
                write!(f, "the joined recording does not read: {why}")
            }
            RepairError::DoesNotWrite(why) => {
                write!(f, "the joined recording could not be written: {why}")
            }
            RepairError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for RepairError {}

impl From<BridgeError> for RepairError {
    fn from(e: BridgeError) -> Self {
        match e {
            BridgeError::NoSignon => RepairError::NoSignon,
            BridgeError::NothingParses => RepairError::NothingParses,
            BridgeError::Cancelled => RepairError::Cancelled,
        }
    }
}

/// What a repair needs from its caller.
pub struct RepairHooks<'a> {
    /// Called as the repair goes, a few hundred times at most.
    pub progress: &'a mut dyn FnMut(RepairProgress),
    /// Checked between steps and inside the long ones.
    pub is_cancelled: &'a dyn Fn() -> bool,
}

/// A [`RepairHooks`] for a caller that wants neither.
pub fn no_hooks<R>(run: impl FnOnce(RepairHooks) -> R) -> R {
    run(RepairHooks {
        progress: &mut |_| {},
        is_cancelled: &|| false,
    })
}

/// Repairs the demo in `bytes`: cuts out every hole, puts a connection stall's
/// updates right, rebuilds each join, and checks the result. With no hole, only
/// the stall is left to repair. Never returns a result that fails a check
/// ([`RepairOutcome::Refused`] says which). Pure: reads nothing, writes
/// nothing.
///
/// # Errors
/// [`RepairError`] when the demo cannot be repaired at all, or was cancelled.
pub fn repair_demo(bytes: &[u8], hooks: RepairHooks) -> Result<RepairOutcome, RepairError> {
    let RepairHooks {
        progress,
        is_cancelled,
    } = hooks;
    let mut report_step = |step: RepairStep, within: f32| {
        let (start, width) = step.span();
        progress(RepairProgress {
            step,
            fraction: start + width * within.clamp(0.0, 1.0),
        });
    };
    let cancelled = || {
        if is_cancelled() {
            Err(RepairError::Cancelled)
        } else {
            Ok(())
        }
    };

    if let Some(outcome) = repair_address(bytes, &mut report_step, is_cancelled)? {
        return Ok(outcome);
    }
    let bridged = bridge::bridge(
        bytes,
        BridgeHooks {
            progress: &mut |f| report_step(RepairStep::FindingHoles, f),
            is_cancelled,
        },
    )?;
    if bridged.bytes.is_empty() && !bridged.other_recording {
        drop(bridged);
        return repair_stall(bytes, &mut report_step, is_cancelled);
    }
    let mut report = report_from_bridge(&bridged);
    if bridged.other_recording {
        let reasons = vec![Refusal::SeveralRecordings];
        return Ok(RepairOutcome::Refused { report, reasons });
    }
    let frames_kept = bridged.playback_frames();
    if frames_kept <= 1 {
        // The frame that closes the playback alone: nothing was recorded, or
        // nothing of it is left.
        return Err(RepairError::NothingParses);
    }

    cancelled()?;
    let mut demo = parse(&bridged.bytes, &mut |f| report_step(RepairStep::Reading, f))?;
    cancelled()?;
    report_step(RepairStep::RebuildingJoins, 0.0);
    // The counts come last, with every other update's.
    report.stall_updates = old_names::rename_old_updates(&mut demo);
    let joins = joins::find_joins(&demo);
    let states = join_state::states_at_joins(&demo, &joins);
    report.joins = snapshot::inject(&mut demo, &joins, &states);
    drop(states);
    // After the ramps are in: each copies the view of the first network frame
    // after its hole, which the damage can reach.
    report.views_restated = view_range::restate_damaged_views(&mut demo);
    entity_count::restate_entity_counts(&mut demo);

    cancelled()?;
    report_step(RepairStep::Writing, 0.0);
    let ramp_frames: usize = report.joins.iter().map(|j| j.ramp_frames).sum();
    let repaired = demo
        .write_to_bytes_reusing_source_cancellable(&bridged.bytes, is_cancelled)
        .map_err(|e| RepairError::DoesNotWrite(e.to_string()))?
        .ok_or(RepairError::Cancelled)?;
    drop(demo);
    drop(bridged);

    report_step(RepairStep::Checking, 0.0);
    report.checks = check(&repaired, &mut |f| report_step(RepairStep::Checking, f));
    let mut reasons = refusals(&report, frames_kept + ramp_frames);
    if report.checks.parse_error.is_some() {
        reasons.retain(|r| matches!(r, Refusal::DoesNotParse { .. }));
    }
    report_step(RepairStep::Checking, 1.0);
    Ok(if reasons.is_empty() {
        RepairOutcome::Repaired {
            bytes: repaired,
            report,
        }
    } else {
        RepairOutcome::Refused { report, reasons }
    })
}

/// Repairs a demo whose header names a wrong place for its directory, which
/// reads at the end of the file: with nothing else wrong, the right address is
/// all it needs, and it keeps every recording in it. `None` for any other demo.
fn repair_address(
    bytes: &[u8],
    report_step: &mut dyn FnMut(RepairStep, f32),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Option<RepairOutcome>, RepairError> {
    let Some(fixed) = directory::with_its_address(bytes) else {
        return Ok(None);
    };
    let end = frames_end(&fixed);
    let Some(e0) = frame_walk::entry0_end(&fixed, end) else {
        return Ok(None);
    };
    let (starts, stop) = frame_walk::frame_starts(&fixed, e0, end);
    if stop != end {
        return Ok(None);
    }
    let stalled = repair_stall(&fixed, report_step, is_cancelled)?;
    match &stalled {
        RepairOutcome::NotDamaged => {}
        // The parser stopped at a section end in the middle.
        RepairOutcome::Repaired { report, .. } if report.checks.frames < starts.len() => {
            return Ok(None);
        }
        _ => return Ok(Some(stalled)),
    }
    let checks = check(&fixed, &mut |f| report_step(RepairStep::Checking, f));
    // A frame that doesn't parse, or an entry that names the wrong frames.
    let is_whole = checks.parse_error.is_none() && checks.frames >= starts.len();
    let report = RepairReport {
        bytes_kept: fixed.len() as u64,
        bytes_total: fixed.len() as u64,
        checks,
        ..Default::default()
    };
    Ok(is_whole.then_some(RepairOutcome::Repaired {
        bytes: fixed,
        report,
    }))
}

/// Repairs a demo with no hole in it, whose recorder's connection stalled so
/// long that `viewdemo` stops there without `goldsrc-hooks`' fix (#2297). A
/// demo that doesn't parse is damaged inside a frame, which nothing here
/// repairs.
fn repair_stall(
    bytes: &[u8],
    report_step: &mut dyn FnMut(RepairStep, f32),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<RepairOutcome, RepairError> {
    let cancelled = || {
        if is_cancelled() {
            Err(RepairError::Cancelled)
        } else {
            Ok(())
        }
    };
    cancelled()?;
    let Ok(mut demo) = parse(bytes, &mut |f| report_step(RepairStep::Reading, f)) else {
        return Ok(RepairOutcome::NotDamaged);
    };
    cancelled()?;
    if stall_stop_secs(&demo).is_none() {
        return Ok(RepairOutcome::NotDamaged);
    }
    let before = StallCheck::of(&demo);
    let mut report = RepairReport {
        stall_updates: old_names::restate_old_names(&mut demo),
        bytes_kept: bytes.len() as u64,
        bytes_total: bytes.len() as u64,
        ..Default::default()
    };
    report_step(RepairStep::Writing, 0.0);
    let repaired = demo
        .write_to_bytes_reusing_source_cancellable(bytes, is_cancelled)
        .map_err(|e| RepairError::DoesNotWrite(e.to_string()))?
        .ok_or(RepairError::Cancelled)?;
    drop(demo);
    report_step(RepairStep::Checking, 0.0);
    let reasons = match parse(&repaired, &mut |f| report_step(RepairStep::Checking, f)) {
        Ok(demo) => {
            let after = StallCheck::of(&demo);
            report.checks = after.checks.clone();
            after.refusals(&before)
        }
        Err(e) => {
            report.checks.parse_error = Some(e.to_string());
            vec![Refusal::DoesNotParse {
                reason: e.to_string(),
            }]
        }
    };
    report_step(RepairStep::Checking, 1.0);
    Ok(if reasons.is_empty() {
        RepairOutcome::Repaired {
            bytes: repaired,
            report,
        }
    } else {
        RepairOutcome::Refused { report, reasons }
    })
}

/// What a stall's repair is checked on, in the original and in the result.
#[derive(Clone, Debug, Default)]
struct StallCheck {
    checks: RepairChecks,
    /// The updates whose count isn't what the engine carries, as
    /// [`entity_count::CountWalk`] has them.
    disagreeing: BTreeMap<(usize, usize, usize), bool>,
    /// Where a connection stall stops `viewdemo` ([`stall_stop_secs`]).
    stop_secs: Option<f32>,
}

impl StallCheck {
    fn of(demo: &Demo) -> Self {
        let counts = entity_count::check_entity_counts(demo);
        Self {
            disagreeing: counts.disagreeing.clone(),
            checks: checks_of(demo, &counts),
            stop_secs: stall_stop_secs(demo),
        }
    }

    /// Every check the result fails against the original, `before`. The
    /// original can hold faults of its own, which are not this repair's, but
    /// no update may get a wrong count that had a right one, or hold more than
    /// it declares where it held less.
    fn refusals(&self, before: &Self) -> Vec<Refusal> {
        let mut reasons = Vec::new();
        if self.checks.frames != before.checks.frames {
            reasons.push(Refusal::FramesLost {
                kept: before.checks.frames,
                parsed: self.checks.frames,
            });
        }
        let discarded =
            (self.checks.discarded_packets).saturating_sub(before.checks.discarded_packets);
        if discarded > 0 {
            reasons.push(Refusal::PacketsDiscarded { count: discarded });
        }
        let is_new = |(place, holds_more): &(&_, &bool)| match before.disagreeing.get(place) {
            None => true,
            Some(held_more) => **holds_more && !held_more,
        };
        let new_disagreements = self.disagreeing.iter().filter(is_new).count();
        if new_disagreements > 0 {
            reasons.push(Refusal::CountsDisagree {
                count: new_disagreements,
            });
        }
        if let Some(at_secs) = self.stop_secs {
            reasons.push(Refusal::StillStalls { at_secs });
        }
        reasons
    }
}

/// Where a demo's frames first stop making sense: the first hole a repair
/// would cut out.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct FirstHole {
    /// The recording time of the last frame that reads, seconds.
    pub after_secs: f32,
    /// Where the frame that does not read starts in the file.
    pub byte_offset: u64,
    /// From there to the end of the frames.
    pub bytes_unread: u64,
    /// The file has no directory ([`lost_directory`]): it was cut off before
    /// its end: `viewdemo` plays it up to the cut, and the console's
    /// `playdemo` refuses it until it is repaired (#1983).
    pub no_directory: bool,
    /// This hole is where the file was cut off: it has no directory and its
    /// frames read up to its end, the last one cut short at most. False for a
    /// gap, even in a file that also lost its directory, whose repair cuts the
    /// gap out and brings back what follows it (#1983).
    pub cut_at_hole: bool,
    /// The recording is all there: only its directory, or the header's address
    /// of it, is damaged or gone.
    pub all_there: bool,
    /// The directory reads, at the end of the file, and the header names
    /// another place for it.
    pub wrong_address: bool,
    /// The file lacks the end of a recording that was finished
    /// ([`missing_end`]), whatever this hole is: a repair can't bring it back,
    /// but a fuller copy of the demo can.
    pub missing_end: bool,
}

/// The first hole in `bytes`, from the frame headers alone (no message is
/// decoded, so this is about as fast as reading the file). `None` when the
/// frames walk to the end and the directory reads, which is when
/// [`repair_demo`] finds nothing to repair. A file without its directory has
/// one where its frames stop, however few bytes are left after them (#1983):
/// viewdemo plays it up to the cut, the console's playdemo refuses it, and a
/// repair writes it a directory. Damage inside a
/// frame whose header is intact is not a hole; the analyzer's tolerant parse
/// (#811) still sees it.
pub fn find_first_hole(bytes: &[u8]) -> Option<FirstHole> {
    let end = frames_end(bytes);
    let start = frame_walk::DEMO_HEADER_SIZE;
    let no_directory = lost_directory(bytes);
    let mut cut = frame_walk::walk(bytes, start, end, usize::MAX).cut;
    if !no_directory && cut >= end.saturating_sub(bridge::END_SLACK_BYTES) {
        return None;
    }
    let mut all_there = false;
    if no_directory && let Some(e0) = frame_walk::entry0_end(bytes, end) {
        let (starts, stop) = bridge::frames_before_directory(bytes, e0, start, end);
        all_there = bridge::is_all_there(bytes, e0, end, &starts, stop);
        cut = stop;
    }
    Some(FirstHole {
        after_secs: bridge::time_at_end(bytes, start, cut).unwrap_or(0.0),
        byte_offset: cut as u64,
        bytes_unread: end.saturating_sub(cut) as u64,
        no_directory,
        cut_at_hole: no_directory && (all_there || frame_walk::cut_short_at(bytes, cut, end)),
        all_there,
        wrong_address: no_directory && directory::directory_at_end(bytes) == Some(end),
        missing_end: no_directory && !all_there && missing_end(bytes),
    })
}

/// Where the signon ends in the demo in `bytes`: the frames before the
/// recording's playback, which a repair keeps byte for byte up to the first
/// one that ends a section (some recordings write two, and a repair one).
/// `None` when they don't read.
pub fn signon_end(bytes: &[u8]) -> Option<usize> {
    frame_walk::first_section_end(bytes, frame_walk::frames_end(bytes))
}

/// The strict parse, with progress as a fraction of the bytes read.
fn parse(bytes: &[u8], progress: &mut dyn FnMut(f32)) -> Result<Demo, RepairError> {
    let mut on_bytes = |read: usize, total: usize| progress(read as f32 / total.max(1) as f32);
    dem::open_demo_from_bytes_with_progress(bytes, &mut on_bytes).map_err(|e| {
        RepairError::DoesNotParse(crate::integrity::parse_error_reason(&e.to_string()))
    })
}

/// The holes and byte counts the bridge found.
fn report_from_bridge(bridged: &Bridged) -> RepairReport {
    RepairReport {
        holes: bridged
            .cuts
            .iter()
            .map(|c| Hole {
                before_secs: c.time_before,
                after_secs: c.time_after,
                lost_secs: (c.time_after - c.time_before).max(0.0),
                bytes_skipped: c.resume.saturating_sub(c.stop) as u64,
            })
            .collect(),
        ends_at_last_hole: bridged.stopped_early,
        edge_frames_dropped: bridged.edge_frames_dropped,
        bytes_kept: bridged.bytes_kept as u64,
        bytes_total: bridged.bytes_total as u64,
        ..Default::default()
    }
}

/// Reads a repaired demo back and checks what the engine will make of it.
fn check(repaired: &[u8], progress: &mut dyn FnMut(f32)) -> RepairChecks {
    match parse(repaired, progress) {
        Ok(demo) => checks_of(&demo, &entity_count::check_entity_counts(&demo)),
        Err(e) => RepairChecks {
            parse_error: Some(e.to_string()),
            ..Default::default()
        },
    }
}

/// What the engine will make of a demo that parses, whose entity packets were
/// walked as `counts`.
fn checks_of(demo: &Demo, counts: &entity_count::CountWalk) -> RepairChecks {
    RepairChecks {
        parse_error: None,
        frames: demo
            .directory
            .entries
            .iter()
            .skip(1)
            .map(|e| e.frames.len())
            .sum(),
        entity_packets: counts.packets,
        discarded_packets: counts.flushed,
        count_disagreements: counts.disagreements,
    }
}

/// Every check `report` fails. `frames_expected` is what the bridge kept plus
/// the ramps: the result must hold all of it, since a directory entry that
/// ends early still parses, and the frames after it would be gone without a
/// word.
fn refusals(report: &RepairReport, frames_expected: usize) -> Vec<Refusal> {
    let checks = &report.checks;
    let mut reasons = Vec::new();
    if let Some(reason) = &checks.parse_error {
        reasons.push(Refusal::DoesNotParse {
            reason: reason.clone(),
        });
    }
    if checks.frames < frames_expected {
        reasons.push(Refusal::FramesLost {
            kept: frames_expected,
            parsed: checks.frames,
        });
    }
    if checks.discarded_packets > 0 {
        reasons.push(Refusal::PacketsDiscarded {
            count: checks.discarded_packets,
        });
    }
    if checks.count_disagreements > 0 {
        reasons.push(Refusal::CountsDisagree {
            count: checks.count_disagreements,
        });
    }
    for (join, j) in report.joins.iter().enumerate() {
        if !j.snapshot_placed {
            reasons.push(Refusal::JoinWithoutSnapshot { join });
        }
    }
    reasons
}

#[cfg(test)]
mod kept_whole_tests;
#[cfg(test)]
mod stall_tests;
#[cfg(test)]
mod tests;
