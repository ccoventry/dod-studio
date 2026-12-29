//! Cutting the holes out of a damaged demo (#15): walk the frames, cut where
//! the walk breaks, find the next place the recording resumes, and repeat to
//! the end. The kept stretches are spliced behind the original header with a
//! fresh two-entry directory. Moved from the `multi_bridge` probe.
//!
//! Demos usually have several holes. A search that wants each resume point to
//! walk to the end of the file assumes one hole, and every honest resume point
//! before a later hole then fails it (on `m1_h1` that skipped 790 seconds of
//! the match). So each resume point is judged on the shape of the run it
//! starts ([`Run::is_plausible`]) and confirmed by parsing that run.

use super::directory::{Entry, directory_at_end, entries, follows_a_section_end};
use super::frame_walk::{
    DEMO_HEADER_SIZE, DIRECTORY_OFFSET_POS, FRAME_HEADER_SIZE, MIN_RUN_FRAMES, NEXT_SECTION, Run,
    entry0_end, frame_end, frame_starts, frame_time, frame_type, frames_end, incoming_sequence,
    only_zeros_from, walk,
};
use super::joins::JOIN_SEQUENCE_JUMP;

/// A walk that stops this close to the end of the frames has reached it, in a
/// demo whose directory reads: a few stray bytes before the directory are not
/// a hole. A file whose directory is lost (cut off before its end, #1983) has
/// one where its frames stop however close to the end that is.
pub(crate) const END_SLACK_BYTES: usize = 64;
/// Guard against a pathological file turning the search into an endless one.
const MAX_HOLES: usize = 64;
/// How often a stretch is cut again because what is left still does not parse
/// ([`trim_to_parse`]). Everything before the first cut parsed once already,
/// so one is enough.
const MAX_TRIMS: usize = 4;
/// The furthest a cut found by doubling went back ([`Trim::doubled_stop`]).
const MAX_DOUBLED_TRIM_FRAMES: usize = 4096;
/// Network frames a join needs before its hole: the first one of a recording
/// alone says too little for a snapshot, and the engine would throw away the
/// entity packets that follow it.
const MIN_FRAMES_BEFORE_JOIN: usize = 2;
/// Frames at each side of a hole whose times are checked against the
/// recording around them ([`drop_misplaced_edge_frames`]).
const EDGE_FRAMES: usize = 8;
/// Frames whose median says what the recording's clock reads at a place.
const CLOCK_FRAMES: usize = EDGE_FRAMES * 3;
/// The most that is left of a damaged directory behind a recording's end: more
/// can hold recording. The game writes one of two entries, 188 bytes.
const MAX_DIRECTORY_REST: usize = 4096;
/// The longest stretch taken for an old block of the recording written over a
/// later part of it ([`leave_out_old_blocks`]).
const MAX_OLD_BLOCK: usize = 4 * 1024 * 1024;
/// How far an edge frame's time may stray from its side of the hole.
const EDGE_TIME_SLACK_SECS: f32 = 1.0;

/// A stretch of the original file kept as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Segment {
    pub start: usize,
    pub stop: usize,
}

/// A hole between two kept segments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cut {
    /// Where the kept recording stops in the original file (after any damaged
    /// frames trimmed off).
    pub stop: usize,
    /// Where it resumes.
    pub resume: usize,
    /// The recording time of the last frame kept before the hole, seconds.
    pub time_before: f32,
    /// The recording time of the first frame kept after it.
    pub time_after: f32,
}

/// What [`bridge`] made of a file.
#[derive(Debug, Default)]
pub(crate) struct Bridged {
    /// The spliced demo; empty when no hole was found.
    pub bytes: Vec<u8>,
    pub cuts: Vec<Cut>,
    /// Frames dropped at the edges of holes for being damaged.
    pub edge_frames_dropped: usize,
    /// Bytes of the original's frame area kept.
    pub bytes_kept: usize,
    /// The original's frame area, the end that is missing from the file
    /// included.
    pub bytes_total: usize,
    /// What is kept holds another recording behind the first (`appenddemo`),
    /// which the one playback entry the splice has can't hold: the game would
    /// stop before it, or rush through it, as its clock starts over.
    pub other_recording: bool,
    /// The end of the recording was not reached: it never resumed after the
    /// last hole, or what follows that hole does not parse to its end.
    pub stopped_early: bool,
}

