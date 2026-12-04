//! Where a segmented render (#1451) stands while several of its segments run
//! at once (#1512): which segment a free runner takes next, whether the clip
//! is ready to join, and the one progress bar and speed cell the row shows
//! across the segments running. Pure, apart from the lock the running
//! segments share their progress under.

use std::sync::Mutex;

use lock_recover::lock_or_recover;

use super::segment_plan::Segment;
use crate::messages::render as msg;

/// One segment's state in its render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Todo,
    Running,
    Done,
}

/// Each segment of one render: not started, running, or finished on disk.
#[derive(Debug)]
pub(super) struct SegmentBoard {
    states: Vec<State>,
}

impl SegmentBoard {
    /// A render of `count` segments, of which `finished` (by a stopped
    /// render, in any order, from any number of runners) are on disk.
    pub(super) fn new(count: usize, finished: &[usize]) -> Self {
        let mut states = vec![State::Todo; count];
        for &index in finished {
            if let Some(state) = states.get_mut(index) {
                *state = State::Done;
            }
        }
        Self { states }
    }

    /// The segment a free runner takes: the first not started yet, so the
    /// segments finish roughly in order and a stop loses the fewest.
    pub(super) fn next_to_start(&self) -> Option<usize> {
        self.states.iter().position(|s| *s == State::Todo)
    }

    pub(super) fn start(&mut self, index: usize) {
        self.set(index, State::Running);
    }

    /// Segment `index` was stopped to give its runner back: a free runner
    /// takes it again.
    pub(super) fn requeue(&mut self, index: usize) {
        self.set(index, State::Todo);
    }

    pub(super) fn finish(&mut self, index: usize) {
        self.set(index, State::Done);
    }

    fn set(&mut self, index: usize, state: State) {
        if let Some(s) = self.states.get_mut(index) {
            *s = state;
        }
    }

    /// Segments not started yet.
    pub(super) fn unstarted(&self) -> usize {
        self.count(State::Todo)
    }

    /// Segments running now.
    pub(super) fn running(&self) -> usize {
        self.count(State::Running)
    }

    fn count(&self, state: State) -> usize {
        self.states.iter().filter(|s| **s == state).count()
    }

    /// Whether the clip can be joined: every segment is finished on disk and
    /// none is still running.
    pub(super) fn ready_to_join(&self) -> bool {
        self.states.iter().all(|s| *s == State::Done)
    }
}

/// What one running segment's FFmpeg last said.
#[derive(Clone, Debug)]
struct Live {
    frames: usize,
    /// FFmpeg's own `fps=` and `speed=` text, and their values.
    fps_text: String,
    speed_text: String,
    fps: f64,
    speed: f64,
    running: bool,
}

/// Before FFmpeg's first `fps=` and `speed=`: `0 fps (0x)`, as a one-piece
/// render's cell starts.
impl Default for Live {
    fn default() -> Self {
        Self {
            frames: 0,
            fps_text: "0".to_string(),
            speed_text: "0x".to_string(),
            fps: 0.0,
            speed: 0.0,
            running: false,
        }
    }
}

/// The row's one progress bar and speed cell across a render's segments,
/// updated by every segment running. The frames of finished segments,
/// reused ones included, plus each running one's, over the take's.
pub(super) struct CombinedProgress {
    total_frames: usize,
    segments: Mutex<Vec<(usize, Live)>>,
}

/// The percentage a segmented render shows at most before its join: the
/// job's `Finished` sends 100.
const BEFORE_JOIN_PERCENT: usize = 99;

impl CombinedProgress {
    /// For `segments` of a take of `total_frames`, the `finished` ones done.
    pub(super) fn new(total_frames: usize, segments: &[Segment], finished: &[usize]) -> Self {
        let lives = segments
            .iter()
            .map(|s| {
                let live = Live {
                    frames: if finished.contains(&s.index) {
                        s.frames
                    } else {
                        0
                    },
                    ..Live::default()
                };
                (s.frames, live)
            })
            .collect();
        Self {
            total_frames,
            segments: Mutex::new(lives),
        }
    }

