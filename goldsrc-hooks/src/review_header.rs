//! The header of the review's on-screen box (`review_keys`, #660): the lines
//! above its kill list, each made of labels and values in two colours so it
//! reads at a glance (#1437).
//!
//! ```text
//! Demo 3 of 10, highlight 2 of 5 | answered yes
//! 215 of 3,241 overall, 3,026 left to answer
//! Player: m00cat
//! Demo: dod_anzio_m00cat_2024-05-01.dem
//! Kills 2-3 (was 1-4) | Duration 4.2 s
//! Note: the whole note, wrapped onto as many lines as it
//!       needs, up to NOTE_LINES_MAX
//! Now 5:41 | Speed 2x
//! ```
//!
//! The first two lines say where the review is (`review_progress`, #1583).
//! The kill count is said once, by the kill range (#1601). The answer is
//! coloured by what it says ([`Tone::Yes`], [`Tone::Maybe`], [`Tone::No`]);
//! the scan's kill range beside a changed one (#1399) and the separators are
//! quieter. This file decides the words and their tones; the box's draw picks
//! the colours.

use crate::review::{Highlight, Verdict};
use crate::review_progress::Progress;

/// What a run of text is, which sets its colour on the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    /// `Demo`, `highlight`, `of`, `overall`, `left to answer`, `answered`,
    /// `Player:`, `Demo:`, `Kills`, `Duration`, `Note:`, `Now`, `Speed`.
    Label,
    /// The numbers, the player's name, the demo's file name, the note, the
    /// clock.
    Value,
    /// Separators and the scan's range beside a changed one.
    Quiet,
    /// The answer, by what it says.
    Yes,
    Maybe,
    No,
}

/// One run of text in one tone.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Span {
    pub text: String,
    pub tone: Tone,
}

/// One line of the header.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Line {
    pub spans: Vec<Span>,
    /// A note line after the first: drawn starting under the note's text, not
    /// under its label.
    pub under_note: bool,
}

impl Line {
    pub(crate) fn of(spans: Vec<Span>) -> Line {
        Line {
            spans,
            under_note: false,
        }
    }

    /// The line's text, every run joined, for the tests.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// A run of `text` in `tone`.
pub(crate) fn span(text: impl Into<String>, tone: Tone) -> Span {
    Span {
        text: text.into(),
        tone,
    }
}

const SEPARATOR: &str = " | ";

/// The header for highlight `h`, at `progress` in the review: where it is,
/// whose, which demo, the kill range and how long it lasts, the note, and the
/// clock and speed when `clock` has one (none while the demo loads).
pub(crate) fn header(
    h: &Highlight,
    progress: &Progress,
    clock: Option<f64>,
    speed: f32,
) -> Vec<Line> {
    let mut header = vec![
        title_line(progress, h.verdict),
        crate::review_progress::overall_line(progress),
    ];
    header.extend(player_line(&h.player));
    header.extend(demo_line(&h.demo));
    header.push(kill_range_line(h));
    header.extend(note_lines(&h.note));
    header.extend(clock.map(|c| now_line(c, speed)));
    header
}

/// `Demo 3 of 10, highlight 2 of 5 | answered yes`: the place in the review
/// (`review_progress`), then the answer. No kill count: the kill range says
/// it (#1601).
pub(crate) fn title_line(progress: &Progress, verdict: Option<Verdict>) -> Line {
    let mut spans = crate::review_progress::place_spans(progress);
    if let Some(v) = verdict {
        let tone = match v {
            Verdict::Yes => Tone::Yes,
            Verdict::Maybe => Tone::Maybe,
            Verdict::No => Tone::No,
        };
        spans.push(span(SEPARATOR, Tone::Quiet));
        spans.push(span("answered ", Tone::Label));
        spans.push(span(v.word(), tone));
    }
    Line::of(spans)
}

/// The word in front of the player's name.
const PLAYER_LABEL: &str = "Player: ";
/// The word in front of the demo's file name.
const DEMO_LABEL: &str = "Demo: ";

/// `Player: m00cat`: the player the highlight is of, the recorder of a POV
/// demo or the one an HLTV demo's camera follows, by the name Studio queued
/// (the in-game name, #1601). `None` when the queue names no one.
pub(crate) fn player_line(player: &str) -> Option<Line> {
    let player = player.trim();
    (!player.is_empty()).then(|| {
        Line::of(vec![
            span(PLAYER_LABEL, Tone::Label),
            span(player, Tone::Value),
        ])
    })
}

/// `Demo: dod_anzio_m00cat.dem`: the file name of the highlight's demo (the
/// queue holds its full path), on one line, cut short with
/// [`NOTE_ELLIPSIS`] as the note's last line is (#1601). `None` for none.
pub(crate) fn demo_line(path: &str) -> Option<Line> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let row = wrap(name, NOTE_LINE_CHARS, 1).into_iter().next()?;
    Some(Line::of(vec![
        span(DEMO_LABEL, Tone::Label),
        span(row, Tone::Value),
    ]))
}