impl Bridged {
    /// The playback frames the result has to hold: those of the spliced demo
    /// up to the frame that ends its playback. What can follow is an entry
    /// HLAE's demo tools add.
    pub fn playback_frames(&self) -> usize {
        let end = frames_end(&self.bytes);
        let e0 = entry0_end(&self.bytes, end).unwrap_or(end);
        let starts = frame_starts(&self.bytes, e0, end).0;
        let first_end = starts.iter().position(|&at| self.bytes[at] == NEXT_SECTION);
        first_end.map_or(starts.len(), |at| at + 1)
    }
}

/// Why a demo cannot be bridged at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BridgeError {
    /// The signon (directory entry 0) does not walk: nothing to build on.
    NoSignon,
    /// The recording before the first hole never parses, or so little of it
    /// that what follows the hole could not be joined to it.
    NothingParses,
    Cancelled,
}

/// Parses `probe` and says whether it parsed. The parser is bounds-checked at
/// its read sites (#225), so damaged input is an `Err`, never a panic.
fn parses(probe: &[u8]) -> bool {
    dem::open_demo_from_bytes(probe).is_ok()
}

/// What the bridge needs from its caller.
pub(crate) struct BridgeHooks<'a> {
    /// Called with how far through the file the search is, 0.0 to 1.0.
    pub progress: &'a mut dyn FnMut(f32),
    pub is_cancelled: &'a dyn Fn() -> bool,
}

/// Finds every hole in `bytes` and splices the recording around them. A demo
/// whose frames walk to the end and whose directory reads has no hole: `cuts`
/// comes back empty and no bytes are built. One without its directory (cut
/// off before its end, #1983) is rebuilt with a new one whatever is left
/// after its last whole frame, and ends there.
pub(crate) fn bridge(bytes: &[u8], mut hooks: BridgeHooks) -> Result<Bridged, BridgeError> {
    let end = frames_end(bytes);
    let e0 = entry0_end(bytes, end).ok_or(BridgeError::NoSignon)?;
    let no_directory = super::lost_directory(bytes);
    let mut segments: Vec<Segment> = Vec::new();
    // What was cut off the end of each segment.
    let mut trims: Vec<Option<Trim>> = Vec::new();
    let mut pos = DEMO_HEADER_SIZE;
    let mut last_time = 0.0f32;
    let mut stopped_early = false;
    for hole in 0..=MAX_HOLES {
        if (hooks.is_cancelled)() {
            return Err(BridgeError::Cancelled);
        }
        (hooks.progress)(pos as f32 / end as f32);
        let (mut starts, break_at) = match no_directory {
            true => frames_before_directory(bytes, e0, pos, end),
            false => frame_starts(bytes, pos, end),
        };
        let all_there = !no_directory || is_all_there(bytes, e0, end, &starts, break_at);
        let reached_end = break_at >= end.saturating_sub(END_SLACK_BYTES);
        if hole == 0 && reached_end && !no_directory {
            return Ok(Bridged::default());
        }
        let cut = if reached_end {
            break_at
        } else {
            before_zeroed_frame(bytes, e0, &mut starts, break_at)
        };
        // Whether this stretch is kept up to where its frames stop.
        let mut kept_whole = starts.is_empty();
        if !starts.is_empty() {
            let stretch = Segment {
                start: pos,
                stop: cut,
            };
            let trimmed = trim_to_parse(bytes, e0, stretch, &starts, &mut hooks);
            if (hooks.is_cancelled)() {
                return Err(BridgeError::Cancelled);
            }
            match trimmed {
                Some(seg) => {
                    kept_whole = seg.stop == cut;
                    segments.push(seg);
                    trims.push(Trim::of(e0, &starts, seg, cut));
                    // The median of the kept frames' last times, never the
                    // last frame's own: a frame the damage reached can be
                    // stamped far ahead of the recording, and the resume
                    // search would then skip every honest frame before it.
                    if let Some(t) = time_at_end(bytes, seg.start, seg.stop).filter(|t| *t > 0.0) {
                        last_time = t;
                    }
                }
                None if segments.is_empty() => return Err(BridgeError::NothingParses),
                // A stretch after a hole that never parses is dropped.
                None => {}
            }
        }
        if reached_end {
            // The repair ends before the recording does: the file was cut
            // off, or the end of the last stretch does not parse (or none of
            // it does), which no cut lists.
            stopped_early = !(kept_whole && all_there);
            break;
        }
        if hole == MAX_HOLES {
            stopped_early = true;
            break;
        }
        match next_resume(bytes, e0, break_at + 1, end, last_time, &mut hooks) {
            Some(next) => pos = next,
            None if (hooks.is_cancelled)() => return Err(BridgeError::Cancelled),
            None => {
                // What doesn't read can be what is left of the directory.
                stopped_early = !(kept_whole && no_directory && all_there);
                break;
            }
        }
    }
    if let ([only], [Some(_)]) = (&segments[..], &trims[..])
        && playback_network_frames(bytes, e0, *only).len() < MIN_FRAMES_BEFORE_JOIN
    {
        return Err(BridgeError::NothingParses);
    }
    let other_recording = leave_out_old_blocks(bytes, e0, &mut segments, &mut trims);
    make_room_for_joins(bytes, e0, &mut segments, &trims)?;
    let (frames, edge_frames_dropped) = drop_misplaced_edge_frames(bytes, e0, &segments);
    let cuts = cuts_between(bytes, &segments, &frames);
    let bytes_kept =
        frames.iter().map(|s| s.stop - s.start).sum::<usize>() - (e0 - DEMO_HEADER_SIZE);
    Ok(Bridged {
        bytes: assemble(bytes, e0, &frames),
        cuts,
        edge_frames_dropped,
        bytes_kept,
        bytes_total: match stopped_early {
            true => recording_end(bytes, end) - e0,
            false => end - e0,
        },
        stopped_early,
        other_recording: entries(bytes).iter().filter(|e| e.is_playback()).count() > 1
            || other_recording
            || clock_starts_over(bytes, e0, &frames),
    })
}