    /// Segment `index` has rendered `frames` of its frames: the row's
    /// percentage now, or `None` for a take with no frame count.
    pub(super) fn frames(&self, index: usize, frames: usize) -> Option<u32> {
        let mut segments = lock_or_recover(&self.segments);
        if let Some((cut, live)) = segments.get_mut(index) {
            // A segment rendered again after its runner was given back
            // counts what it reached before until it passes it: the bar
            // never goes back.
            live.frames = live.frames.max(frames.min(*cut));
            live.running = true;
        }
        let done: usize = segments.iter().map(|(_, l)| l.frames).sum();
        let percent = (done * 100).checked_div(self.total_frames)?;
        Some(percent.min(BEFORE_JOIN_PERCENT) as u32)
    }

    /// Segment `index`'s FFmpeg said `fps` (`None`: unchanged) and `speed`
    /// (likewise): the row's speed cell now. One segment running shows its
    /// FFmpeg's own `N fps (Nx)`, as a one-piece render does; several show
    /// their sum and how many run.
    pub(super) fn rate(&self, index: usize, fps: Option<&str>, speed: Option<&str>) -> String {
        let mut segments = lock_or_recover(&self.segments);
        if let Some((_, live)) = segments.get_mut(index) {
            live.running = true;
            if let Some(fps) = fps {
                live.fps_text = fps.to_string();
                live.fps = parse_rate(fps);
            }
            if let Some(speed) = speed {
                live.speed_text = speed.to_string();
                live.speed = parse_rate(speed.trim_end_matches('x'));
            }
        }
        let running: Vec<&Live> = segments
            .iter()
            .map(|(_, l)| l)
            .filter(|l| l.running)
            .collect();
        match running.as_slice() {
            [one] => msg::ffmpeg_speed(&one.fps_text, &one.speed_text),
            several => msg::segments_at_once_speed(
                several.iter().map(|l| l.fps).sum(),
                several.iter().map(|l| l.speed).sum(),
                several.len(),
            ),
        }
    }

    /// Segment `index` finished: all its frames count.
    pub(super) fn finished(&self, index: usize) {
        let mut segments = lock_or_recover(&self.segments);
        if let Some((cut, live)) = segments.get_mut(index) {
            *live = Live {
                frames: *cut,
                ..Live::default()
            };
        }
    }

    /// Segment `index` was stopped to give its runner back: its frames still
    /// count (it renders again from the start, and the bar holds until it
    /// passes them), and its speed no longer does.
    pub(super) fn given_back(&self, index: usize) {
        if let Some((_, live)) = lock_or_recover(&self.segments).get_mut(index) {
            live.running = false;
        }
    }

    /// Segment `index` stopped without finishing: its frames no longer
    /// count.
    pub(super) fn dropped(&self, index: usize) {
        if let Some((_, live)) = lock_or_recover(&self.segments).get_mut(index) {
            *live = Live::default();
        }
    }
}

