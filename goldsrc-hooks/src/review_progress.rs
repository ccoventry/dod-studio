//! Where a review is (#1583): the demo's place among the review's demos,
//! the highlight's place in its demo, its place in the whole review, and how
//! many are left to answer. The box on the game screen (`review_header`) and
//! the Review tab's heading both say it, in the words below.
//!
//! ```text
//! Demo 3 of 10, highlight 2 of 5 | 4 kills
//! 215 of 3,241 overall, 3,026 left to answer
//! ```
//!
//! The Review tab's heading puts both on one line, with `left` for `left to
//! answer` so a review of tens of thousands of highlights still fits it.
//!
//! Every word of it lives in this file's constants, so a change of wording
//! is a change here only. Plain ASCII: the pre-Anniversary console font the
//! box draws with has nothing else (`·` would not show).

use std::collections::HashMap;

use crate::review::Highlight;
use crate::review_header::{Line, Span, Tone, span};

/// In front of the demo's place: `Demo 3 of 10`.
const DEMO: &str = "Demo ";
/// In front of the highlight's place in its demo, after the demo's.
const HIGHLIGHT_IN_DEMO: &str = "highlight ";
/// In front of the highlight's place in a review of one demo, where there is
/// no demo's place before it.
const HIGHLIGHT_ALONE: &str = "Highlight ";
/// Between a place and its count: `2 of 5`.
const OF: &str = " of ";
/// Between two counts that belong together: the demo's place and the
/// highlight's, or the overall place and what is left.
const GROUP_SEP: &str = ", ";
/// After the place in the whole review: `215 of 3,241 overall`.
const OVERALL: &str = " overall";
/// After how many are left: `3,026 left to answer`.
const LEFT: &str = " left to answer";
/// The same, shorter, on the Review tab's one-line heading, which has room
/// for about 85 characters and must take a review of 426 demos and 29,043
/// highlights (the owner's): `29,043 left`.
const LEFT_SHORT: &str = " left";
/// Between the box's two lines when the Review tab puts them on one.
const TAB_SEP: &str = " | ";

/// A highlight's demo and its place in it, worked out once per review: the
/// queue doesn't change while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DemoPlace {
    /// The demo's place among the review's demos, from 1, in the order the
    /// review first plays each.
    pub demo: usize,
    /// How many demos the review has.
    pub demos: usize,
    /// The highlight's place among its demo's highlights, from 1.
    pub in_demo: usize,
    /// How many highlights its demo has in the whole queue.
    pub of_demo: usize,
}

/// Each highlight's [`DemoPlace`], in queue order. A demo whose highlights
/// come back later in the queue (only a hand-written queue: Studio writes
/// each demo's highlights together, `buildReviewQueue`)
/// counts once, at its first appearance, and its highlights are counted
/// across the whole queue.
pub(crate) fn demo_places(queue: &[Highlight]) -> Vec<DemoPlace> {
    let mut order: HashMap<&str, usize> = HashMap::new();
    let mut totals: HashMap<&str, usize> = HashMap::new();
    for h in queue {
        let next = order.len() + 1;
        order.entry(h.demo.as_str()).or_insert(next);
        *totals.entry(h.demo.as_str()).or_insert(0) += 1;
    }
    let mut seen: HashMap<&str, usize> = HashMap::new();
    queue
        .iter()
        .map(|h| {
            let in_demo = seen.entry(h.demo.as_str()).or_insert(0);
            *in_demo += 1;
            DemoPlace {
                demo: order[h.demo.as_str()],
                demos: order.len(),
                in_demo: *in_demo,
                of_demo: totals[h.demo.as_str()],
            }
        })
        .collect()
}

/// Where the review is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Progress {
    pub place: DemoPlace,
    /// The highlight's place in the whole review, from 1.
    pub overall: usize,
    /// How many highlights the review has.
    pub total: usize,
    /// How many have no answer yet.
    pub left: usize,
}

impl Progress {
    /// Where highlight `at` is, with `places` from [`demo_places`] (one per
    /// highlight) and `left` of them unanswered. `None` when `at` is past
    /// the places.
    pub(crate) fn of(places: &[DemoPlace], at: usize, left: usize) -> Option<Progress> {
        Some(Progress {
            place: *places.get(at)?,
            overall: at + 1,
            total: places.len(),
            left,
        })
    }

    /// One demo: its place in the demo is its place overall.
    fn one_demo(&self) -> bool {
        self.place.demos <= 1
    }
}