/// The frames of a demo that lost its directory from `start` up to where they
/// stop, as [`frame_starts`] has them, less a directory at their end that
/// doesn't read: its entry count, 1 to a few, passes for a frame's type, with
/// the zeros after it for a time of 0 s, right behind the frame that ends the
/// playback.
pub(super) fn frames_before_directory(
    bytes: &[u8],
    e0: usize,
    start: usize,
    end: usize,
) -> (Vec<usize>, usize) {
    let (mut starts, stop) = frame_starts(bytes, start, end);
    let is_directory = |&at: &usize| {
        at >= e0 && follows_a_section_end(bytes, at) && frame_time(bytes, at) == Some(0.0)
    };
    match starts.pop_if(|at| is_directory(at)) {
        Some(directory) => (starts, directory),
        None => (starts, stop),
    }
}

/// Whether the recording of a demo that lost its directory is all there: its
/// frames, `starts`, stop at `stop` because it ended, not at damage. The frame
/// that closes it is the last of them, or the last thing in a file whose rest is
/// zeros, some of them its own. What follows it is then what is left of the
/// directory: little, and none of it a frame of the time the recording was at.
pub(super) fn is_all_there(
    bytes: &[u8],
    e0: usize,
    end: usize,
    starts: &[usize],
    stop: usize,
) -> bool {
    if directory_at_end(bytes) == Some(end) {
        return stop + END_SLACK_BYTES >= end;
    }
    let is_section_end = |at: usize| at >= e0 && bytes.get(at) == Some(&NEXT_SECTION);
    let rest_at = (stop + FRAME_HEADER_SIZE).min(bytes.len());
    if is_section_end(stop) && only_zeros_from(bytes, rest_at) {
        return true;
    }
    let timed = |&&at: &&usize| bytes[at] != NEXT_SECTION && bytes[at] != u8::MAX;
    let last_time = (starts.iter().rev().find(timed)).and_then(|&at| frame_time(bytes, at));
    let goes_on = |at: usize| {
        frame_end(bytes, at, end).is_some()
            && bytes[at] != u8::MAX
            && (frame_time(bytes, at).zip(last_time))
                .is_some_and(|(time, last)| (time - last).abs() < EDGE_TIME_SLACK_SECS)
    };
    starts.last().is_some_and(|&last| is_section_end(last))
        && end.saturating_sub(stop) <= MAX_DIRECTORY_REST
        && !(stop..end).any(goes_on)
}