/// `Kills 2-3 (was 1-4) | Duration 4.2 s`: the kill range, then how long it
/// lasts when it holds more than one kill (#1601). E's form changes the
/// range, and the box is built again every frame, so both follow it.
fn kill_range_line(h: &Highlight) -> Line {
    let mut line = range_line(h.from, h.to, h.kills.len());
    if let Some(seconds) = range_seconds(h) {
        line.spans.extend([
            span(SEPARATOR, Tone::Quiet),
            span("Duration ", Tone::Label),
            span(duration_text(seconds), Tone::Value),
        ]);
    }
    line
}

/// Seconds from the range's first kill to its last, as Highlight Details'
/// Dur. column measures them (`highlightDurationSeconds` in
/// `studio/src/highlight_time.js`): on each kill's time in the recording,
/// which Studio queues (#1601), or on the demo player's clock from an older
/// Studio that queues none. `None` for a one-kill range.
pub(crate) fn range_seconds(h: &Highlight) -> Option<f64> {
    if h.from >= h.to {
        return None;
    }
    let times = if h.kill_seconds.len() == h.kills.len() {
        &h.kill_seconds
    } else {
        &h.kills
    };
    let first = times.get(h.from.checked_sub(1)?)?;
    let last = times.get(h.to.checked_sub(1)?)?;
    Some((last - first).max(0.0))
}

/// A duration as Highlight Details writes it (`durationText` in
/// `studio/src/time_format.js`): `4.2 s` under a minute, `1 min 5 s` and
/// `1 h 2 min 5 s` past it.
pub(crate) fn duration_text(seconds: f64) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let tenths = (seconds * 10.0).round();
    if tenths < 600.0 {
        return format!("{:.1} s", tenths / 10.0);
    }
    let whole = seconds.round() as u64;
    let (hours, minutes, secs) = (whole / 3600, whole % 3600 / 60, whole % 60);
    if hours > 0 {
        format!("{hours} h {minutes} min {secs} s")
    } else {
        format!("{minutes} min {secs} s")
    }
}

/// The kill range line for kills `from..=to` (from 1) of a highlight with
/// `kills` kills (#1399): `Kills 2-3`, and ` (was 1-4)` beside it when the
/// range isn't the one the scan found. The scan always gives a highlight its
/// whole list of kills as its range (`native::patch::scanner::capture_streaks`),
/// and Studio counts a range as changed when it is narrower than that
/// (`take_index.js`'s `isRangeModified`), so the original is `1-<kills>`.
pub(crate) fn range_line(from: usize, to: usize, kills: usize) -> Line {
    let span_text = |a: usize, b: usize| {
        if a == b {
            format!("{a}")
        } else {
            format!("{a}-{b}")
        }
    };
    let mut spans = vec![
        span(if from == to { "Kill " } else { "Kills " }, Tone::Label),
        span(span_text(from, to), Tone::Value),
    ];
    if (from, to) != (1, kills) {
        spans.push(span(format!(" (was {})", span_text(1, kills)), Tone::Quiet));
    }
    Line::of(spans)
}

/// The word in front of the note.
pub(crate) const NOTE_LABEL: &str = "Note: ";
/// The most characters of the note on one line: about as wide as the keys'
/// line, so a long note doesn't widen the box over the view (#1399).
const NOTE_LINE_CHARS: usize = 60;
/// The most lines the note takes (#1437): a very long note is cut short on
/// the last with [`NOTE_ELLIPSIS`] rather than cover the view.
pub(crate) const NOTE_LINES_MAX: usize = 4;
/// Three dots, not `…`: the pre-Anniversary console font is ASCII.
const NOTE_ELLIPSIS: &str = "...";

/// The note's lines (#1437): the whole note, wrapped between words onto as
/// many lines as it needs, up to [`NOTE_LINES_MAX`]; a word longer than a
/// line is broken. None for no note.
pub(crate) fn note_lines(note: &str) -> Vec<Line> {
    let rows = wrap(note, NOTE_LINE_CHARS, NOTE_LINES_MAX);
    rows.into_iter()
        .enumerate()
        .map(|(i, row)| {
            if i == 0 {
                Line::of(vec![span(NOTE_LABEL, Tone::Label), span(row, Tone::Value)])
            } else {
                Line {
                    spans: vec![span(row, Tone::Value)],
                    under_note: true,
                }
            }
        })
        .collect()
}

