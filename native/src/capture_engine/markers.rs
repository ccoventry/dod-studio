//! The game's console markers during a batch: where they come from (the
//! console log, then the hook's events pipe), what the listener is told
//! about each, and OBS mode's go-ahead to the hook's batch.

mod batch_problem;
mod clip_summary;
mod game_freeze;
mod game_problem;
mod killfeed_layout;

pub use batch_problem::BatchProblem;
pub use clip_summary::ClipSummary;
pub use game_freeze::GameFreeze;

use super::EngineEvent;
use crate::log_markdown;
use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool, mpsc::Sender};

/// Whether `label` is news about the game, never a sign of the batch's
/// progress: a freeze or its end (#2388), or a problem the hook met (#1602).
pub(crate) fn is_game_news(label: &str) -> bool {
    game_freeze::parse(label).is_some() || game_problem::parse(label).is_some()
}

/// Why the hook refused to start a batch, if `label` says so.
pub(super) fn batch_refusal(label: &str) -> Option<String> {
    batch_problem::refusal(label)
}

/// Whether `label` says that the hook's batch skipped a demo and goes on.
pub(super) fn is_skipped_demo(label: &str) -> bool {
    batch_problem::is_skipped_demo(label)
}

/// The hook's news about a demo's data (`goldsrc-hooks`' `demo_damage.rs`) and
/// how the kill feed draws (`deathmsg/layout_report.rs`).
const SIDE_NEWS: [&str; 3] = ["DEMO_DAMAGED", "DEMO_ENTITY_LIMIT", "KILLFEED_LAYOUT"];

/// Whether `label` is the hook's news about the game, a demo, the kill feed
/// or a review (`REVIEW` and its `REVIEW_` kin, `crate::review_queue`): it
/// comes whether or not the batch moves, so it is never a sign of the batch's
/// progress.
pub(super) fn is_side_news(label: &str) -> bool {
    let head = label.split('\t').next().unwrap_or_default().trim();
    is_game_news(label)
        || SIDE_NEWS.contains(&head)
        || head == "REVIEW"
        || head.starts_with("REVIEW_")
}

/// The demo `label` says the hook's batch skipped (#2025): its number,
/// 1-based, and how many the batch has.
pub(crate) fn skipped_demo(label: &str) -> Option<(u32, u32)> {
    let problem = batch_problem::parse(label)?;
    let (demo, of, _) = batch_problem::skipped(&problem.line)?;
    Some((demo, of))
}

/// The listener's event for one console marker, if it has one: progress,
/// clip recordings, holds, the kill feed's layout. The hook's per-clip
/// summary (#1221) goes to the activity log here, since every marker the
/// batch reads, late ones too, passes through, and then to the listener,
/// which judges each clip's take by it (#1401); so does the kill feed's
/// layout (#1339), before its warning goes on.
pub(super) fn marker_event(marker: &crate::obs::Marker) -> Option<EngineEvent> {
    use crate::obs::MarkerKind;
    if marker.kind == MarkerKind::Other
        && let Some(clip) = clip_summary::parse(&marker.label)
    {
        log_markdown(&clip.log_line());
        return Some(EngineEvent::ClipReported(clip));
    }
    if marker.kind == MarkerKind::Other
        && let Some(layout) = killfeed_layout::parse(&marker.label)
    {
        log_markdown(&layout.log_line());
        return Some(EngineEvent::KillfeedLayout(layout.warning()));
    }
    // A demo the game skipped, and why (#2025): otherwise only the game's
    // console and the hook's log say.
    if marker.kind == MarkerKind::Other
        && let Some(problem) = batch_problem::parse(&marker.label)
    {
        log_markdown(&problem.log_line());
        return Some(EngineEvent::BatchProblem(problem));
    }
    // The game drew no frame for a while, or came back (#2388): the hook
    // only logged it before.
    if marker.kind == MarkerKind::Other
        && let Some(freeze) = game_freeze::parse(&marker.label)
    {
        log_markdown(&freeze.log_line());
        return Some(EngineEvent::GameFreeze(freeze));
    }
    // A problem the hook keeps off the game's screen while it is captured
    // (#1602).
    if marker.kind == MarkerKind::Other
        && let Some(text) = game_problem::parse(&marker.label)
    {
        log_markdown(&crate::messages::game_problem::hook_said(text));
        return Some(EngineEvent::GameProblem(text.to_string()));
    }
    if marker.kind == MarkerKind::Other
        && batch_problem::unknown_batch_label(&marker.label, &KNOWN_BATCH_LABELS)
    {
        log_markdown(&crate::messages::batch_problems::unknown_label(
            &marker.label,
        ));
        return None;
    }
    match marker.kind {
        MarkerKind::DemoStart => marker
            .demo_progress
            .map(|(job_idx, total, clips)| EngineEvent::DemoLoading(job_idx, total, clips)),
        MarkerKind::NextClip => {
            marker
                .next_clip_progress
                .map(|(job_idx, total, clip_idx, clip_count)| {
                    EngineEvent::FastForwardToClip(job_idx, total, clip_idx, clip_count)
                })
        }
        MarkerKind::StartRecord => Some(EngineEvent::ClipStarted(marker.tick)),
        MarkerKind::StopRecord => Some(EngineEvent::ClipRecorded(marker.tick)),
        MarkerKind::Other if marker.label == BATCH_HELD => Some(EngineEvent::Held),
        MarkerKind::Other if marker.label == BATCH_GOING => Some(EngineEvent::Going),
        _ => None,
    }
}