/// Leaves out the segments where the clock steps back over a hole and a later
/// one brings it past where it was: an old block of the recording, written over
/// a part of it. Answers whether the clock stepped back for good, which only
/// another recording's does. Told by the frames on both sides of a hole, so no
/// damaged time decides it.
fn leave_out_old_blocks(
    bytes: &[u8],
    e0: usize,
    segments: &mut Vec<Segment>,
    trims: &mut Vec<Option<Trim>>,
) -> bool {
    let clocks = |seg: &Segment| {
        let frames = timed_frames(bytes, after_signon(e0, seg));
        let first: Vec<&TimedFrame> = frames.iter().take(CLOCK_FRAMES).collect();
        let last: Vec<&TimedFrame> = frames.iter().rev().take(CLOCK_FRAMES).collect();
        (median_time(&first).zip(median_time(&last))).filter(|_| frames.len() >= EDGE_FRAMES)
    };
    // Where each segment's clock starts and ends.
    let mut times: Vec<Option<(f32, f32)>> = segments.iter().map(clocks).collect();
    let mut reached: Option<f32> = None;
    let mut i = 0;
    while i < segments.len() {
        let Some((first, last)) = times[i] else {
            i += 1;
            continue;
        };
        if let Some(reached) = reached
            && first < reached - EDGE_TIME_SLACK_SECS
        {
            let goes_on = |t: &Option<(f32, f32)>| {
                t.is_some_and(|(first, _)| first >= reached - EDGE_TIME_SLACK_SECS)
            };
            let Some(after) = times[i..].iter().position(goes_on).map(|n| i + n) else {
                return true;
            };
            let block: usize = segments[i..after].iter().map(|s| s.stop - s.start).sum();
            if block > MAX_OLD_BLOCK {
                return true;
            }
            segments.drain(i..after);
            trims.drain(i..after);
            times.drain(i..after);
            continue;
        }
        reached = Some(last);
        i += 1;
    }
    false
}

/// `seg` without what of it is in the signon, which ends at `e0`.
fn after_signon(e0: usize, seg: &Segment) -> Segment {
    Segment {
        start: seg.start.max(e0),
        stop: seg.stop.max(e0),
    }
}

/// Whether the clock starts over behind a section end past the signon in the
/// kept `pieces`, where only another recording's can. Told as
/// [`leave_out_old_blocks`] tells it.
fn clock_starts_over(bytes: &[u8], e0: usize, pieces: &[Segment]) -> bool {
    let frames: Vec<TimedFrame> = (pieces.iter())
        .flat_map(|piece| timed_frames(bytes, after_signon(e0, piece)))
        .collect();
    let mut section_ends = (pieces.iter())
        .flat_map(|piece| stray_section_ends(bytes, &[], e0, after_signon(e0, piece)));
    section_ends.any(|at| {
        let (before, after) = frames.split_at(frames.partition_point(|f| f.start < at));
        let before: Vec<&TimedFrame> = before.iter().rev().take(CLOCK_FRAMES).collect();
        let after: Vec<&TimedFrame> = after.iter().take(CLOCK_FRAMES).collect();
        before.len() >= EDGE_FRAMES
            && after.len() == CLOCK_FRAMES
            && (median_time(&before).zip(median_time(&after)))
                .is_some_and(|(before, after)| after < before - EDGE_TIME_SLACK_SECS)
    })
}

/// Where the whole recording ended: past `end`, where the file's frames do,
/// when its end is missing ([`super::missing_end`]).
fn recording_end(bytes: &[u8], end: usize) -> usize {
    dod::le::u32_at(bytes, DIRECTORY_OFFSET_POS)
        .filter(|_| super::missing_end(bytes))
        .map_or(end, |offset| end.max(offset as usize))
}

/// Where to cut a stretch whose frames `starts` stop at `break_at`: there, or
/// before its last frame when the gap is zeros and that frame ends in them. The
/// zeros can start anywhere in it: it keeps its header, reads with a body half
/// of zeros, and everything after the gap was then judged against it.
fn before_zeroed_frame(bytes: &[u8], e0: usize, starts: &mut Vec<usize>, break_at: usize) -> usize {
    let gap_is_zeros = (bytes.get(break_at..)).is_some_and(dem::demo_parser::is_zero_frame_header);
    match starts.last() {
        Some(&last) if gap_is_zeros && last > e0 && bytes[break_at - 1] == 0 => {
            starts.pop();
            last
        }
        _ => break_at,
    }
}

/// The frames of `seg` past the signon that end a directory entry the
/// original doesn't have: damage, or the end [`assemble`] writes anew. The
/// parser and the game stop at the first one, so they are left out.
fn stray_section_ends(bytes: &[u8], listed: &[Entry], e0: usize, seg: Segment) -> Vec<usize> {
    let mut starts = frame_starts(bytes, seg.start.max(e0), seg.stop).0;
    starts.retain(|&at| {
        bytes[at] == NEXT_SECTION && !listed.iter().any(|e| e.start == at + FRAME_HEADER_SIZE)
    });
    starts
}