/// `text` on one line per row, flattened (control characters as spaces),
/// each row at most `width` characters, broken between words, at most `max`
/// rows: the last one cut short with [`NOTE_ELLIPSIS`] when more is left.
fn wrap(text: &str, width: usize, max: usize) -> Vec<String> {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    for word in flat.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        loop {
            let used = row.chars().count();
            let gap = usize::from(used > 0);
            if used + gap + word.len() <= width {
                if gap == 1 {
                    row.push(' ');
                }
                row.extend(&word);
                break;
            }
            if used > 0 {
                rows.push(std::mem::take(&mut row));
                continue;
            }
            // A word longer than a whole row: broken.
            let rest = word.split_off(width);
            rows.push(word.into_iter().collect());
            word = rest;
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    if rows.len() > max {
        rows.truncate(max);
        let last = &mut rows[max - 1];
        let keep: String = last.chars().take(width - NOTE_ELLIPSIS.len()).collect();
        *last = format!("{}{NOTE_ELLIPSIS}", keep.trim_end());
    }
    rows
}

/// `Now 5:41`, on the same clock as the kills' times, and `| Speed 2x` when
/// the demo plays at another speed than normal (#1437): the speed keys' or
/// the review's fast-forward over a gap (#665).
pub(crate) fn now_line(seconds: f64, speed: f32) -> Line {
    let mut spans = vec![
        span("Now ", Tone::Label),
        span(crate::review_keys::clock_text(seconds), Tone::Value),
    ];
    if !crate::review_speed::is_normal(speed) {
        spans.push(span(SEPARATOR, Tone::Quiet));
        spans.push(span("Speed ", Tone::Label));
        spans.push(span(crate::review_speed::text(speed), Tone::Value));
    }
    Line::of(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tones(line: &Line) -> Vec<Tone> {
        line.spans.iter().map(|s| s.tone).collect()
    }

    /// Highlight `at` (from 0) of `total` in a review of one demo.
    fn alone(at: usize, total: usize) -> Progress {
        Progress {
            place: crate::review_progress::DemoPlace {
                demo: 1,
                demos: 1,
                in_demo: at + 1,
                of_demo: total,
            },
            overall: at + 1,
            total,
            left: total,
        }
    }

    /// A highlight of `kills` kills at these demo player times, all in range.
    fn highlight(kills: &[f64]) -> Highlight {
        Highlight {
            demo: r"C:\demos\a.dem".into(),
            key: "0".into(),
            player: "m00cat".into(),
            kills: kills.to_vec(),
            from: 1,
            to: kills.len(),
            verdict: None,
            note: String::new(),
            spectate: None,
            details: Vec::new(),
            kill_seconds: Vec::new(),
        }
    }

    #[test]
    fn the_title_says_which_highlight_and_leaves_the_kill_count_to_the_range() {
        let line = title_line(&alone(2, 12), None);
        assert_eq!(line.text(), "Highlight 3 of 12");
        assert_eq!(
            tones(&line),
            vec![Tone::Label, Tone::Value, Tone::Label, Tone::Value]
        );
        assert_eq!(title_line(&alone(0, 1), None).text(), "Highlight 1 of 1");
    }

    #[test]
    fn the_title_puts_the_demo_first_and_the_next_line_the_whole_review() {
        let progress = Progress {
            place: crate::review_progress::DemoPlace {
                demo: 3,
                demos: 10,
                in_demo: 2,
                of_demo: 5,
            },
            overall: 215,
            total: 3241,
            left: 3026,
        };
        let mut h = highlight(&[1.0, 2.0, 3.0, 4.5]);
        let lines: Vec<String> = header(&h, &progress, None, 1.0)
            .iter()
            .map(Line::text)
            .collect();
        assert_eq!(
            lines,
            [
                "Demo 3 of 10, highlight 2 of 5",
                "215 of 3,241 overall, 3,026 left to answer",
                "Player: m00cat",
                "Demo: a.dem",
                "Kills 1-4 | Duration 3.5 s",
            ]
        );
        h.verdict = Some(Verdict::Yes);
        assert_eq!(
            title_line(&progress, h.verdict).text(),
            "Demo 3 of 10, highlight 2 of 5 | answered yes"
        );
    }

    #[test]
    fn the_answer_is_coloured_by_what_it_says() {
        for (verdict, word, tone) in [
            (Verdict::Yes, "yes", Tone::Yes),
            (Verdict::Maybe, "maybe", Tone::Maybe),
            (Verdict::No, "no", Tone::No),
        ] {
            let line = title_line(&alone(0, 2), Some(verdict));
            assert_eq!(line.text(), format!("Highlight 1 of 2 | answered {word}"));
            let last = line.spans.last().expect("the answer");
            assert_eq!((last.text.as_str(), last.tone), (word, tone));
        }
    }

    #[test]
    fn the_player_has_a_line_of_their_own() {
        let line = player_line(" m00cat ").expect("a line");
        assert_eq!(line.text(), "Player: m00cat");
        assert_eq!(tones(&line), vec![Tone::Label, Tone::Value]);
        assert_eq!(player_line(""), None);
    }

    #[test]
    fn the_demo_line_names_the_file_without_its_folders() {
        let line = demo_line(r"C:\demos\dicE\dod_anzio_m00cat.dem").expect("a line");
        assert_eq!(line.text(), "Demo: dod_anzio_m00cat.dem");
        assert_eq!(tones(&line), vec![Tone::Label, Tone::Value]);
        assert_eq!(
            demo_line("G:/My Drive/a b.dem").expect("a line").text(),
            "Demo: a b.dem"
        );
        assert_eq!(demo_line(""), None);
    }

    #[test]
    fn a_long_demo_name_is_cut_with_dots_like_the_note() {
        let name = format!("{}.dem", "x".repeat(NOTE_LINE_CHARS + 10));
        let line = demo_line(&format!("C:/d/{name}")).expect("a line");
        let shown = &line.spans[1].text;
        assert!(shown.ends_with(NOTE_ELLIPSIS), "{shown}");
        assert_eq!(shown.chars().count(), NOTE_LINE_CHARS);
        // One that fits is whole.
        let fits = format!("{}.dem", "x".repeat(NOTE_LINE_CHARS - 4));
        assert_eq!(demo_line(&fits).expect("a line").spans[1].text, fits);
    }

    #[test]
    fn the_duration_follows_the_kill_range() {
        let mut h = highlight(&[100.0, 103.25, 110.0, 160.0]);
        assert_eq!(range_seconds(&h), Some(60.0));
        assert_eq!(
            kill_range_line(&h).text(),
            "Kills 1-4 | Duration 1 min 0 s"
        );
        (h.from, h.to) = (2, 3);
        assert_eq!(
            kill_range_line(&h).text(),
            "Kills 2-3 (was 1-4) | Duration 6.8 s"
        );
        assert_eq!(
            tones(&kill_range_line(&h)),
            vec![
                Tone::Label,
                Tone::Value,
                Tone::Quiet,
                Tone::Quiet,
                Tone::Label,
                Tone::Value
            ]
        );
        // One kill: no duration.
        (h.from, h.to) = (3, 3);
        assert_eq!(range_seconds(&h), None);
        assert_eq!(kill_range_line(&h).text(), "Kill 3 (was 1-4)");
    }

    #[test]
    fn the_duration_uses_the_recording_times_highlight_details_uses() {
        // The demo player's clock says 3 s; the recording's times, which the
        // Dur. column measures, 2.6 s: the box says what the column says.
        let mut h = highlight(&[10.0, 13.0]);
        h.kill_seconds = vec![500.2, 502.8];
        assert_eq!(range_seconds(&h), Some(502.8 - 500.2));
        assert!(
            kill_range_line(&h)
                .text()
                .ends_with("Duration 2.6 s")
        );
        // Not one per kill (an older Studio's, or a bad queue): the clock.
        h.kill_seconds = vec![500.2];
        assert_eq!(range_seconds(&h), Some(3.0));
    }

    #[test]
    fn durations_are_written_as_highlight_details_writes_them() {
        assert_eq!(duration_text(0.0), "0.0 s");
        assert_eq!(duration_text(8.66), "8.7 s");
        assert_eq!(duration_text(59.94), "59.9 s");
        // 59.95 rounds to 600 tenths: a minute.
        assert_eq!(duration_text(59.96), "1 min 0 s");
        assert_eq!(duration_text(125.4), "2 min 5 s");
        assert_eq!(duration_text(3725.0), "1 h 2 min 5 s");
        assert_eq!(duration_text(-3.0), "0.0 s");
        assert_eq!(duration_text(f64::NAN), "0.0 s");
    }

    #[test]
    fn the_duration_is_the_one_highlight_details_shows_on_the_shared_table() {
        // studio/src/highlight_time.test.js checks Dur. against the same
        // rows; native's review_queue tests check the queue carries each
        // time unchanged. The times arrive as the queue's eleventh field.
        let table = include_str!("../../test-fixtures/review_durations.tsv");
        let mut rows = 0;
        for row in table
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        {
            let cols: Vec<&str> = row.split('\t').collect();
            let mut h = highlight(&[1.0, 2.0]);
            h.kill_seconds = crate::review_queue_file::parse_kill_seconds(
                Some(&format!("{},{}", cols[0], cols[1])),
                2,
            );
            let line = kill_range_line(&h).text();
            assert_eq!(line, format!("Kills 1-2 | Duration {}", cols[2]), "{row}");
            rows += 1;
        }
        assert!(rows > 0);
    }

    #[test]
    fn an_unchanged_range_shows_no_bracket() {
        assert_eq!(range_line(1, 4, 4).text(), "Kills 1-4");
        assert_eq!(range_line(1, 1, 1).text(), "Kill 1");
        assert_eq!(tones(&range_line(1, 4, 4)), vec![Tone::Label, Tone::Value]);
    }

    #[test]
    fn a_changed_range_shows_the_scans_beside_it_quieter() {
        let line = range_line(2, 3, 4);
        assert_eq!(line.text(), "Kills 2-3 (was 1-4)");
        assert_eq!(tones(&line), vec![Tone::Label, Tone::Value, Tone::Quiet]);
        assert_eq!(range_line(3, 3, 4).text(), "Kill 3 (was 1-4)");
        assert_eq!(range_line(1, 3, 4).text(), "Kills 1-3 (was 1-4)");
    }

    #[test]
    fn a_short_note_is_one_line_and_none_is_no_line() {
        let lines = note_lines("  nice flick ");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text(), "Note: nice flick");
        assert_eq!(tones(&lines[0]), vec![Tone::Label, Tone::Value]);
        assert!(note_lines("").is_empty());
        assert!(note_lines(" \t ").is_empty());
        assert_eq!(note_lines("two\nlines")[0].text(), "Note: two lines");
    }

    #[test]
    fn a_long_note_wraps_between_words() {
        let note = "word ".repeat(30);
        let rows = wrap(&note, NOTE_LINE_CHARS, NOTE_LINES_MAX);
        // 30 four-letter words: 12 to a 60-character row, so 12, 12 and 6.
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.chars().count() <= NOTE_LINE_CHARS));
        assert_eq!(rows.join(" "), note.trim());
        let lines = note_lines(&note);
        assert!(!lines[0].under_note);
        assert!(lines[1..].iter().all(|l| l.under_note));
        assert!(lines[1..].iter().all(|l| tones(l) == vec![Tone::Value]));
    }

    #[test]
    fn a_very_long_note_stops_at_the_last_line_with_dots() {
        let note = "word ".repeat(100);
        let rows = wrap(&note, NOTE_LINE_CHARS, NOTE_LINES_MAX);
        assert_eq!(rows.len(), NOTE_LINES_MAX);
        let last = rows.last().expect("a row");
        assert!(last.ends_with("..."));
        assert!(last.chars().count() <= NOTE_LINE_CHARS);
        // Exactly the most that fits: whole, no dots.
        let fits = "word ".repeat(12 * NOTE_LINES_MAX);
        let rows = wrap(&fits, NOTE_LINE_CHARS, NOTE_LINES_MAX);
        assert!(!rows.last().expect("a row").ends_with("..."));
    }

    #[test]
    fn a_word_longer_than_a_line_is_broken_on_a_character() {
        let rows = wrap(
            &"é".repeat(NOTE_LINE_CHARS + 5),
            NOTE_LINE_CHARS,
            NOTE_LINES_MAX,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].chars().count(), NOTE_LINE_CHARS);
        assert_eq!(rows[1], "é".repeat(5));
    }

    #[test]
    fn the_clock_line_says_the_speed_when_it_isnt_normal() {
        assert_eq!(now_line(341.6, 1.0).text(), "Now 5:41");
        assert_eq!(now_line(341.6, 2.0).text(), "Now 5:41 | Speed 2x");
        assert_eq!(now_line(5.0, 0.25).text(), "Now 0:05 | Speed 0.25x");
        assert_eq!(tones(&now_line(5.0, 1.0)), vec![Tone::Label, Tone::Value]);
    }
}
