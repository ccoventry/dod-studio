//! One summary event per captured clip, for Studio's activity log (#1221).
//!
//! ## Why
//!
//! Studio logs a batch's start and end, but not what each clip did: at what
//! demo time it started and stopped recording, and whether its markers
//! arrived. Those markers already pass through the hook ([`crate::events`]
//! wraps `echo`), so the hook can sum each clip up in one line rather than
//! Studio piecing it together from a dozen markers.
//!
//! ## How
//!
//! [`on_marker`] sees every `[dod-studio]` marker the game echoes, on the
//! engine's thread, as `echo` runs: never once per frame, only when the
//! schedule has a marker to print. It follows the batch's own markers
//! (`DEMO_START`, `NEXT_CLIP`, `AUDIO_SYNC`, `START_RECORD`, `STOP_RECORD`,
//! `BATCH_COMPLETE`) and, when a clip's recording stops, queues one
//! [`LABEL`] line for Studio through [`crate::events::send`] (the same queue
//! every marker uses) and writes the same line to the hook's own log, which
//! keeps it when no Studio is listening. A clip whose `STOP_RECORD` never
//! came is reported when the next clip starts, the next demo starts, the
//! batch ends, `ds_capture_batch stop` runs (a Cancel) or the hook ends a
//! batch whose Studio has gone, with the stop left out.
//!
//! The only per-frame cost is [`poll`]'s frame count: one atomic load, and
//! one atomic add while a clip records.
//!
//! ## The line
//!
//! `[dod-studio] CLIP_SUMMARY` then tab-separated `key=value` fields, any of
//! which may be missing: `clip` (1-based across the batch), `demo` and
//! `demo_clip` (`n/of`), `start` and `stop` (the demo player's clock, the one
//! `ds_demo_seek_to` takes, in seconds; left out when no `viewdemo` demo is in
//! the player, see [`demo_time`]), `frames` (the frames HLAE wrote to
//! the take, see [`take_frames`]) and `markers` (which of `AUDIO_SYNC`, `START_RECORD`,
//! `STOP_RECORD` arrived, comma-separated). Studio skips keys it does not
//! know, and an older Studio ignores the whole line as a marker it does not
//! know. The label holds no `Tick `, so no reader takes a tick from it.

use lock_recover::lock_or_recover;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// What the summary's label starts with (`native::capture_engine::markers`
/// reads it back).
pub(crate) const LABEL: &str = "CLIP_SUMMARY";

/// Whether a clip is recording, for [`poll`]'s frame count.
static RECORDING: AtomicBool = AtomicBool::new(false);
/// Frames drawn since the recording clip's `START_RECORD`.
static FRAMES: AtomicU32 = AtomicU32::new(0);

static STATE: Mutex<Clips> = Mutex::new(Clips::new());

/// The frames HLAE wrote to a clip's take, from the frames [`poll`] counted
/// between its `START_RECORD` and its stop: one fewer. The count is the
/// frames from the start's frame to the stop's, whichever way `poll` and the
/// command buffer fall within a frame, and HLAE's take holds one fewer:
/// measured on 7 takes (two highlights three times, and a Cancel mid-clip) on
/// PRE and POST alike, every take's video and sound exactly 1 frame short of
/// the raw count (#1226 reported 2320 on PRE and 2321 on POST for takes of
/// 2319 and 2320 frames; the take itself moves by a frame run to run).
pub(crate) fn take_frames(counted: u32) -> u32 {
    counted.saturating_sub(1)
}

/// The demo time to note for a marker: the demo player's clock, only while a
/// `viewdemo` demo is in the player. A patched demo (Seek Between Clips off)
/// plays through `playdemo`, which leaves that clock where it was (0.00), so
/// a time read from it would make every clip 0 s long (#2227); with no time,
/// Studio measures the take by its frames instead.
pub(crate) fn demo_time(clock: Option<crate::demo_seek::Clock>) -> Option<f64> {
    clock.filter(|c| c.active).map(|c| c.now)
}

