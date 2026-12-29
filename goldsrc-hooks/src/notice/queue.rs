//! The notices waiting for the screen or on it: which show, in what order,
//! how far each has faded and when it goes. No engine here: `notice::draw`
//! asks it once a frame that may have them on it.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the drawing is 32-bit only")
)]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::Said;

/// How many show at once; the rest wait their turn.
pub(super) const SHOWN_MAX: usize = 3;
/// How many are kept. Past that the oldest goes: the console has them all.
const KEPT_MAX: usize = 20;
/// How long a notice is on screen, and how much of that it fades for.
pub(super) const LIFE: Duration = Duration::from_secs(8);
pub(super) const FADE: Duration = Duration::from_millis(1500);
/// The most one frame ages a notice, so a pause between two frames (a load,
/// the menu, the time a recording held it back) counts as next to none.
const FRAME_MAX: Duration = Duration::from_millis(250);
/// How long a notice waits for a screen to be on, the time a capture held it
/// back aside. At the main menu there is none, and a notice about a click
/// there means little in a demo opened minutes later.
const WAITS: Duration = Duration::from_secs(120);

/// One notice.
#[derive(Debug, Clone, PartialEq)]
struct Notice {
    said: Said,
    /// How many times it has been said since it was last off the screen.
    count: u32,
    /// How long it has been on screen.
    shown: Duration,
    /// When it was last said, held back by a capture, or in line for a frame.
    since: Instant,
}

/// A notice as the frame draws it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Line {
    pub text: String,
    /// 1 while it stands, down to 0 as it fades.
    pub strength: f32,
}

/// The notices, oldest first.
#[derive(Debug, Default)]
pub(super) struct Queue {
    notices: VecDeque<Notice>,
    /// When the last frame was drawn with them.
    drawn: Option<Instant>,
}

impl Queue {
    pub(super) const fn new() -> Self {
        Self {
            notices: VecDeque::new(),
            drawn: None,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.notices.is_empty()
    }

    /// How many are on the screen or wait for it.
    pub(super) fn len(&self) -> usize {
        self.notices.len()
    }

    /// Adds `said`. One already here is counted instead, and stands again,
    /// as the newest.
    pub(super) fn add(&mut self, said: &Said, now: Instant) {
        let same = self.notices.iter().position(|n| n.said == *said);
        let count = same
            .and_then(|at| self.notices.remove(at))
            .map_or(1, |n| n.count.saturating_add(1));
        if self.notices.len() == KEPT_MAX {
            self.notices.pop_front();
        }
        self.notices.push_back(Notice {
            said: said.clone(),
            count,
            shown: Duration::ZERO,
            since: now,
        });
    }

    pub(super) fn clear(&mut self) {
        self.notices.clear();
    }

    /// The wait for a screen starts again at `now`: something is being
    /// captured, or the screen is on.
    pub(super) fn wait_on(&mut self, now: Instant) {
        for notice in &mut self.notices {
            notice.since = now;
        }
    }

    /// The lines for the frame drawn at `now`, `room` at most, newest first,
    /// each a frame older. Those that have had their time are gone.
    pub(super) fn frame(&mut self, now: Instant, room: usize) -> Vec<Line> {
        self.notices
            .retain(|n| now.saturating_duration_since(n.since) < WAITS);
        self.wait_on(now);
        let passed = self
            .drawn
            .replace(now)
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last))
            .min(FRAME_MAX);
        for notice in self.notices.iter_mut().rev().take(room) {
            // Its first frame: it has not been on screen before this one.
            notice.shown += if notice.shown.is_zero() {
                Duration::from_nanos(1)
            } else {
                passed
            };
        }
        self.notices.retain(|n| n.shown < LIFE);
        self.notices
            .iter()
            .rev()
            .take(room)
            .filter(|n| !n.shown.is_zero())
            .map(|n| Line {
                text: if n.count > 1 {
                    format!("{} (x{})", n.said.text, n.count)
                } else {
                    n.said.text.clone()
                },
                strength: strength(n.shown),
            })
            .collect()
    }
}