pub(super) const BATCH_HELD: &str = "BATCH_HELD";
pub(super) const BATCH_GOING: &str = "BATCH_GOING";

/// The hook's `BATCH_` labels the capture loop reads (`BATCH_COMPLETE` has a
/// kind of its own, `BATCH_PROBLEM` its parser); any other is logged.
const KNOWN_BATCH_LABELS: [&str; 3] = [BATCH_HELD, BATCH_GOING, WAITING_FOR_RECORDING];

/// How long the capture loop's end waits for markers still on their way:
/// the log delivers them 21-40 ms after the game runs them, the pipe within
/// its 5 ms poll.
pub(super) const LATE_MARKERS: std::time::Duration = std::time::Duration::from_millis(100);

/// Every marker that arrives within `wait`. The readers keep reading until
/// the teardown stops them, so what the game ran just before the batch ended
/// lands here rather than being dropped with the channel.
pub(super) fn late_markers(
    rx: &std::sync::mpsc::Receiver<crate::obs::Marker>,
    wait: std::time::Duration,
) -> Vec<crate::obs::Marker> {
    let deadline = std::time::Instant::now() + wait;
    let mut late = Vec::new();
    while let Ok(marker) =
        rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
    {
        late.push(marker);
    }
    late
}

/// The hook's word that a clip's lead-in is paused until OBS records (#1109).
const WAITING_FOR_RECORDING: &str = "BATCH_WAITING_FOR_RECORDING";

/// OBS mode's go-ahead to the hook's batch (#1109): each clip's lead-in
/// waits at its `AUDIO_SYNC` (`BATCH_WAITING_FOR_RECORDING`) until Studio
/// has started OBS on that same marker. Counted rather than paired by clip,
/// since the hook's word can come before or after the marker: a go-ahead is
/// owed for every clip that has both. A hook DLL without the wait never asks,
/// so it never gets one.
#[derive(Debug, Default)]
pub(super) struct RecordingGoAhead {
    waits: usize,
    starts: usize,
    sent: usize,
    /// When the game said it waits, for the activity log's per-clip cost.
    waiting_since: Option<std::time::Instant>,
}

impl RecordingGoAhead {
    pub(super) fn on_marker(&mut self, marker: &crate::obs::Marker) {
        if marker.kind == crate::obs::TRIGGER_MARKER {
            self.starts += 1;
        } else if marker.kind == crate::obs::MarkerKind::Other
            && marker.label == WAITING_FOR_RECORDING
        {
            self.waits += 1;
            self.waiting_since.get_or_insert(marker.at);
        }
    }

    pub(super) fn owed(&self) -> bool {
        self.sent < self.waits.min(self.starts)
    }

    /// One go-ahead went out; how long the game waited for it.
    pub(super) fn sent(&mut self) -> Option<std::time::Duration> {
        self.sent += 1;
        self.waiting_since.take().map(|t| t.elapsed())
    }
}

/// Size of the engine's console log, or 0 if it is not there.
///
/// Read through an *open handle* rather than `fs::metadata(path)`: on Windows a
/// file's directory entry is not necessarily updated while a handle to it is
/// open, and the engine holds this one open for the whole session. `LogTailer`
/// reads its length the same way, for the same reason.
pub(super) fn console_log_len(path: &Path) -> u64 {
    std::fs::File::open(path)
        .and_then(|f| f.metadata())
        .map(|m| m.len())
        .unwrap_or(0)
}

