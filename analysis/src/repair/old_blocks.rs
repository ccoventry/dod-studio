//! Old blocks of a recording written over another part of it (a file put
//! together again by a recovery tool, or a copy that went wrong), told from a
//! second recording joined behind the first (`appenddemo`). Both make the
//! clock step back; a copy's frames are in the file twice, and a directory that
//! lists one recording rules out a second.

use std::collections::HashSet;

use super::bridge::{Segment, TimedFrame, median_time, timed_frames};
use super::directory::{entries, follows_a_section_end};

/// The longest stretch taken for an old block.
const MAX_OLD_BLOCK: usize = 4 * 1024 * 1024;
/// Frames whose median says what the recording's clock reads at a place, so
/// that a few damaged times don't.
const CLOCK_FRAMES: usize = 24;
/// The fewest frames whose median is believed.
const LEAST_CLOCK_FRAMES: usize = 8;
/// How far back a clock has to step to count.
const CLOCK_SLACK_SECS: f32 = 1.0;

/// What [`leave_out_old_blocks`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ClockCheck {
    /// The clock starts over over a hole or behind a section end, and not in a
    /// copy: another recording, or one too damaged to tell.
    pub starts_over: bool,
    /// The last part of the segments was an old block.
    pub end_left_out: bool,
}

/// A stretch of a segment over which the clock runs on.
struct Piece {
    seg: Segment,
    /// Which of the segments it is part of.
    of: usize,
    /// Where its clock starts and ends; `None` for too few frames to tell.
    clock: Option<(f32, f32)>,
}

impl Piece {
    fn len(&self) -> usize {
        self.seg.stop - self.seg.start
    }
}

/// Leaves the old blocks of the recording out of `segments` (and out of
/// `trims`, one for each), so that its clock never steps back. What the clock
/// keeps running through longest is the recording; the rest goes only when its
/// frames are in what is kept as well. Otherwise the segments stay as they are,
/// and the answer says whether the clock starts over in them.
pub(super) fn leave_out_old_blocks<T: Copy>(
    bytes: &[u8],
    e0: usize,
    segments: &mut Vec<Segment>,
    trims: &mut Vec<Option<T>>,
) -> ClockCheck {
    let pieces: Vec<Piece> = (segments.iter().enumerate())
        .flat_map(|(of, seg)| pieces_of(bytes, e0, of, *seg))
        .collect();
    let keep = longest_run(&pieces);
    if keep.iter().all(|&kept| kept) {
        return ClockCheck::default();
    }
    if !are_old_blocks(bytes, e0, &pieces, &keep) {
        return ClockCheck {
            starts_over: starts_over(bytes, &pieces),
            end_left_out: false,
        };
    }
    let whole = std::mem::take(segments);
    let trimmed = std::mem::take(trims);
    let mut last_of = None;
    for piece in pieces
        .iter()
        .zip(&keep)
        .filter_map(|(p, &kept)| kept.then_some(p))
    {
        // A trim is at the end of the whole segment.
        let trim = trimmed[piece.of].filter(|_| piece.seg.stop == whole[piece.of].stop);
        match (segments.last_mut(), trims.last_mut()) {
            (Some(seg), Some(last_trim))
                if last_of == Some(piece.of) && seg.stop == piece.seg.start =>
            {
                seg.stop = piece.seg.stop;
                *last_trim = trim;
            }
            _ => {
                segments.push(piece.seg);
                trims.push(trim);
            }
        }
        last_of = Some(piece.of);
    }
    ClockCheck {
        starts_over: false,
        end_left_out: keep.last() == Some(&false),
    }
}

/// `seg`, the segment number `of`, cut wherever its clock jumps for good. The
/// signon, which ends at `e0`, has times of its own and stays with the piece
/// behind it.
fn pieces_of(bytes: &[u8], e0: usize, of: usize, seg: Segment) -> Vec<Piece> {
    let play = Segment {
        start: seg.start.max(e0),
        stop: seg.stop.max(e0),
    };
    let frames = timed_frames(bytes, play);
    let clock = |frames: &[TimedFrame]| {
        let first: Vec<&TimedFrame> = frames.iter().take(CLOCK_FRAMES).collect();
        let last: Vec<&TimedFrame> = frames.iter().rev().take(CLOCK_FRAMES).collect();
        (median_time(&first).zip(median_time(&last))).filter(|_| frames.len() >= LEAST_CLOCK_FRAMES)
    };
    let jumps_at = |at: usize| {
        if (frames[at].time - frames[at - 1].time).abs() <= CLOCK_SLACK_SECS {
            return false;
        }
        let before: Vec<&TimedFrame> = frames[at - CLOCK_FRAMES..at].iter().collect();
        let after: Vec<&TimedFrame> = frames[at..at + CLOCK_FRAMES].iter().collect();
        (median_time(&before).zip(median_time(&after)))
            .is_some_and(|(before, after)| (after - before).abs() > CLOCK_SLACK_SECS)
    };
    let mut pieces = Vec::new();
    let mut start = seg.start;
    let mut from = 0;
    let mut at = CLOCK_FRAMES;
    while at + CLOCK_FRAMES <= frames.len() {
        if !jumps_at(at) {
            at += 1;
            continue;
        }
        let stop = frames[at].start;
        pieces.push(Piece {
            seg: Segment { start, stop },
            of,
            clock: clock(&frames[from..at]),
        });
        start = stop;
        from = at;
        at += CLOCK_FRAMES;
    }
    pieces.push(Piece {
        seg: Segment {
            start,
            stop: seg.stop,
        },
        of,
        clock: clock(&frames[from..]),
    });
    pieces
}