/// How strong a notice is after `shown` on screen: 1, then down to 0 over
/// the last [`FADE`] of its [`LIFE`].
fn strength(shown: Duration) -> f32 {
    let left = LIFE.saturating_sub(shown);
    (left.as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(100);

    /// Draws frames for `time` from `*now` on; the last one's lines.
    fn play(queue: &mut Queue, now: &mut Instant, time: Duration) -> Vec<Line> {
        let end = *now + time;
        let mut lines = queue.frame(*now, SHOWN_MAX);
        while *now < end {
            *now += FRAME;
            lines = queue.frame(*now, SHOWN_MAX);
        }
        lines
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn a_notice_stands_then_fades_then_goes() {
        let (mut queue, mut now) = (Queue::new(), Instant::now());
        queue.add(&"a".into(), now);
        assert_eq!(play(&mut queue, &mut now, FRAME)[0].strength, 1.0);
        let fading = play(&mut queue, &mut now, LIFE - FADE / 2);
        assert!((0.1..0.9).contains(&fading[0].strength), "{fading:?}");
        assert!(play(&mut queue, &mut now, FADE).is_empty());
        assert!(queue.is_empty());
    }

    #[test]
    fn the_newest_is_on_top_and_only_a_few_show_at_once() {
        let (mut queue, mut now) = (Queue::new(), Instant::now());
        for text in ["1", "2", "3", "4", "5"] {
            queue.add(&text.into(), now);
        }
        assert_eq!(texts(&queue.frame(now, SHOWN_MAX)), ["5", "4", "3"]);
        // The ones that waited show once those have gone, for as long.
        let waited = play(&mut queue, &mut now, LIFE + FRAME * 2);
        assert_eq!(texts(&waited), ["2", "1"]);
        assert_eq!(waited[0].strength, 1.0);
    }

    #[test]
    fn a_repeat_is_counted_and_stands_again_on_top() {
        let (mut queue, mut now) = (Queue::new(), Instant::now());
        queue.add(&"a".into(), now);
        queue.add(&"b".into(), now);
        play(&mut queue, &mut now, LIFE - FADE / 2);
        queue.add(&"a".into(), now);
        queue.add(&"a".into(), now);
        let lines = queue.frame(now, SHOWN_MAX);
        assert_eq!(texts(&lines), ["a (x3)", "b"]);
        assert_eq!(lines[0].strength, 1.0);
        assert!(lines[1].strength < 1.0);
    }

    /// A notice a recording hid is on screen for its whole time after it,
    /// however long the recording was.
    #[test]
    fn time_off_the_screen_does_not_age_a_notice() {
        let (mut queue, mut now) = (Queue::new(), Instant::now());
        queue.add(&"seen for a moment".into(), now);
        play(&mut queue, &mut now, Duration::from_secs(2));
        queue.add(&"said while recording".into(), now);
        for _ in 0..600 {
            now += Duration::from_secs(1);
            queue.wait_on(now);
        }
        let lines = queue.frame(now, SHOWN_MAX);
        assert_eq!(texts(&lines), ["said while recording", "seen for a moment"]);
        assert!(lines.iter().all(|l| l.strength == 1.0));
        let after = play(&mut queue, &mut now, LIFE - Duration::from_secs(1));
        assert_eq!(texts(&after), ["said while recording"]);
    }

    /// A refused click at the main menu isn't news in a demo opened later.
    #[test]
    fn a_notice_with_no_screen_to_show_on_is_dropped_after_a_while() {
        let (mut queue, now) = (Queue::new(), Instant::now());
        queue.add(&"a".into(), now);
        assert_eq!(texts(&queue.frame(now + WAITS / 2, SHOWN_MAX)), ["a"]);
        queue.clear();
        queue.add(&"a".into(), now);
        assert!(queue.frame(now + WAITS, SHOWN_MAX).is_empty());
    }

    /// While the review's box is up there is room for fewer.
    #[test]
    fn a_notice_with_no_room_waits_without_ageing() {
        let (mut queue, mut now) = (Queue::new(), Instant::now());
        queue.add(&"a".into(), now);
        queue.add(&"b".into(), now);
        for _ in 0..80 {
            assert_eq!(texts(&queue.frame(now, 1)), ["b"]);
            now += FRAME;
        }
        // The frame "b" goes in; "a" takes its place in the next.
        assert!(queue.frame(now, 1).is_empty());
        let lines = queue.frame(now + FRAME, 1);
        assert_eq!((texts(&lines), lines[0].strength), (vec!["a"], 1.0));
    }

    #[test]
    fn only_so_many_are_kept() {
        let (mut queue, now) = (Queue::new(), Instant::now());
        for i in 0..KEPT_MAX + 5 {
            queue.add(&(&i.to_string()).into(), now);
        }
        assert_eq!(queue.notices.len(), KEPT_MAX);
        assert_eq!(queue.notices[0].said.text, "5", "the oldest go");
    }
}