/// Starts the two marker readers: the console log, and the game's events
/// pipe once its hook DLL serves one. The log reader is the one the batch
/// can't run without, so only its failure is returned; a pipe reader that
/// can't start is logged, and the log carries on alone.
///
/// The console-log marker stream isn't OBS-specific: OBS mode needs it to
/// drive recording, but `DEMO_START` (per-demo progress, see
/// `EngineEvent::DemoLoading`) matters in every mode. `-condebug` is passed
/// on every launch (`build_hlae_process`), so the log is always being
/// written and this always runs.
///
/// The log is deleted at the end of a batch, not the start, so a file left
/// by a previous run is normal and its markers are history.
/// `LogTailer::at_end` is what stops a stale `START_RECORD` firing a
/// recording the moment this begins.
pub(super) fn start_readers(
    log_path: &Path,
    marker_tx: Sender<crate::obs::Marker>,
    tail_cancel: &Arc<AtomicBool>,
    marker_gate: &Arc<crate::obs::MarkerGate>,
) -> std::io::Result<()> {
    let tailer = crate::obs::LogTailer::at_end(log_path);
    let cancel = Arc::clone(tail_cancel);
    let gate = Arc::clone(marker_gate);
    let log_marker_tx = marker_tx.clone();
    std::thread::Builder::new()
        .name("obs_log_tail".into())
        .spawn(move || tailer.run(log_marker_tx, cancel, gate))?;
    // The same markers straight from the game, when its hook DLL
    // serves the events pipe. Not fatal if it can't start: the log
    // above is still reading.
    let pipe_tailer = crate::obs::PipeTailer::new(|pid, hello| {
        log_markdown(&crate::messages::events_pipe_connected(pid, hello));
    });
    let cancel = Arc::clone(tail_cancel);
    let gate = Arc::clone(marker_gate);
    if let Err(e) = std::thread::Builder::new()
        .name("events_pipe_tail".into())
        .spawn(move || pipe_tailer.run(marker_tx, cancel, gate))
    {
        log_markdown(&crate::messages::events_reader_failed(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{RecordingGoAhead, late_markers, marker_event};
    use crate::capture_engine::EngineEvent;
    use crate::obs::log_tail::parse_marker;

    fn event(line: &str) -> Option<EngineEvent> {
        marker_event(&parse_marker(line).expect("a marker"))
    }

    #[test]
    fn each_marker_becomes_the_listeners_event() {
        assert!(matches!(
            event("[dod-studio] DEMO_START 2 3 4"),
            Some(EngineEvent::DemoLoading(2, 3, 4))
        ));
        assert!(matches!(
            event("[dod-studio] STOP_RECORD - Tick 93481"),
            Some(EngineEvent::ClipRecorded(Some(93481)))
        ));
        assert!(matches!(
            event("[dod-studio] START_RECORD - Tick 900"),
            Some(EngineEvent::ClipStarted(Some(900)))
        ));
        assert!(event("[dod-studio] AUDIO_SYNC - Tick 900").is_none());
    }

    /// #1339: the kill feed's layout reaches the listener as its warning,
    /// or as none once the even layout draws.
    #[test]
    fn the_kill_feed_layout_becomes_a_warning_or_clears_it() {
        let warning = event(
            "[dod-studio] KILLFEED_LAYOUT\twaiting\treason=hd_off\tstyle=ultrasharp\twhy=HD is off",
        );
        assert!(matches!(
            warning,
            Some(EngineEvent::KillfeedLayout(Some(ref w))) if w.contains("ds_hd_enabled 0")
        ));
        assert!(matches!(
            event("[dod-studio] KILLFEED_LAYOUT\teven"),
            Some(EngineEvent::KillfeedLayout(None))
        ));
    }

    /// What the activity log holds, for the lines a marker wrote: every day's
    /// file, so a write just before midnight is still found just after it.
    fn activity_log() -> String {
        let dir = crate::activity_log_path()
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("activity_"))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .collect()
    }

    /// A word no earlier run left in today's log, so a line found there was
    /// written by this run.
    fn probe() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        format!("probe{}x{nanos}", std::process::id())
    }

    /// #2025: a demo the game skipped reaches the listener with its number
    /// and reason, and the hook's line reaches the activity log, as the
    /// events pipe delivers it (a pipe marker is parsed as a log one is).
    #[test]
    fn a_skipped_demo_reaches_the_listener_and_the_activity_log() {
        let why = format!("the demo stopped playing ({})", probe());
        let got = event(&format!(
            "[dod-studio] BATCH_PROBLEM\tdemo 3 of 4 skipped: {why}"
        ));
        assert!(matches!(
            got,
            Some(EngineEvent::BatchProblem(ref p)) if p.demo == Some(3) && p.why == why
        ));
        assert!(
            activity_log().contains(&format!("demo 3 of 4 skipped: {why}")),
            "the hook's line is not in {}",
            crate::activity_log_path().display()
        );
    }

    /// #2025: a `BATCH_` line this Studio doesn't know is logged, not
    /// dropped, and still makes no event.
    #[test]
    fn an_unknown_batch_line_is_logged() {
        let word = probe();
        assert!(event(&format!("[dod-studio] BATCH_FROM_A_NEWER_HOOK\t{word}")).is_none());
        assert!(activity_log().contains(&format!("BATCH_FROM_A_NEWER_HOOK {word}")));
        // The known ones are not called unknown.
        assert!(matches!(
            event("[dod-studio] BATCH_HELD"),
            Some(EngineEvent::Held)
        ));
        assert!(event("[dod-studio] BATCH_WAITING_FOR_RECORDING").is_none());
        assert!(
            !activity_log().contains("does not read: `BATCH_WAITING_FOR_RECORDING`"),
            "the go-ahead wait is a known line"
        );
    }

    /// #1602: a problem the hook met reaches the listener and the activity
    /// log in the hook's words.
    #[test]
    fn a_problem_in_the_game_reaches_the_listener_and_the_activity_log() {
        let text = format!("Spray a b.png not used -- {}", probe());
        assert!(matches!(
            event(&format!("[dod-studio] GAME_PROBLEM\t{text}")),
            Some(EngineEvent::GameProblem(ref got)) if *got == text
        ));
        assert!(activity_log().contains(&text));
    }

    /// #2388: the hook's word that the game froze, and that it came back,
    /// reaches the listener with its seconds.
    #[test]
    fn a_freeze_and_its_end_reach_the_listener() {
        use super::GameFreeze;
        use std::time::Duration;
        assert!(matches!(
            event("[dod-studio] GAME_FROZEN\t20.5"),
            Some(EngineEvent::GameFreeze(GameFreeze::Frozen(d))) if d == Duration::from_millis(20_500)
        ));
        assert!(matches!(
            event("[dod-studio] GAME_RESUMED\t41.0"),
            Some(EngineEvent::GameFreeze(GameFreeze::Resumed(d))) if d == Duration::from_secs(41)
        ));
    }

    /// #1081: a `STOP_RECORD` the game ran just before Cancel reaches the
    /// reader a few tens of ms later. The loop's end still collects it, so
    /// the finished clip isn't called cut short.
    #[test]
    fn a_marker_still_on_its_way_when_the_loop_ends_is_kept() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(parse_marker("[dod-studio] START_RECORD - Tick 1").unwrap())
            .unwrap();
        let late_tx = tx.clone();
        let sender = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            late_tx
                .send(parse_marker("[dod-studio] STOP_RECORD - Tick 2").unwrap())
                .unwrap();
        });
        let late = late_markers(&rx, std::time::Duration::from_millis(400));
        sender.join().unwrap();
        let events: Vec<_> = late.iter().filter_map(marker_event).collect();
        assert!(matches!(
            events.as_slice(),
            [
                EngineEvent::ClipStarted(Some(1)),
                EngineEvent::ClipRecorded(Some(2))
            ]
        ));
    }

    #[test]
    fn a_clip_gets_its_go_ahead_once_obs_started_and_the_game_waits() {
        let marker = |line: &str| parse_marker(line).unwrap();
        let wait = marker("[dod-studio] BATCH_WAITING_FOR_RECORDING");
        let sync = marker("[dod-studio] AUDIO_SYNC - Tick 900");
        let mut go = RecordingGoAhead::default();
        go.on_marker(&wait);
        assert!(!go.owed(), "OBS isn't recording yet");
        go.on_marker(&sync);
        assert!(go.owed());
        assert!(go.sent().is_some());
        assert!(!go.owed(), "one go-ahead a clip");

        // The game's word after the marker, on the next clip.
        go.on_marker(&marker("[dod-studio] START_RECORD - Tick 1000"));
        go.on_marker(&sync);
        assert!(!go.owed(), "the game hasn't said it waits");
        go.on_marker(&wait);
        assert!(go.owed());

        // A hook DLL without the wait never says it waits: no go-ahead.
        let mut old = RecordingGoAhead::default();
        old.on_marker(&sync);
        old.on_marker(&sync);
        assert!(!old.owed());
    }

    /// A batch with no console log to read has no markers at all, so its
    /// size reads as 0, the same as an empty log.
    #[test]
    fn a_console_log_that_isnt_there_reads_as_empty() {
        let dir = crate::test_support::Scratch::new("capture_engine_log_len");
        let log = dir.path().join("qconsole.log");
        assert_eq!(super::console_log_len(&log), 0);
        std::fs::write(&log, b"hello\n").unwrap();
        assert_eq!(super::console_log_len(&log), 6);
    }
}