/// Whether a patched demo chain's batch (Seek Between Clips off) runs, which
/// `batch.rs` knows nothing of: from the first marker it echoes to its
/// `BATCH_COMPLETE`, a Cancel, or a `viewdemo`, which no patched chain runs
/// (it plays through `playdemo`).
static PATCHED_BATCH: AtomicBool = AtomicBool::new(false);

/// Whether a patched demo chain's batch runs.
pub(crate) fn patched_batch_running() -> bool {
    PATCHED_BATCH.load(Ordering::Relaxed)
}

/// A named `viewdemo` ran: whatever patched batch was going, it is over.
pub(crate) fn viewdemo_ran() {
    PATCHED_BATCH.store(false, Ordering::Relaxed);
}

/// Whether a patched batch runs after the marker `label`: `None` when the
/// marker says nothing of it. OBS starts at `AUDIO_SYNC`, before the clip's
/// `START_RECORD`, and either one means a batch even if its `DEMO_START` was
/// missed.
fn patched_batch_after(label: &str, hook_batch: bool) -> Option<bool> {
    match label.split_whitespace().next()? {
        "DEMO_START" | "AUDIO_SYNC" | "START_RECORD" => Some(!hook_batch),
        "BATCH_COMPLETE" => Some(false),
        _ => None,
    }
}

