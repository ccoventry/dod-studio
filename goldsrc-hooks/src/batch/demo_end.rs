//! A demo that runs out, or stops, with timed lines still waiting. Studio
//! keeps a clip near the end of a demo inside it by a few of the file's
//! frames, which in a POV demo is some 10 ms, and places lines by the demo's
//! average frame rate, up to about a second off. So the last clip's stop and
//! hand-over can be due as the demo ends, or a little after.

use super::{Action, Entry};
use crate::demo_seek::Clock;

/// The lines a clip starts and stops recording on, and the one that ends the
/// fast-forward to it (the helper cfg's aliases, `builder/helper_cfg.rs`).
pub(super) const RECORD_START_LINE: &str = "sys_record_start";
pub(super) const RECORD_STOP_LINE: &str = "sys_record_stop";
const NORMAL_SPEED_LINE: &str = "sys_normal_speed";

/// How close to its end a demo counts as over, in seconds: a few game
/// frames, as the demo player may not be asked again before it stops.
const END_MARGIN: f64 = 0.05;

/// How far past the demo's end a clip's end may be due and the clip still be
/// whole: twice the most a line was seen off by. Further out, the demo is
/// shorter than the one the clip was planned from.
const LATE_CLIP_END: f64 = 2.0;

/// Whether the demo at `clock` has run out.
pub(super) fn reached(clock: &Clock) -> bool {
    clock.now >= clock.end - END_MARGIN
}

fn runs(entry: &Entry, line: &str) -> bool {
    matches!(&entry.action, Action::Run(l) if l == line)
}

/// Whether `entry` leads to a clip or starts one.
fn leads_to_a_clip(entry: &Entry) -> bool {
    matches!(entry.action, Action::Seek(_))
        || runs(entry, NORMAL_SPEED_LINE)
        || runs(entry, RECORD_START_LINE)
}

/// Whether `entry` ends a clip: its recording's stop, or in a plan that
/// records nothing (Watch in Game) the demo's `next`.
fn ends_a_clip(entry: &Entry, records: bool) -> bool {
    if records {
        runs(entry, RECORD_STOP_LINE)
    } else {
        entry.action == Action::Next
    }
}

fn records(entries: &[Entry]) -> bool {
    entries.iter().any(|e| runs(e, RECORD_START_LINE))
}

/// Up to when lines are due with the demo at `clock` and `entries[next..]`
/// waiting: its clock, or once it has run out, all that is left of its pass
/// when that finishes the pass, as those lines run now or never.
pub(super) fn due_until(entries: &[Entry], next: usize, clock: &Clock) -> f64 {
    if reached(clock) && can_finish(entries, next, clock.end) {
        f64::INFINITY
    } else {
        clock.now
    }
}

/// Whether a demo that ran out at `end` with `entries[next..]` waiting has
/// finished its pass once those lines have run: no clip is still to come in
/// it, and the one under way ends about where the demo does.
fn can_finish(entries: &[Entry], next: usize, end: f64) -> bool {
    let records = records(entries);
    entries[next..]
        .iter()
        .take_while(|e| !matches!(e.action, Action::Back(_)))
        .all(|e| !leads_to_a_clip(e) && (!ends_a_clip(e, records) || e.at <= end + LATE_CLIP_END))
}

/// Whether nothing in `entries[next..]` is part of a clip, so a demo that
/// stops there has lost none.
pub(super) fn every_clip_ended(entries: &[Entry], next: usize) -> bool {
    let records = records(entries);
    !entries[next..]
        .iter()
        .any(|e| leads_to_a_clip(e) || ends_a_clip(e, records))
}