/// The first offset at or after `from` where the recording plausibly resumes:
/// a run of real-looking frames, no earlier in time than `after_time`, that
/// parses. Shape alone is not enough: on `m3_h2` the first shape-plausible
/// offset is one the parser rejects, and only the third is real.
fn next_resume(
    bytes: &[u8],
    e0: usize,
    from: usize,
    end: usize,
    after_time: f32,
    hooks: &mut BridgeHooks,
) -> Option<usize> {
    const QUICK_FRAMES: usize = 400;
    // How often the byte-by-byte search reports and checks for a cancel.
    const REPORT_EVERY_BYTES: usize = 65_536;
    for scan in from..end {
        if scan % REPORT_EVERY_BYTES == 0 {
            if (hooks.is_cancelled)() {
                return None;
            }
            (hooks.progress)(scan as f32 / end as f32);
        }
        if frame_type(bytes, scan).is_none()
            || frame_time(bytes, scan).is_none_or(|t| t < after_time)
        {
            continue;
        }
        let quick = walk(bytes, scan, end, QUICK_FRAMES);
        if quick.frames < QUICK_FRAMES || quick.swallows > 0 || quick.backwards > 2 {
            continue;
        }
        let run: Run = walk(bytes, scan, end, MIN_RUN_FRAMES * 4);
        if !run.is_plausible() {
            continue;
        }
        let probe = probe_demo(
            bytes,
            e0,
            Segment {
                start: scan,
                stop: run.cut,
            },
        );
        // Each parse is a few milliseconds and `m3_h1-1` needs 2,675 of them
        // at one hole, so a cancel is checked before each.
        if (hooks.is_cancelled)() {
            return None;
        }
        if parses(&probe) {
            return Some(scan);
        }
    }
    None
}

/// Cuts `seg` (`starts`: its frames) right before its first frame that does not
/// parse, wherever in it that is: a frame can keep its header while its
/// messages are damaged, so a segment can walk perfectly and still not parse.
/// Two parses, one that finds the frame and one that confirms what is left;
/// the progress moves with both. `None` when nothing is left (past the signon,
/// which the segment that holds it always keeps whole), or once cancelled.
fn trim_to_parse(
    bytes: &[u8],
    e0: usize,
    seg: Segment,
    starts: &[usize],
    hooks: &mut BridgeHooks,
) -> Option<Segment> {
    let end = frames_end(bytes);
    let least_kept = if seg.start == DEMO_HEADER_SIZE {
        e0
    } else {
        seg.start + 1
    };
    let mut kept = seg;
    for _ in 0..MAX_TRIMS {
        // Each parse moves the bar half of what it reads, so the two together
        // end where the kept part does.
        let from = seg.start;
        let mut report = |read_by_both: usize| {
            (hooks.progress)((from + read_by_both / 2) as f32 / end as f32);
        };
        let Some(unread) = first_unread(bytes, e0, kept, &mut |at| report(at - from)) else {
            return Some(kept);
        };
        if (hooks.is_cancelled)() {
            return None;
        }
        // The start of the frame it is in, should the parser and the walk
        // ever disagree about where frames start.
        let frames_before = starts.partition_point(|start| *start <= unread);
        kept.stop = starts[frames_before.checked_sub(1)?].min(kept.stop);
        if kept.stop < least_kept {
            return None;
        }
        let first_read = kept.stop - from;
        let confirmed = dem::open_demo_from_bytes_with_progress(
            &probe_demo(bytes, e0, kept),
            &mut |read, _| report(first_read + file_offset(e0, kept, &[], read) - from),
        )
        .is_ok();
        if (hooks.is_cancelled)() {
            return None;
        }
        if confirmed {
            return Some(kept);
        }
    }
    None
}

/// Where the first frame of `seg` that does not parse starts in the file, or
/// `None` when all of it parses. One tolerant parse, which reports where in
/// the file it has read to.
fn first_unread(
    bytes: &[u8],
    e0: usize,
    seg: Segment,
    progress: &mut dyn FnMut(usize),
) -> Option<usize> {
    let probe = probe_demo(bytes, e0, seg);
    let left_out = stray_section_ends(bytes, &entries(bytes), e0, seg);
    let mut on_bytes = |read: usize, _: usize| progress(file_offset(e0, seg, &left_out, read));
    match dem::open_demo_from_bytes_tolerant_with_progress(&probe, &mut on_bytes) {
        Ok((_, None)) => None,
        Ok((_, Some(damage))) => Some(file_offset(e0, seg, &left_out, damage.byte_offset)),
        // Not one frame parses.
        Err(_) => Some(seg.start),
    }
}