/// Counts the frame while a clip records. Runs once per frame from
/// `commands::poll`.
pub fn poll() {
    if RECORDING.load(Ordering::Relaxed) {
        FRAMES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Called by `events` for every marker line the game echoes.
pub(crate) fn on_marker(line: &str) {
    let Some((_, label)) = line.split_once(crate::events::TAG) else {
        return;
    };
    let label = label.trim();
    if let Some(runs) = patched_batch_after(label, crate::batch::running()) {
        PATCHED_BATCH.store(runs, Ordering::Relaxed);
    }
    let now = demo_time(crate::demo_seek::clock());
    let mut state = lock_or_recover(&STATE);
    let frames = FRAMES.load(Ordering::Relaxed);
    let done = state.on_label(label, now, frames);
    if label.starts_with("START_RECORD") {
        FRAMES.store(0, Ordering::Relaxed);
    }
    RECORDING.store(state.recording(), Ordering::Relaxed);
    drop(state);
    report(done);
}

/// `ds_capture_batch stop` ran (a Cancel, or the next batch taking over a
/// game left open, #725), or the hook ended a batch whose Studio has gone.
/// None of them echoes `BATCH_COMPLETE`, so a clip still
/// recording is reported now, without its stop, rather than at the next
/// batch's first `DEMO_START` with every frame drawn in between.
pub fn batch_stopped() {
    PATCHED_BATCH.store(false, Ordering::Relaxed);
    let mut state = lock_or_recover(&STATE);
    let done = state.stopped(FRAMES.load(Ordering::Relaxed));
    RECORDING.store(false, Ordering::Relaxed);
    drop(state);
    report(done);
}

/// Queues each ended clip's line for Studio and writes it to the hook's log.
/// Called with no lock held.
fn report(done: Vec<Clip>) {
    for clip in done {
        let label = clip.label();
        crate::events::send(&label);
        unsafe { crate::debug::report(&format!("{} {label}", crate::events::TAG)) };
    }
}

/// One clip, as its markers told it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Clip {
    /// 1-based across the batch.
    pub number: u32,
    /// (demo, demos in the batch).
    pub demo: Option<(u32, u32)>,
    /// (clip in its demo, clips in that demo).
    pub demo_clip: Option<(u32, u32)>,
    pub start: Option<f64>,
    pub stop: Option<f64>,
    pub frames: Option<u32>,
    pub audio_sync: bool,
    pub start_record: bool,
    pub stop_record: bool,
}

impl Clip {
    /// The summary's label, without the tag. One line, tabs between fields.
    pub fn label(&self) -> String {
        let mut out = format!("{LABEL}\tclip={}", self.number);
        if let Some((n, of)) = self.demo {
            out.push_str(&format!("\tdemo={n}/{of}"));
        }
        if let Some((n, of)) = self.demo_clip {
            out.push_str(&format!("\tdemo_clip={n}/{of}"));
        }
        if let Some(t) = self.start {
            out.push_str(&format!("\tstart={t:.3}"));
        }
        if let Some(t) = self.stop {
            out.push_str(&format!("\tstop={t:.3}"));
        }
        if let Some(f) = self.frames {
            out.push_str(&format!("\tframes={f}"));
        }
        let seen: Vec<&str> = [
            (self.audio_sync, "AUDIO_SYNC"),
            (self.start_record, "START_RECORD"),
            (self.stop_record, "STOP_RECORD"),
        ]
        .into_iter()
        .filter_map(|(seen, name)| seen.then_some(name))
        .collect();
        out.push_str(&format!("\tmarkers={}", seen.join(",")));
        out
    }
}

/// Where the batch is, from its markers.
#[derive(Debug)]
pub(crate) struct Clips {
    /// Clips summed up so far in this batch.
    count: u32,
    demo: Option<(u32, u32)>,
    /// Clips in the current demo.
    demo_clips: Option<u32>,
    /// The next clip's number in its demo.
    next_in_demo: Option<u32>,
    /// `AUDIO_SYNC` came since the last clip ended.
    audio_sync: bool,
    /// The clip recording now: its start time, if the clock was there.
    open: Option<Option<f64>>,
}

impl Clips {
    pub const fn new() -> Self {
        Self {
            count: 0,
            demo: None,
            demo_clips: None,
            next_in_demo: None,
            audio_sync: false,
            open: None,
        }
    }

    pub fn recording(&self) -> bool {
        self.open.is_some()
    }

    /// Follows one marker's label; returns the clips it ended (at most two:
    /// an unstopped one and, never at once, a stopped one).
    pub fn on_label(&mut self, label: &str, now: Option<f64>, frames: u32) -> Vec<Clip> {
        let mut words = label.split_whitespace();
        let head = words.next().unwrap_or("");
        let numbers: Vec<u32> = words.filter_map(|w| w.parse().ok()).collect();
        let mut done = Vec::new();
        match head {
            "DEMO_START" => {
                done.extend(self.close(None, frames, false));
                if let [demo, demos, clips, ..] = numbers[..] {
                    if demo == 1 {
                        self.count = 0;
                    }
                    self.demo = Some((demo, demos));
                    self.demo_clips = Some(clips);
                }
                self.next_in_demo = Some(1);
                self.audio_sync = false;
            }
            "NEXT_CLIP" => {
                if let [_, _, clip, clips, ..] = numbers[..] {
                    self.next_in_demo = Some(clip);
                    self.demo_clips = Some(clips);
                }
            }
            "AUDIO_SYNC" => self.audio_sync = true,
            "START_RECORD" => {
                done.extend(self.close(None, frames, false));
                self.open = Some(now);
            }
            "STOP_RECORD" => done.extend(self.close(now, frames, true)),
            "BATCH_COMPLETE" => done.extend(self.close(None, frames, false)),
            _ => {}
        }
        done
    }

    /// The batch was stopped: ends the clip recording now, if any, without
    /// its stop.
    pub fn stopped(&mut self, frames: u32) -> Vec<Clip> {
        self.close(None, frames, false).into_iter().collect()
    }

    /// Ends the clip recording now, or one stopped without a start: `stop` is
    /// whether a `STOP_RECORD` ended it. Nothing to end, nothing returned.
    fn close(&mut self, now: Option<f64>, frames: u32, stop: bool) -> Option<Clip> {
        let start = self.open.take();
        if start.is_none() && !stop {
            return None;
        }
        self.count += 1;
        let demo_clip = self.next_in_demo.map(|n| (n, self.demo_clips.unwrap_or(0)));
        self.next_in_demo = self.next_in_demo.map(|n| n + 1);
        let clip = Clip {
            number: self.count,
            demo: self.demo,
            demo_clip,
            start: start.flatten(),
            stop: if stop { now } else { None },
            frames: start.is_some().then(|| take_frames(frames)),
            audio_sync: std::mem::take(&mut self.audio_sync),
            start_record: start.is_some(),
            stop_record: stop,
        };
        Some(clip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(clips: &mut Clips, label: &str, now: f64, frames: u32) -> Vec<Clip> {
        clips.on_label(label, Some(now), frames)
    }

    #[test]
    fn a_two_clip_demo_gives_one_summary_per_clip() {
        let mut c = Clips::new();
        assert!(run(&mut c, "DEMO_START 1 1 2", 0.0, 0).is_empty());
        run(&mut c, "NEXT_CLIP 1 1 1 2", 0.0, 0);
        run(&mut c, "SPEED_FLUSH - Tick 100", 9.0, 0);
        run(&mut c, "AUDIO_SYNC - Tick 110", 10.0, 0);
        run(&mut c, "START_RECORD - Tick 170", 11.0, 0);
        assert!(c.recording());
        let first = run(&mut c, "STOP_RECORD - Tick 900", 23.5, 750);
        assert!(!c.recording());
        assert_eq!(
            first[0].label(),
            "CLIP_SUMMARY\tclip=1\tdemo=1/1\tdemo_clip=1/2\tstart=11.000\tstop=23.500\t\
             frames=749\tmarkers=AUDIO_SYNC,START_RECORD,STOP_RECORD"
        );
        // A chained clip: no NEXT_CLIP, no AUDIO_SYNC outside OBS mode.
        run(&mut c, "START_RECORD - Tick 960", 25.0, 0);
        let second = run(&mut c, "STOP_RECORD - Tick 1200", 29.0, 240);
        assert_eq!(second[0].number, 2);
        assert_eq!(second[0].demo_clip, Some((2, 2)));
        assert!(!second[0].audio_sync);
        assert!(run(&mut c, "BATCH_COMPLETE", 30.0, 0).is_empty());
    }

    #[test]
    fn a_clip_that_never_stopped_is_reported_without_its_stop() {
        let mut c = Clips::new();
        run(&mut c, "DEMO_START 1 2 1", 0.0, 0);
        run(&mut c, "START_RECORD - Tick 170", 11.0, 0);
        // The demo was skipped mid-clip; the next one starts.
        let done = run(&mut c, "DEMO_START 2 2 1", 0.0, 300);
        assert_eq!(
            done[0].label(),
            "CLIP_SUMMARY\tclip=1\tdemo=1/2\tdemo_clip=1/1\tstart=11.000\tframes=299\t\
             markers=START_RECORD"
        );
        run(&mut c, "START_RECORD - Tick 170", 5.0, 0);
        let done = run(&mut c, "BATCH_COMPLETE", 9.0, 120);
        assert_eq!(done[0].number, 2);
        assert_eq!(done[0].demo, Some((2, 2)));
        assert!(!done[0].stop_record);
    }

    /// A Cancel mid-clip (`ds_capture_batch stop`, no `BATCH_COMPLETE`)
    /// reports the clip then, once, and the next batch starts clean.
    #[test]
    fn a_batch_stopped_mid_clip_reports_it_once_at_the_stop() {
        let mut c = Clips::new();
        run(&mut c, "DEMO_START 1 1 2", 0.0, 0);
        run(&mut c, "START_RECORD - Tick 170", 11.0, 0);
        let done = c.stopped(90);
        assert_eq!(
            done[0].label(),
            "CLIP_SUMMARY\tclip=1\tdemo=1/1\tdemo_clip=1/2\tstart=11.000\tframes=89\t\
             markers=START_RECORD"
        );
        assert!(!c.recording());
        assert!(
            c.stopped(500).is_empty(),
            "a second stop has nothing to report"
        );
        assert!(run(&mut c, "DEMO_START 1 1 1", 0.0, 5000).is_empty());
    }

    /// The take holds one frame fewer than the frames counted from the
    /// start's frame to the stop's (#1226: 2321 counted, 2320 in the take).
    #[test]
    fn frames_are_the_takes_one_fewer_than_counted() {
        assert_eq!(take_frames(2321), 2320);
        assert_eq!(take_frames(1), 0);
        assert_eq!(take_frames(0), 0, "a stop on the start's frame");
    }

    #[test]
    fn a_stop_without_a_start_still_counts_and_says_so() {
        let mut c = Clips::new();
        let done = run(&mut c, "STOP_RECORD - Tick 900", 23.5, 0);
        assert_eq!(
            done[0].label(),
            "CLIP_SUMMARY\tclip=1\tstop=23.500\tmarkers=STOP_RECORD"
        );
    }

    #[test]
    fn a_new_batch_numbers_its_clips_from_one() {
        let mut c = Clips::new();
        run(&mut c, "DEMO_START 1 1 1", 0.0, 0);
        run(&mut c, "START_RECORD - Tick 1", 1.0, 0);
        run(&mut c, "STOP_RECORD - Tick 2", 2.0, 1);
        run(&mut c, "DEMO_START 1 1 1", 0.0, 0);
        run(&mut c, "START_RECORD - Tick 1", 1.0, 0);
        assert_eq!(run(&mut c, "STOP_RECORD - Tick 2", 2.0, 1)[0].number, 1);
    }

    fn clock(active: bool, now: f64) -> crate::demo_seek::Clock {
        crate::demo_seek::Clock {
            active,
            loading: false,
            paused: false,
            now,
            start: 0.0,
            end: 100.0,
            time_scale: 1.0,
        }
    }

    /// A `viewdemo` demo (Seek Between Clips) is timed by the player's clock.
    #[test]
    fn a_viewdemo_demo_is_timed_by_the_players_clock() {
        assert_eq!(demo_time(Some(clock(true, 11.5))), Some(11.5));
    }

    /// A patched demo plays through `playdemo`, which leaves the player's
    /// clock at 0.00: it gives no time, rather than 0.00 for every marker
    /// (#2227).
    #[test]
    fn a_playdemo_demo_has_no_demo_time() {
        assert_eq!(demo_time(Some(clock(false, 0.0))), None);
        assert_eq!(demo_time(None), None);
    }

    /// With no demo time, the summary leaves out `start` and `stop` rather
    /// than say the clip recorded 0.00 s (#2227).
    #[test]
    fn a_clip_with_no_demo_times_leaves_out_start_and_stop() {
        let mut c = Clips::new();
        c.on_label("DEMO_START 1 1 1", None, 0);
        c.on_label("START_RECORD - Tick 170", None, 0);
        let done = c.on_label("STOP_RECORD - Tick 900", None, 731);
        assert_eq!(
            done[0].label(),
            "CLIP_SUMMARY\tclip=1\tdemo=1/1\tdemo_clip=1/1\tframes=730\t\
             markers=START_RECORD,STOP_RECORD"
        );
    }

    /// Only the markers tell of a patched chain's batch, and OBS records from
    /// before a clip's `START_RECORD`.
    #[test]
    fn a_patched_batch_lasts_from_its_first_marker_to_its_last() {
        for marker in [
            "DEMO_START 1 2 1",
            "AUDIO_SYNC - Tick 8",
            "START_RECORD - Tick 9",
        ] {
            assert_eq!(patched_batch_after(marker, false), Some(true), "{marker}");
            // The hook's own batch, and Watch in Game's, which echoes no
            // BATCH_COMPLETE: `batch::running` says when those end.
            assert_eq!(patched_batch_after(marker, true), Some(false), "{marker}");
        }
        for between in ["STOP_RECORD - Tick 90", "BREADCRUMB - Tick 5000", ""] {
            assert_eq!(patched_batch_after(between, false), None, "{between}");
        }
        assert_eq!(patched_batch_after("BATCH_COMPLETE", false), Some(false));
    }

    /// The label never names a tick, nor starts with a marker Studio acts on.
    #[test]
    fn the_label_is_one_unknown_marker_line() {
        let label = Clip {
            number: 1,
            ..Clip::default()
        }
        .label();
        assert!(!label.contains("Tick ") && !label.contains(['\n', '\r']));
        assert!(label.starts_with("CLIP_SUMMARY\t"));
    }
}