/// `n` with a comma between each three digits: `3,241`.
pub(crate) fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `<place> of <count>`, numbers as values, words as labels.
fn place_of(spans: &mut Vec<Span>, place: usize, count: usize) {
    spans.push(span(grouped(place), Tone::Value));
    spans.push(span(OF, Tone::Label));
    spans.push(span(grouped(count), Tone::Value));
}

/// The start of the box's first line: `Demo 3 of 10, highlight 2 of 5`, or
/// `Highlight 2 of 5` in a review of one demo.
pub(crate) fn place_spans(p: &Progress) -> Vec<Span> {
    let mut spans = Vec::new();
    if p.one_demo() {
        spans.push(span(HIGHLIGHT_ALONE, Tone::Label));
    } else {
        spans.push(span(DEMO, Tone::Label));
        place_of(&mut spans, p.place.demo, p.place.demos);
        spans.push(span(GROUP_SEP, Tone::Quiet));
        spans.push(span(HIGHLIGHT_IN_DEMO, Tone::Label));
    }
    place_of(&mut spans, p.place.in_demo, p.place.of_demo);
    spans
}

/// The box's second line, in the first line's two tones (#1601): `215 of
/// 3,241 overall, 3,026 left to answer`; in a review of one demo, where the
/// first line already says the place overall, only what is left.
pub(crate) fn overall_line(p: &Progress) -> Line {
    Line::of(overall_spans(p, LEFT))
}

/// The place overall and what is left, `left_word` after the count.
fn overall_spans(p: &Progress, left_word: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    if !p.one_demo() {
        place_of(&mut spans, p.overall, p.total);
        spans.push(span(OVERALL, Tone::Label));
        spans.push(span(GROUP_SEP, Tone::Quiet));
    }
    spans.push(span(grouped(p.left), Tone::Value));
    spans.push(span(left_word, Tone::Label));
    spans
}

/// Where the next demo starts (#1601): the first highlight of the demo
/// numbered one after `at`'s in [`demo_places`], or `None` in the last. The
/// highlights between are skipped unanswered, as Next skips one. "Demo" is
/// the box's `Demo 2 of 3`, so the keys and the box agree: "this is the last
/// demo" is said where the box says the last. Studio writes each demo's
/// highlights together (`buildReviewQueue`), so the next demo's first
/// highlight is the first after `at`'s demo; only a hand-written queue can
/// bring a demo back later, and there it counts once, as on the box.
pub(crate) fn next_demo_start(places: &[DemoPlace], at: usize) -> Option<usize> {
    let demo = places.get(at)?.demo;
    places.iter().position(|p| p.demo == demo + 1)
}

/// Where the previous demo starts (#1601): the first highlight of the demo
/// numbered one before `at`'s in [`demo_places`], or `None` in the first.
pub(crate) fn previous_demo_start(places: &[DemoPlace], at: usize) -> Option<usize> {
    let demo = places.get(at)?.demo.checked_sub(1)?;
    places.iter().position(|p| p.demo == demo)
}

/// Where Next goes from `at`; `None` after the last highlight. Out of a demo
/// whose file changed (`demo_changed`, #1978) it goes to the next demo: none
/// of this one's highlights can play.
pub(crate) fn next_place(places: &[DemoPlace], at: usize, demo_changed: bool) -> Option<usize> {
    if demo_changed {
        next_demo_start(places, at)
    } else {
        Some(at + 1).filter(|next| *next < places.len())
    }
}

/// Where Back goes from `at`; `None` before the first highlight. Out of a
/// demo whose file changed it goes to the one before that demo's first.
pub(crate) fn back_place(places: &[DemoPlace], at: usize, demo_changed: bool) -> Option<usize> {
    let from = if demo_changed {
        let demo = places.get(at)?.demo;
        places.iter().position(|p| p.demo == demo)?
    } else {
        at
    };
    from.checked_sub(1)
}

/// How many highlights a jump from `at` to `to` leaves behind unanswered
/// (#1601): the one being left and those between, never the one it lands
/// on, whichever way it goes.
pub(crate) fn passed_over(queue: &[Highlight], at: usize, to: usize) -> usize {
    let rows = if to >= at {
        queue.get(at..to)
    } else {
        queue.get(to + 1..=at)
    };
    rows.unwrap_or_default()
        .iter()
        .filter(|h| h.verdict.is_none())
        .count()
}

