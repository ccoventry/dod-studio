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

use std::collections::BTreeSet;

use super::frame_walk::{
    DEMO_HEADER_SIZE, DIRECTORY_OFFSET_POS, MIN_RUN_FRAMES, NEXT_SECTION, Run, entry0_end,
    frame_end, frame_starts, frame_time, frame_type, frames_end, incoming_sequence, walk,
    walk_reaches,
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
/// Fewer playback frames than this, a fraction of a second, is no recording:
/// a file damaged where playback starts, with nothing after it that reads.
const MIN_PLAYBACK_FRAMES: usize = 100;
/// Frames at each side of a hole whose times are checked against the
/// recording around them ([`drop_misplaced_edge_frames`]).
const EDGE_FRAMES: usize = 8;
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
    /// The original's frame area.
    pub bytes_total: usize,
    /// The end of the recording was not reached: it never resumed after the
    /// last hole, or what follows that hole does not parse to its end.
    pub stopped_early: bool,
}

/// Why a demo cannot be bridged at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BridgeError {
    /// The signon (directory entry 0) does not walk: nothing to build on.
    NoSignon,
    /// The recording before the first hole never parses, or next to none of
    /// it does and nothing after it is found.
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
    let mut pos = DEMO_HEADER_SIZE;
    let mut last_time = 0.0f32;
    let mut stopped_early = false;
    for hole in 0..=MAX_HOLES {
        if (hooks.is_cancelled)() {
            return Err(BridgeError::Cancelled);
        }
        (hooks.progress)(pos as f32 / end as f32);
        let (starts, cut) = frame_starts(bytes, pos, end);
        let reached_end = cut >= end.saturating_sub(END_SLACK_BYTES);
        if hole == 0 && reached_end && !no_directory {
            return Ok(Bridged::default());
        }
        // Where this stretch is kept up to: where its frames stop, unless
        // something in it does not parse.
        let mut kept_to = cut;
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
                    kept_to = seg.stop;
                    segments.push(seg);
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
                None => kept_to = pos,
            }
        }
        if reached_end && kept_to == cut {
            // Without a directory the file was cut off, which no cut lists.
            stopped_early = no_directory;
            break;
        }
        if hole == MAX_HOLES {
            stopped_early = true;
            break;
        }
        let from = resume_search_start(bytes, &starts, kept_to, cut);
        match next_resume(bytes, e0, from, end, last_time, &mut hooks) {
            Some(next) => pos = next,
            None if (hooks.is_cancelled)() => return Err(BridgeError::Cancelled),
            // The repair ends before the recording does, which no cut lists.
            None => {
                stopped_early = true;
                break;
            }
        }
    }
    let playback_frames: usize = segments
        .iter()
        .flat_map(|seg| timed_frames(bytes, *seg))
        .filter(|frame| frame.start >= e0)
        .count();
    if playback_frames < MIN_PLAYBACK_FRAMES {
        return Err(BridgeError::NothingParses);
    }
    let (frames, edge_frames_dropped) = drop_misplaced_edge_frames(bytes, e0, &segments);
    let cuts = cuts_between(bytes, &segments, &frames);
    let bytes_kept =
        frames.iter().map(|s| s.stop - s.start).sum::<usize>() - (e0 - DEMO_HEADER_SIZE);
    Ok(Bridged {
        bytes: assemble(bytes, e0, &frames),
        cuts,
        edge_frames_dropped,
        bytes_kept,
        bytes_total: end - e0,
        stopped_early,
    })
}