/// An FFmpeg `fps=` or `speed=` value (without its `x`): 0 for `N/A` or
/// anything else that isn't a number.
fn parse_rate(text: &str) -> f64 {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_runner_takes_the_first_segment_not_started() {
        let mut board = SegmentBoard::new(4, &[]);
        assert_eq!(board.next_to_start(), Some(0));
        board.start(0);
        assert_eq!(board.next_to_start(), Some(1));
        board.start(1);
        // Segment 0 finishing doesn't make it a candidate again.
        board.finish(0);
        assert_eq!(board.next_to_start(), Some(2));
        board.start(2);
        board.start(3);
        assert_eq!(board.next_to_start(), None);
        assert_eq!((board.unstarted(), board.running()), (0, 3));
    }

    /// A resume after a crash with two runners: segments 0, 1 and 3 on
    /// disk, 2 was cut off.
    #[test]
    fn a_resume_starts_with_the_gap_two_runners_left() {
        let board = SegmentBoard::new(5, &[0, 1, 3]);
        assert_eq!(board.next_to_start(), Some(2));
        assert_eq!(board.unstarted(), 2);
        assert!(!board.ready_to_join());
    }

    #[test]
    fn the_clip_joins_only_once_every_segment_is_finished_and_none_runs() {
        let mut board = SegmentBoard::new(3, &[0]);
        board.start(1);
        board.start(2);
        board.finish(2);
        // Segment 1 is still running.
        assert!(!board.ready_to_join());
        board.finish(1);
        assert!(board.ready_to_join());
        // A finished segment named twice, or one out of range, changes nothing.
        assert!(SegmentBoard::new(2, &[0, 0, 5]).next_to_start() == Some(1));
    }

    #[test]
    fn a_segment_given_back_is_taken_again_first() {
        let mut board = SegmentBoard::new(4, &[]);
        for i in 0..3 {
            board.start(i);
        }
        board.requeue(2);
        assert_eq!(board.next_to_start(), Some(2));
        assert_eq!((board.unstarted(), board.running()), (2, 2));
    }

    #[test]
    fn nothing_started_is_not_ready_to_join() {
        assert!(!SegmentBoard::new(3, &[]).ready_to_join());
    }

    fn segments(cuts: &[usize]) -> Vec<Segment> {
        let mut start = 0;
        cuts.iter()
            .enumerate()
            .map(|(index, &frames)| {
                let s = Segment {
                    index,
                    start_frame: start,
                    frames,
                };
                start += frames;
                s
            })
            .collect()
    }

    /// Three segments of 300, 300 and a short last 100: two running at once
    /// count together, reused frames count from the start.
    #[test]
    fn the_bar_adds_up_every_segment_running_and_finished() {
        let progress = CombinedProgress::new(700, &segments(&[300, 300, 100]), &[0]);
        assert_eq!(progress.frames(1, 0), Some(42));
        assert_eq!(progress.frames(2, 70), Some(52));
        assert_eq!(progress.frames(1, 150), Some(74));
        progress.finished(2);
        assert_eq!(progress.frames(1, 150), Some(78));
        // A segment's frame line past its cut counts its cut.
        assert_eq!(progress.frames(1, 999), Some(99));
    }

    #[test]
    fn the_bar_stops_at_99_until_the_join_and_skips_a_take_with_no_frames() {
        let progress = CombinedProgress::new(10, &segments(&[5, 5]), &[0]);
        assert_eq!(progress.frames(1, 5), Some(99));
        let empty = CombinedProgress::new(0, &[], &[]);
        assert_eq!(empty.frames(0, 5), None);
    }

    /// Review of #1512, step 13: a segment given back to a queued render
    /// keeps its frames on the bar while it renders again from the start.
    #[test]
    fn a_segment_given_back_never_takes_the_bar_back() {
        let progress = CombinedProgress::new(200, &segments(&[100, 100]), &[]);
        assert_eq!(progress.frames(1, 60), Some(30));
        progress.given_back(1);
        assert_eq!(progress.frames(0, 0), Some(30));
        assert_eq!(progress.frames(1, 10), Some(30));
        assert_eq!(progress.frames(1, 80), Some(40));
    }

    #[test]
    fn a_dropped_segment_stops_counting() {
        let progress = CombinedProgress::new(200, &segments(&[100, 100]), &[]);
        progress.frames(0, 50);
        progress.frames(1, 50);
        progress.dropped(1);
        assert_eq!(progress.frames(0, 50), Some(25));
    }

    #[test]
    fn one_segment_shows_its_ffmpegs_speed_and_several_their_sum() {
        let progress = CombinedProgress::new(900, &segments(&[300, 300, 300]), &[]);
        progress.rate(0, Some("120"), None);
        assert_eq!(progress.rate(0, None, Some("0.4x")), "120 fps (0.4x)");
        assert_eq!(
            progress.rate(1, Some("90.5"), Some("0.3x")),
            "210.5 fps (0.7x), 2 segments at once"
        );
        // N/A counts nothing.
        assert_eq!(
            progress.rate(2, Some("N/A"), Some("N/A")),
            "210.5 fps (0.7x), 3 segments at once"
        );
        progress.finished(0);
        progress.dropped(2);
        assert_eq!(progress.rate(1, None, None), "90.5 fps (0.3x)");
    }
}