/// Which of `pieces` to keep for a clock that never steps back: of all such
/// choices the one with the most bytes, the first piece (it holds the signon)
/// always among them. A piece without a clock goes with the one before it.
fn longest_run(pieces: &[Piece]) -> Vec<bool> {
    let clocks: Vec<(usize, f32, f32)> = (pieces.iter().enumerate())
        .filter_map(|(i, p)| p.clock.map(|(first, last)| (i, first, last)))
        .collect();
    let starts_at_first = clocks.first().is_some_and(|c| c.0 == 0);
    // For each, the bytes of the best run that ends in it, and the one before.
    let mut runs: Vec<Option<(usize, Option<usize>)>> = Vec::with_capacity(clocks.len());
    for (n, &(i, first, _)) in clocks.iter().enumerate() {
        let before = (runs.iter().enumerate())
            .filter(|(m, _)| first >= clocks[*m].2 - CLOCK_SLACK_SECS)
            .filter_map(|(m, run)| run.map(|(len, _)| (len, m)))
            .max();
        let own = pieces[i].len();
        runs.push(match before {
            Some((len, m)) => Some((len + own, Some(m))),
            None => (n == 0 || !starts_at_first).then_some((own, None)),
        });
    }
    let mut kept = vec![false; pieces.len()];
    let best = (runs.iter().enumerate()).filter_map(|(n, run)| run.map(|(len, _)| (len, n)));
    let mut next = best.max().map(|(_, n)| n);
    while let Some(n) = next {
        kept[clocks[n].0] = true;
        next = runs[n].and_then(|(_, before)| before);
    }
    let mut goes = true;
    for (kept, piece) in kept.iter_mut().zip(pieces) {
        match piece.clock {
            Some(_) => goes = *kept,
            None => *kept = goes,
        }
    }
    kept
}

/// Whether every piece that `keep` leaves out is an old block: no longer than
/// one gets, most of its frames in what is kept too, and, in a demo without a
/// directory that lists one recording, not right behind the end of a section,
/// where a second one starts. With such a directory it needs no copy (the place
/// it came from can be damaged too) when it starts at a gap, the recording
/// goes on behind it, and more play than it holds is kept before it: a good
/// recording's clock can start over early on (`joins.rs`), under a gap too, and
/// then it is the start that doesn't fit, not what follows.
fn are_old_blocks(bytes: &[u8], e0: usize, pieces: &[Piece], keep: &[bool]) -> bool {
    let listed = entries(bytes).iter().filter(|e| e.is_playback()).count();
    // A frame is told by its header (type, time, number) and length.
    let key = |f: &TimedFrame| (&bytes[f.start..f.start + 9], f.stop - f.start);
    let kept_frames: HashSet<(&[u8], usize)> = (pieces.iter().zip(keep))
        .filter(|(_, kept)| **kept)
        .flat_map(|(p, _)| timed_frames(bytes, p.seg))
        .map(|f| key(&f))
        .collect();
    let last_kept = keep.iter().rposition(|&kept| kept);
    let mut kept_before = 0;
    let mut left_out = 0;
    let mut starts_at_a_gap = false;
    (pieces.iter().zip(keep).enumerate()).all(|(i, (piece, &kept))| {
        if kept {
            left_out = 0;
            kept_before += piece.seg.stop.saturating_sub(piece.seg.start.max(e0));
            return true;
        }
        if left_out == 0 {
            starts_at_a_gap = i > 0 && pieces[i - 1].of != piece.of;
        }
        left_out += piece.len();
        let frames = timed_frames(bytes, piece.seg);
        let copied = frames.iter().filter(|f| kept_frames.contains(&key(f)));
        let is_copy = copied.count() * 2 >= frames.len();
        let goes_on_behind = last_kept.is_some_and(|last| last > i);
        left_out <= MAX_OLD_BLOCK
            && match listed {
                1 => is_copy || (starts_at_a_gap && goes_on_behind && left_out < kept_before),
                _ => is_copy && !follows_a_section_end(bytes, piece.seg.start),
            }
    })
}

/// Whether the clock steps back over a hole or behind the end of a section,
/// where another recording can start.
fn starts_over(bytes: &[u8], pieces: &[Piece]) -> bool {
    let mut before: Option<(usize, f32)> = None;
    pieces.iter().any(|piece| {
        let Some((first, last)) = piece.clock else {
            return false;
        };
        let steps_back = before.is_some_and(|(of, reached)| {
            first < reached - CLOCK_SLACK_SECS
                && (of != piece.of || follows_a_section_end(bytes, piece.seg.start))
        });
        before = Some((piece.of, last));
        steps_back
    })
}