/// Where in the file the byte at `probe_offset` of `seg`'s [`probe_demo`] is:
/// within `seg`, its start for a byte of the signon put in front of it.
/// `left_out` are the frames of `seg` that the probe is built without
/// ([`stray_section_ends`]).
fn file_offset(e0: usize, seg: Segment, left_out: &[usize], probe_offset: usize) -> usize {
    let mut at = if seg.start == DEMO_HEADER_SIZE {
        probe_offset
    } else {
        seg.start + probe_offset.saturating_sub(e0)
    };
    for &frame in left_out {
        if frame <= at {
            at += FRAME_HEADER_SIZE;
        }
    }
    at.clamp(seg.start, seg.stop)
}

/// The frames cut off the end of a segment by [`trim_to_parse`].
#[derive(Clone, Copy, Debug)]
struct Trim {
    /// Where the segment would stop had its last 1, 2, 4 ... frames been left
    /// out until it parsed, up to [`MAX_DOUBLED_TRIM_FRAMES`], which is how
    /// repairs found the cut before they looked for the damaged frame itself.
    /// `None` where that found nothing to keep.
    doubled_stop: Option<usize>,
}

impl Trim {
    /// The cut that left `seg` of the stretch whose frames are `starts` and
    /// stop at `cut`, or `None` when all of it was kept.
    fn of(e0: usize, starts: &[usize], seg: Segment, cut: usize) -> Option<Trim> {
        let trimmed = starts.len() - starts.partition_point(|at| *at < seg.stop);
        let doubled = trimmed.next_power_of_two();
        let least_kept = if seg.start == DEMO_HEADER_SIZE {
            e0
        } else {
            seg.start + 1
        };
        (seg.stop < cut).then(|| Trim {
            doubled_stop: starts
                .len()
                .checked_sub(doubled)
                .filter(|_| doubled <= MAX_DOUBLED_TRIM_FRAMES)
                .map(|at| starts[at])
                .filter(|stop| *stop >= least_kept),
        })
    }

    /// Whether the segment is kept only because the exact cut found it: then
    /// the holes next to it must get their joins, whatever that costs.
    fn needs_join(self) -> bool {
        self.doubled_stop.is_none()
    }
}

/// The network frames of `seg` after the signon, each with its
/// `incoming_sequence`.
fn playback_network_frames(bytes: &[u8], e0: usize, seg: Segment) -> Vec<(usize, i32)> {
    frame_starts(bytes, seg.start.max(e0), seg.stop)
        .0
        .into_iter()
        .filter_map(|at| Some((at, incoming_sequence(bytes, at)?)))
        .collect()
}

/// Widens the holes next to a cut that [`super::joins`] would not see. A join
/// gets its entity snapshot only where the packet sequence jumps by more than
/// [`JOIN_SEQUENCE_JUMP`]; without one the packets after the hole build on a
/// snapshot from before it, and no check of the result sees that. So the
/// recording before the hole ends a few packets earlier, though no earlier
/// than [`Trim::doubled_stop`], or, where the join is a must
/// ([`Trim::needs_join`]), the recording after it starts that much later. Too
/// little before the hole to join anything to is then an error.
///
/// A small hole between segments that parse whole stays as it is.
fn make_room_for_joins(
    bytes: &[u8],
    e0: usize,
    segments: &mut [Segment],
    trims: &[Option<Trim>],
) -> Result<(), BridgeError> {
    let jumps =
        |before: i32, after: i32| (i64::from(after) - i64::from(before)).abs() > JOIN_SEQUENCE_JUMP;
    for i in 1..segments.len() {
        let needs_join = [trims[i - 1], trims[i]]
            .into_iter()
            .flatten()
            .any(Trim::needs_join);
        if trims[i - 1].is_none() && !needs_join {
            continue;
        }
        // Not the frames the damage reached: the junk sequence of one at the
        // hole's edge would pass for a jump, and it is left out afterwards.
        let (kept, _) = drop_misplaced_edge_frames(bytes, e0, &segments[i - 1..=i]);
        let packets_of = |seg: Segment| -> Vec<(usize, i32)> {
            kept.iter()
                .filter(|piece| piece.start >= seg.start && piece.stop <= seg.stop)
                .flat_map(|piece| playback_network_frames(bytes, e0, *piece))
                .collect()
        };
        let before = packets_of(segments[i - 1]);
        let after = packets_of(segments[i]);
        let earliest_stop =
            trims[i - 1].map_or(segments[i - 1].stop, |trim| trim.doubled_stop.unwrap_or(e0));
        if before.len() < MIN_FRAMES_BEFORE_JOIN {
            if needs_join {
                return Err(BridgeError::NothingParses);
            }
            // No join, rather than one that can't work.
            if let Some(&(only, _)) = before.first() {
                segments[i - 1].stop = only.max(earliest_stop).min(segments[i - 1].stop);
            }
            continue;
        }
        let (Some(&(_, last)), Some(&(_, first))) = (before.last(), after.first()) else {
            continue;
        };
        if jumps(last, first) {
            continue;
        }
        // The first packet too close to the hole, after the last that is far
        // enough from it, with enough packets left before it for a join.
        let stop = before
            .windows(2)
            .skip(MIN_FRAMES_BEFORE_JOIN - 1)
            .rev()
            .find(|pair| jumps(pair[0].1, first))
            .map(|pair| pair[1].0)
            .filter(|stop| *stop >= earliest_stop);
        if let Some(stop) = stop {
            segments[i - 1].stop = stop;
        } else if needs_join
            && let Some((at, _)) = after.iter().find(|(_, sequence)| jumps(last, *sequence))
        {
            segments[i].start = *at;
        }
    }
    Ok(())
}