/// The words of `spans`, joined.
fn text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// The Review tab's heading: the box's two lines on one, `Demo 3 of 10,
/// highlight 2 of 5 | 215 of 3,241 overall, 3,026 left`.
pub(crate) fn tab_heading(p: &Progress) -> String {
    format!(
        "{}{TAB_SEP}{}",
        text(&place_spans(p)),
        text(&overall_spans(p, LEFT_SHORT))
    )
}

/// The place in plain text, `Demo 3 of 10, highlight 2 of 5`, for the kill
/// range and note form's title.
pub(crate) fn place_text(p: &Progress) -> String {
    text(&place_spans(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::Verdict;

    fn queue(demos: &[&str]) -> Vec<Highlight> {
        demos
            .iter()
            .map(|d| Highlight {
                demo: d.to_string(),
                key: "0".to_string(),
                player: String::new(),
                kills: vec![10.0],
                from: 1,
                to: 1,
                verdict: None,
                note: String::new(),
                spectate: None,
                details: Vec::new(),
                kill_seconds: Vec::new(),
            })
            .collect()
    }

    fn progress(queue: &[Highlight], at: usize) -> Progress {
        let left = queue.iter().filter(|h| h.verdict.is_none()).count();
        Progress::of(&demo_places(queue), at, left).expect("a highlight")
    }

    #[test]
    fn next_and_back_leave_a_changed_demo_at_once() {
        let places = demo_places(&queue(&["a", "b", "b", "b", "c"]));
        let around = |at, changed| {
            (
                back_place(&places, at, changed),
                next_place(&places, at, changed),
            )
        };
        assert_eq!(around(2, false), (Some(1), Some(3)));
        assert_eq!(around(2, true), (Some(0), Some(4)));
        // Nothing before the first, and nothing after the last.
        for changed in [false, true] {
            assert_eq!(around(0, changed), (None, Some(1)));
            assert_eq!(around(4, changed), (Some(3), None));
        }
    }

    #[test]
    fn thousands_are_grouped_with_commas() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(3241), "3,241");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn demos_count_in_the_order_the_review_plays_them() {
        let q = queue(&["a", "a", "b", "c", "c", "c"]);
        let places = demo_places(&q);
        assert_eq!(
            places[3],
            DemoPlace {
                demo: 3,
                demos: 3,
                in_demo: 1,
                of_demo: 3
            }
        );
        assert_eq!(
            (places[1].demo, places[1].in_demo, places[1].of_demo),
            (1, 2, 2)
        );
    }

    #[test]
    fn a_demo_that_comes_back_later_counts_once_at_its_first_place() {
        // An HLTV review one player at a time: demo a, then b, then a again.
        let q = queue(&["a", "a", "b", "a"]);
        let places = demo_places(&q);
        assert_eq!(places[3].demo, 1);
        assert_eq!(places[3].demos, 2);
        assert_eq!((places[3].in_demo, places[3].of_demo), (3, 3));
        assert_eq!(
            (places[2].demo, places[2].in_demo, places[2].of_demo),
            (2, 1, 1)
        );
    }

    #[test]
    fn the_box_says_the_demo_the_highlight_in_it_and_the_whole_review() {
        let mut q = queue(&["a", "b", "b", "c"]);
        q[0].verdict = Some(Verdict::Yes);
        let p = progress(&q, 2);
        assert_eq!(text(&place_spans(&p)), "Demo 2 of 3, highlight 2 of 2");
        assert_eq!(
            text(&overall_line(&p).spans),
            "3 of 4 overall, 3 left to answer"
        );
        // The first line's two tones: numbers white, words orange (#1601).
        assert_eq!(
            overall_line(&p)
                .spans
                .iter()
                .map(|s| s.tone)
                .collect::<Vec<_>>(),
            [
                Tone::Value,
                Tone::Label,
                Tone::Value,
                Tone::Label,
                Tone::Quiet,
                Tone::Value,
                Tone::Label
            ]
        );
        assert_eq!(
            tab_heading(&p),
            "Demo 2 of 3, highlight 2 of 2 | 3 of 4 overall, 3 left"
        );
    }

    #[test]
    fn a_review_of_one_demo_has_no_demo_1_of_1() {
        let q = queue(&["a", "a", "a", "a", "a"]);
        let p = progress(&q, 1);
        assert_eq!(text(&place_spans(&p)), "Highlight 2 of 5");
        assert_eq!(text(&overall_line(&p).spans), "5 left to answer");
        let tones: Vec<Tone> = overall_line(&p).spans.iter().map(|s| s.tone).collect();
        assert_eq!(tones, [Tone::Value, Tone::Label]);
        assert_eq!(tab_heading(&p), "Highlight 2 of 5 | 5 left");
    }

    #[test]
    fn big_counts_get_thousands_separators() {
        let p = Progress {
            place: DemoPlace {
                demo: 3,
                demos: 10,
                in_demo: 2,
                of_demo: 5,
            },
            overall: 215,
            total: 3241,
            left: 3026,
        };
        assert_eq!(
            text(&overall_line(&p).spans),
            "215 of 3,241 overall, 3,026 left to answer"
        );
        assert_eq!(
            tab_heading(&p),
            "Demo 3 of 10, highlight 2 of 5 | 215 of 3,241 overall, 3,026 left"
        );
    }

    #[test]
    fn the_tab_heading_fits_the_owners_whole_project() {
        // The tab's heading label fits about 85 characters (`review_ask`).
        // A review of the owner's whole project: 426 demos, 29,043
        // highlights, with three-digit counts inside a demo.
        let worst = Progress {
            place: DemoPlace {
                demo: 426,
                demos: 426,
                in_demo: 999,
                of_demo: 999,
            },
            overall: 29_043,
            total: 29_043,
            left: 29_043,
        };
        let heading = tab_heading(&worst);
        assert_eq!(
            heading,
            "Demo 426 of 426, highlight 999 of 999 | 29,043 of 29,043 overall, 29,043 left"
        );
        assert!(heading.len() <= 85, "{heading}");
    }

    #[test]
    fn next_demo_goes_to_the_first_highlight_of_the_next_demo() {
        let p = demo_places(&queue(&["a", "a", "a", "b", "b", "c"]));
        assert_eq!(next_demo_start(&p, 0), Some(3));
        assert_eq!(next_demo_start(&p, 2), Some(3));
        assert_eq!(next_demo_start(&p, 4), Some(5));
        assert_eq!(next_demo_start(&p, 5), None);
        assert_eq!(next_demo_start(&p, 6), None);
    }

    #[test]
    fn previous_demo_goes_to_the_first_highlight_of_the_demo_before() {
        let p = demo_places(&queue(&["a", "a", "a", "b", "b", "c"]));
        assert_eq!(previous_demo_start(&p, 4), Some(0));
        assert_eq!(previous_demo_start(&p, 3), Some(0));
        assert_eq!(previous_demo_start(&p, 5), Some(3));
        assert_eq!(previous_demo_start(&p, 2), None);
        assert_eq!(previous_demo_start(&p, 0), None);
        assert_eq!(previous_demo_start(&p, 9), None);
    }

    #[test]
    fn a_demo_played_again_later_is_the_demo_the_box_names() {
        // A hand-written queue: a, then b, then a again. The box calls the
        // last two "Demo 1 of 2", so the keys treat them as demo 1 too:
        // from "Demo 2 of 2" there is no next demo.
        let p = demo_places(&queue(&["a", "a", "b", "a", "a"]));
        assert_eq!(next_demo_start(&p, 0), Some(2));
        assert_eq!(next_demo_start(&p, 2), None);
        assert_eq!(next_demo_start(&p, 4), Some(2));
        assert_eq!(previous_demo_start(&p, 2), Some(0));
        assert_eq!(previous_demo_start(&p, 4), None);
    }

    #[test]
    fn a_jump_passes_over_the_one_it_leaves_never_the_one_it_lands_on() {
        let mut q = queue(&["a", "a", "a", "b", "b"]);
        // Forward from 1 to 3: 1 and 2 are left behind.
        assert_eq!(passed_over(&q, 1, 3), 2);
        // Back from 4 to 0: 4 (being left) down to 1; 0 is where it lands.
        assert_eq!(passed_over(&q, 4, 0), 4);
        // Answered ones don't count, whichever way.
        q[4].verdict = Some(Verdict::Yes);
        q[1].verdict = Some(Verdict::No);
        assert_eq!(passed_over(&q, 4, 0), 2);
        assert_eq!(passed_over(&q, 0, 3), 2);
        assert_eq!(passed_over(&q, 2, 2), 0);
        assert_eq!(passed_over(&q, 9, 0), 0);
    }

    #[test]
    fn a_place_past_the_queue_has_no_progress() {
        let q = queue(&["a"]);
        assert_eq!(Progress::of(&demo_places(&q), 1, 1), None);
    }
}