/// Where to look for the recording after a stretch whose frames stop at `cut`
/// (`starts`: its frames) and which is kept up to `kept_to`. With nothing
/// trimmed that is past the byte no frame starts at. After a trim the frames
/// may read again as soon as the damaged one is over, but a join gets its
/// entity snapshot only where the server's packet sequence jumps
/// ([`super::joins`]). Resumed any sooner, the packets that build on a lost one
/// would build on an older snapshot instead, and no check sees that. So the
/// search starts where the sequence has moved on far enough: a second later at
/// 100 packets a second, 3 to 4 at the 30 of `ci_fixture.dem`.
fn resume_search_start(bytes: &[u8], starts: &[usize], kept_to: usize, cut: usize) -> usize {
    let mut previous = None;
    let mut advanced = 0;
    for &at in &starts[starts.partition_point(|start| *start < kept_to)..] {
        let Some(sequence) = incoming_sequence(bytes, at) else {
            continue;
        };
        // Steps of one are counted, not the numbers compared: a damaged
        // header's number is anything at all.
        if previous.is_some_and(|p: i32| p.checked_add(1) == Some(sequence)) {
            advanced += 1;
            if advanced > JOIN_SEQUENCE_JUMP {
                return at;
            }
        }
        previous = Some(sequence);
    }
    cut + 1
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
    // The run a candidate is judged on.
    const RUN_FRAMES: usize = MIN_RUN_FRAMES * 4;
    // How often the byte-by-byte search reports and checks for a cancel.
    const REPORT_EVERY_BYTES: usize = 65_536;
    // The frames of earlier runs that lead to one that does not parse: a run
    // that comes to any of them fails there too, so it isn't parsed.
    let mut dead_end: BTreeSet<usize> = BTreeSet::new();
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
        if walk_reaches(bytes, scan, &dead_end) {
            continue;
        }
        let run: Run = walk(bytes, scan, end, RUN_FRAMES);
        if !run.is_plausible() {
            continue;
        }
        let candidate = Segment {
            start: scan,
            stop: run.cut,
        };
        // Each parse is a few milliseconds and `m3_h1-1` needs 2,675 of them
        // at one hole, so a cancel is checked before each.
        if (hooks.is_cancelled)() {
            return None;
        }
        let Some(unread) = first_unread(bytes, e0, candidate, &mut |_| {}) else {
            return Some(scan);
        };
        // Only a frame that fails on its own too: after a false start the
        // parser may refuse one that is fine. No later run comes to the first
        // frame of this one, so that needs no check.
        let alone = frame_end(bytes, unread, end).map(|stop| Segment {
            start: unread,
            stop,
        });
        if unread > scan && alone.is_some_and(|frame| !parses(&probe_demo(bytes, e0, frame))) {
            dead_end.extend(frame_starts(bytes, scan, unread).0);
            dead_end.insert(unread);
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
            &mut |read, _| report(first_read + file_offset(e0, kept, read) - from),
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
    let mut on_bytes = |read: usize, _: usize| progress(file_offset(e0, seg, read));
    match dem::open_demo_from_bytes_tolerant_with_progress(&probe, &mut on_bytes) {
        Ok((_, None)) => None,
        Ok((_, Some(damage))) => Some(file_offset(e0, seg, damage.byte_offset)),
        // Not one frame parses.
        Err(_) => Some(seg.start),
    }
}

/// Where in the file the byte at `probe_offset` of `seg`'s [`probe_demo`] is:
/// within `seg`, its start for a byte of the signon put in front of it.
fn file_offset(e0: usize, seg: Segment, probe_offset: usize) -> usize {
    let at = if seg.start == DEMO_HEADER_SIZE {
        probe_offset
    } else {
        seg.start + probe_offset.saturating_sub(e0)
    };
    at.clamp(seg.start, seg.stop)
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
            if (f.time - reference).abs() > EDGE_TIME_SLACK_SECS {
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
/// signon), which ends at `e0`.
fn assemble(bytes: &[u8], e0: usize, segments: &[Segment]) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(segments.iter().map(|s| s.stop - s.start).sum::<usize>() + 1024);
    out.extend_from_slice(&bytes[..DEMO_HEADER_SIZE]);
    for s in segments {
        out.extend_from_slice(&bytes[s.start..s.stop]);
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