/// A demo of one segment for a parse check: entry 0 then the segment. The
/// first segment already holds entry 0; every later one needs it in front, or
/// there are no delta descriptions to decode against.
fn probe_demo(bytes: &[u8], e0: usize, seg: Segment) -> Vec<u8> {
    let signon = Segment {
        start: DEMO_HEADER_SIZE,
        stop: e0,
    };
    if seg.start == DEMO_HEADER_SIZE {
        assemble(bytes, e0, &[seg])
    } else {
        assemble(bytes, e0, &[signon, seg])
    }
}

/// The segments with the damaged frames at the edges of each hole left out:
/// a frame within [`EDGE_FRAMES`] of a hole whose time is out of line with
/// its own side of the hole. Such a frame is a header the damage reached:
/// a `Sound` frame stamped 0.000 s at `m1_h2`'s first hole, a client-data
/// frame stamped 2031 s at its third (512 s past the frames around it), and
/// at `m3_h1-1`'s third a network frame stamped 877 s among frames at 893 s
/// whose `incoming_sequence` is 2^17 too high, which read as two more joins.
/// The engine plays frames in file order and waits for each one's time, so a
/// frame stamped far ahead holds playback there (#15). The signon (before
/// `e0`) is never judged: its frames' times spread over the seconds the map
/// took to load, and the directory's first entry must end exactly at `e0`.
/// Returns the pieces to keep and how many frames were left out.
fn drop_misplaced_edge_frames(
    bytes: &[u8],
    e0: usize,
    segments: &[Segment],
) -> (Vec<Segment>, usize) {
    let mut drop_at: Vec<(usize, usize)> = Vec::new();
    let mut misplaced = |side: &[&TimedFrame], edge: &[&TimedFrame]| {
        let Some(reference) = median_time(side) else {
            return;
        };
        for f in edge {
            // In the first second of play a time near zero is in line, but one
            // this near and not zero is another field read as a time.
            if (f.time - reference).abs() > EDGE_TIME_SLACK_SECS || is_no_time(f.time) {
                drop_at.push((f.start, f.stop));
            }
        }
    };
    for pair in segments.windows(2) {
        let before = timed_frames(bytes, pair[0]);
        let after = timed_frames(bytes, pair[1]);
        let before_side: Vec<&TimedFrame> = before
            .iter()
            .rev()
            .take_while(|f| f.start >= e0)
            .take(EDGE_FRAMES * 3)
            .collect();
        let after_side: Vec<&TimedFrame> = after.iter().take(EDGE_FRAMES * 3).collect();
        misplaced(
            &before_side,
            &before_side[..EDGE_FRAMES.min(before_side.len())],
        );
        misplaced(
            &after_side,
            &after_side[..EDGE_FRAMES.min(after_side.len())],
        );
    }
    drop_at.sort_unstable();
    let mut kept = Vec::with_capacity(segments.len() + drop_at.len());
    for seg in segments {
        let mut start = seg.start;
        for &(from, to) in drop_at
            .iter()
            .filter(|(f, _)| *f >= seg.start && *f < seg.stop)
        {
            if from > start {
                kept.push(Segment { start, stop: from });
            }
            start = to;
        }
        if start < seg.stop {
            kept.push(Segment {
                start,
                stop: seg.stop,
            });
        }
    }
    (kept, drop_at.len())
}

/// Whether no clock ever reads `time`: closer to 0 than any frame rate gets,
/// yet not 0.
fn is_no_time(time: f32) -> bool {
    time != 0.0 && time.abs() < f32::EPSILON
}

/// The holes between `segments`, timed by the frames kept around each one
/// (`pieces`: the segments less the damaged edge frames).
fn cuts_between(bytes: &[u8], segments: &[Segment], pieces: &[Segment]) -> Vec<Cut> {
    let frames_of = |seg: &Segment| -> Vec<TimedFrame> {
        pieces
            .iter()
            .filter(|p| p.start >= seg.start && p.stop <= seg.stop)
            .flat_map(|p| timed_frames(bytes, *p))
            .collect()
    };
    segments
        .windows(2)
        .map(|pair| Cut {
            stop: pair[0].stop,
            resume: pair[1].start,
            time_before: frames_of(&pair[0]).last().map_or(0.0, |f| f.time),
            time_after: frames_of(&pair[1]).first().map_or(0.0, |f| f.time),
        })
        .collect()
}

/// The recording time where the frames from `start` to `stop` end: the
/// median of the last few, so a damaged frame right before a hole (stamped
/// 0.000 s at `m1_h2`'s first) doesn't speak for the rest.
pub(crate) fn time_at_end(bytes: &[u8], start: usize, stop: usize) -> Option<f32> {
    let frames = timed_frames(bytes, Segment { start, stop });
    let last: Vec<&TimedFrame> = frames.iter().rev().take(EDGE_FRAMES * 3).collect();
    median_time(&last)
}

/// The median of the frames' times: what a side of a hole reads, whatever a
/// few damaged frames among them say.
fn median_time(frames: &[&TimedFrame]) -> Option<f32> {
    let mut times: Vec<f32> = frames.iter().map(|f| f.time).collect();
    times.sort_by(f32::total_cmp);
    times.get(times.len() / 2).copied()
}

/// One frame's place and time, from its header.
struct TimedFrame {
    start: usize,
    stop: usize,
    time: f32,
}

/// The frames of `seg` that carry a time (not section ends).
fn timed_frames(bytes: &[u8], seg: Segment) -> Vec<TimedFrame> {
    let mut frames = Vec::new();
    let mut pos = seg.start;
    while let Some(next) = frame_end(bytes, pos, seg.stop) {
        let t = bytes[pos];
        if t != NEXT_SECTION && t != 255 {
            frames.push(TimedFrame {
                start: pos,
                stop: next,
                time: frame_time(bytes, pos).unwrap_or(0.0),
            });
        }
        pos = next;
    }
    frames
}

/// Splices `segments` behind the original file header and wraps them in a
/// two-entry directory. The first segment always starts with entry 0 (the
/// signon), which ends at `e0`. Section ends the original's directory doesn't
/// know are left out ([`stray_section_ends`]).
fn assemble(bytes: &[u8], e0: usize, segments: &[Segment]) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(segments.iter().map(|s| s.stop - s.start).sum::<usize>() + 1024);
    out.extend_from_slice(&bytes[..DEMO_HEADER_SIZE]);
    let listed = entries(bytes);
    for s in segments {
        let mut from = s.start;
        for at in stray_section_ends(bytes, &listed, e0, *s) {
            out.extend_from_slice(&bytes[from..at]);
            from = at + FRAME_HEADER_SIZE;
        }
        out.extend_from_slice(&bytes[from..s.stop]);
    }
    // The playback entry's closing NextSection frame: type, time, ordinal.
    out.push(NEXT_SECTION);
    out.extend_from_slice(&0f32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    let dir = out.len();
    out.extend_from_slice(&2i32.to_le_bytes());
    let entry = |out: &mut Vec<u8>, type_: i32, name: &str, offset: usize, length: usize| {
        out.extend_from_slice(&type_.to_le_bytes());
        let mut description = [0u8; 64];
        for (d, c) in description.iter_mut().zip(name.bytes().take(63)) {
            *d = c;
        }
        out.extend_from_slice(&description);
        out.extend_from_slice(&0i32.to_le_bytes()); // flags
        out.extend_from_slice(&(-1i32).to_le_bytes()); // cd track
        out.extend_from_slice(&0f32.to_le_bytes()); // track time
        out.extend_from_slice(&0i32.to_le_bytes()); // frame count
        out.extend_from_slice(&(offset as i32).to_le_bytes());
        out.extend_from_slice(&(length as i32).to_le_bytes());
    };
    entry(
        &mut out,
        0,
        "LOADING",
        DEMO_HEADER_SIZE,
        e0 - DEMO_HEADER_SIZE,
    );
    entry(&mut out, 1, "Playback", e0, dir - e0);
    out[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].copy_from_slice(&(dir as i32).to_le_bytes());
    out
}
