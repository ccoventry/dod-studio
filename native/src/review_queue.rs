//! The review mode's two messages (issue #623): the queue Studio hands the
//! game, and the lines the game sends back on its events pipe.
//!
//! The game side is `goldsrc-hooks/src/review.rs` (its answers, and the kill
//! range and note its form saves, #1139). Neither crate depends on
//! the other, so each pins the same strings in its tests.

use serde::{Deserialize, Serialize};

/// The queue file's first line. Must match `review_queue_file::QUEUE_HEADER`.
pub const QUEUE_HEADER: &str = "dodstudio-review 1";

/// What the events pipe's lines carry in front of every marker.
const TAG: &str = "[dod-studio]";

/// One highlight to review.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ReviewHighlight {
    /// The demo's full path.
    pub demo: String,
    /// The frontend's key for the row, handed back with the answer.
    pub key: String,
    #[serde(default)]
    pub player: String,
    /// Each kill's time on the demo player's (VCR bar) clock.
    pub kill_times: Vec<f64>,
    /// The kill range, from 1.
    pub from: usize,
    pub to: usize,
    /// `yes`, `maybe` or `no` when answered before.
    #[serde(default)]
    pub answered: Option<String>,
    #[serde(default)]
    pub note: String,
    /// HLTV: the player number the game's camera goes on (#822); `None` for
    /// a POV demo.
    #[serde(default)]
    pub spectate: Option<u32>,
    /// Each kill's victim and weapon, in `kill_times`' order, for the list
    /// the game shows while the highlight plays (#1140). Empty, or not one
    /// per kill, sends none.
    #[serde(default)]
    pub kills: Vec<ReviewKill>,
    /// Each kill's time in the recording (a scan's `kills[i][1]`), which
    /// a Highlight Details card's duration is measured with, so the game's box says
    /// the same duration (#1601). Empty, or not one finite time per kill,
    /// sends none, and the game measures on `kill_times` instead.
    #[serde(default)]
    pub kill_seconds: Vec<f64>,
}

/// One kill of a highlight, as Highlight Details lists it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ReviewKill {
    #[serde(default)]
    pub victim: String,
    #[serde(default)]
    pub weapon: String,
}

/// Between two kills in the queue's kill-details field, and between a
/// kill's victim and weapon. Control characters, so no name can hold one:
/// [`field`] turns every control character in a name into a space. Must
/// match `review_queue_file::KILL_SEP` and `PART_SEP`.
pub const KILL_SEP: char = '\u{1f}';
pub const PART_SEP: char = '\u{1e}';

/// The tenth field: each kill's victim and weapon, or `None` when there is
/// not one per kill.
fn kill_details(h: &ReviewHighlight) -> Option<String> {
    if h.kills.is_empty() || h.kills.len() != h.kill_times.len() {
        return None;
    }
    let kills: Vec<String> = h
        .kills
        .iter()
        .map(|k| format!("{}{PART_SEP}{}", field(&k.victim), field(&k.weapon)))
        .collect();
    Some(kills.join(&KILL_SEP.to_string()))
}

/// The eleventh field: each kill's time in the recording, or `None` when
/// there is not one finite time per kill. Written in full (Rust's shortest
/// form that reads back as the same number), so the game subtracts exactly
/// the numbers Highlight Details' Dur. subtracts: cut to 3 decimals, about
/// one range in 200 showed a tenth more or less than Dur. (#1601).
fn kill_seconds(h: &ReviewHighlight) -> Option<String> {
    let fits = !h.kill_seconds.is_empty()
        && h.kill_seconds.len() == h.kill_times.len()
        && h.kill_seconds.iter().all(|t| t.is_finite());
    fits.then(|| {
        let times: Vec<String> = h.kill_seconds.iter().map(|t| format!("{t}")).collect();
        times.join(",")
    })
}

/// A field as one tab-free line.
fn field(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// How fast a gap between kills plays when it is fast-forwarded (#665).
pub const FAST_FORWARD_SPEED: f32 = 4.0;

/// The queue file's text. `fast_forward_gap`: gaps between kills longer than
/// this many seconds play at [`FAST_FORWARD_SPEED`]; `None` plays them all at
/// normal speed. It goes on the header line as `gap=` and `speed=`, which an
/// older game ignores. `start_from`: the review starts at the first
/// highlight whose first kill is at or after this time on the demo player's
/// clock, rather than the first (#1142's From here); `from=` on the header,
/// which an older game ignores too.
pub fn format_queue(
    highlights: &[ReviewHighlight],
    fast_forward_gap: Option<f64>,
    start_from: Option<f64>,
) -> String {
    let mut out = String::from(QUEUE_HEADER);
    if let Some(gap) = fast_forward_gap.filter(|g| g.is_finite() && *g > 0.0) {
        out.push_str(&format!("\tgap={gap}\tspeed={FAST_FORWARD_SPEED}"));
    }
    if let Some(from) = start_from.filter(|f| f.is_finite() && *f >= 0.0) {
        out.push_str(&format!("\tfrom={from:.3}"));
    }
    out.push('\n');
    for h in highlights {
        let times: Vec<String> = h.kill_times.iter().map(|t| format!("{t:.3}")).collect();
        let answered = match h.answered.as_deref() {
            Some("yes") => "yes",
            Some("maybe") => "maybe",
            Some("no") => "no",
            _ => "-",
        };
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            field(&h.demo),
            field(&h.key),
            field(&h.player),
            times.join(","),
            h.from,
            h.to,
            answered,
            field(&h.note)
        ));
        // A ninth field for an HLTV highlight (`-` for a POV one when a later
        // one follows), a tenth with the kills' details (#1140, empty when an
        // eleventh follows without them), and an eleventh with the kills'
        // times in the recording (#1601); an older game ignores all three.
        let details = kill_details(h);
        let seconds = kill_seconds(h);
        match (h.spectate, details.is_some() || seconds.is_some()) {
            (Some(n), _) => out.push_str(&format!("\t{n}")),
            (None, true) => out.push_str("\t-"),
            (None, false) => {}
        }
        if details.is_some() || seconds.is_some() {
            out.push('\t');
            out.push_str(details.as_deref().unwrap_or(""));
        }
        if let Some(seconds) = seconds {
            out.push('\t');
            out.push_str(&seconds);
        }
        out.push('\n');
    }
    out
}

/// The `REVIEW_END` reason for a review the game ended because its demo
/// did not load in three minutes (#1994; `goldsrc-hooks/src/review.rs`).
pub const LOAD_TIMEOUT_REASON: &str = "load_timeout";

/// The header option that says which review a queue file is, and the field the
/// game says it back in, on the review's start and end. Must match
/// `review_queue_file::ID_KEY`.
const ID_KEY: &str = "id";

/// The queue file's `text` as review `id`'s. An older game ignores it.
pub fn with_id(text: &str, id: u64) -> String {
    match text.split_once('\n') {
        Some((header, rows)) => format!("{header}\t{ID_KEY}={id}\n{rows}"),
        None => format!("{text}\t{ID_KEY}={id}"),
    }
}

/// Reads the game's `lines` of review `current` (asked for at each end, as
/// another can be sent meanwhile) and hands each event to `pass_on`, up to that
/// review's end: then `true`, else `false` once the lines stop.
///
/// The game keeps what it couldn't send: a review that ended while Studio was
/// closed leaves its end on the pipe, and the next review's reader meets it
/// first. That one is passed over. An end that says no id, from an older hook
/// DLL or a review that couldn't start, is this review's.
pub fn read_review(
    lines: impl Iterator<Item = String>,
    current: impl Fn() -> Option<u64>,
    mut pass_on: impl FnMut(ReviewEvent),
) -> bool {
    for event in lines.filter_map(|line| parse_event(&line)) {
        let id = match &event {
            ReviewEvent::Ended { id, .. } => *id,
            _ => {
                pass_on(event);
                continue;
            }
        };
        if id.is_none() || id == current() {
            pass_on(event);
            return true;
        }
    }
    false
}

type Listener = Box<dyn Fn(&str, ReviewEvent) + Send + Sync>;
static LISTENER: std::sync::OnceLock<Listener> = std::sync::OnceLock::new();

/// Sets what takes each review line, and its event, that another reader of the events pipe meets
/// ([`hand_on`]), once per process (Tauri's setup).
pub fn set_listener(listener: impl Fn(&str, ReviewEvent) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

/// Hands on what `line` says of a review, when a capture batch or a watch reads
/// it: the pipe takes one reader at a time and the game sends each line once.
/// An end is left out, as it may be an earlier review's. `false` for a line
/// that isn't a review's.
pub fn hand_on(line: &str) -> bool {
    let Some(event) = parse_event(line) else {
        return false;
    };
    if !matches!(event, ReviewEvent::Ended { .. })
        && let Some(listener) = LISTENER.get()
    {
        listener(line, event);
    }
    true
}

/// One line the game sent about the review.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReviewEvent {
    /// `id`: which review ([`with_id`]), when the game says it.
    Started {
        count: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<u64>,
    },
    Answer {
        demo: String,
        key: String,
        verdict: String,
        from: usize,
        to: usize,
        note: String,
    },
    /// A kill range and note saved in the game's form without an answer
    /// (#1139): the row takes both and keeps its Review mark.
    Edit {
        demo: String,
        key: String,
        from: usize,
        to: usize,
        note: String,
    },
    /// `done`, `stopped`, `failed: <why>`, or [`LOAD_TIMEOUT_REASON`] with
    /// the demo that took too long to load (#1994).
    Ended {
        reason: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        demo: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<u64>,
    },
    /// The game refused a line Studio sent while the review runs (#880):
    /// Launch Preview's `viewdemo`, a seek. `command` is the first locked
    /// command in it (`review_lock::refused_label`).
    Refused { command: String },
}

/// The review event an events-pipe line carries, if it carries one.
pub fn parse_event(line: &str) -> Option<ReviewEvent> {
    let (_, rest) = line.trim_end_matches(['\r', '\n']).split_once(TAG)?;
    let rest = rest.trim_start();
    let mut fields = rest.split('\t');
    let id_of = |field: &str| {
        field
            .trim()
            .strip_prefix(ID_KEY)?
            .strip_prefix('=')?
            .parse()
            .ok()
    };
    match fields.next()? {
        "REVIEW_START" => Some(ReviewEvent::Started {
            count: fields.next()?.trim().parse().ok()?,
            id: fields.next().and_then(id_of),
        }),
        "REVIEW" => {
            let demo = fields.next()?.to_string();
            let key = fields.next()?.to_string();
            let verdict = fields.next()?.to_string();
            if !matches!(verdict.as_str(), "yes" | "maybe" | "no") {
                return None;
            }
            let from = fields.next()?.trim().parse().ok()?;
            let to = fields.next()?.trim().parse().ok()?;
            // The game trims a line's end, so an empty note leaves no field.
            let note = fields.next().unwrap_or("").trim().to_string();
            Some(ReviewEvent::Answer {
                demo,
                key,
                verdict,
                from,
                to,
                note,
            })
        }
        "REVIEW_EDIT" => {
            let demo = fields.next()?.to_string();
            let key = fields.next()?.to_string();
            let from = fields.next()?.trim().parse().ok()?;
            let to = fields.next()?.trim().parse().ok()?;
            // As an answer's: an empty note leaves no field.
            let note = fields.next().unwrap_or("").trim().to_string();
            Some(ReviewEvent::Edit {
                demo,
                key,
                from,
                to,
                note,
            })
        }
        "REVIEW_END" => {
            let reason = fields.next().unwrap_or("done").trim().to_string();
            let (ids, rest): (Vec<&str>, Vec<&str>) = fields.partition(|f| id_of(f).is_some());
            Some(ReviewEvent::Ended {
                reason,
                demo: rest
                    .first()
                    .map(|d| d.trim().to_string())
                    .filter(|d| !d.is_empty()),
                id: ids.first().and_then(|f| id_of(f)),
            })
        }
        "REVIEW_REFUSED" => Some(ReviewEvent::Refused {
            command: fields.next()?.trim().to_string(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlight() -> ReviewHighlight {
        ReviewHighlight {
            demo: r"C:\demos\a b.dem".to_string(),
            key: "3".to_string(),
            player: "m00cat".to_string(),
            kill_times: vec![100.5, 104.0],
            from: 1,
            to: 2,
            answered: None,
            note: "nice\tflick\n".to_string(),
            spectate: None,
            kills: Vec::new(),
            kill_seconds: Vec::new(),
        }
    }

    fn second_line(h: ReviewHighlight) -> String {
        format_queue(&[h], None, None)
            .lines()
            .nth(1)
            .unwrap()
            .to_string()
    }

    #[test]
    fn the_kills_times_in_the_recording_go_in_an_eleventh_field() {
        let mut h = highlight();
        h.note = String::new();
        h.kill_seconds = vec![500.25, 503.5];
        let line = second_line(h.clone());
        let fields: Vec<&str> = line.split('\t').collect();
        // A POV highlight with no details: `-` and an empty tenth before it.
        assert_eq!(fields.len(), 11);
        assert_eq!((fields[8], fields[9]), ("-", ""));
        assert_eq!(fields[10], "500.25,503.5");
        // With details and an HLTV camera, each in its own place.
        h.kills = vec![kill("a", "K98"), kill("b", "Colt")];
        h.spectate = Some(3);
        let line = second_line(h);
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields[8], "3");
        assert_eq!(
            fields[9],
            format!("a{PART_SEP}K98{KILL_SEP}b{PART_SEP}Colt")
        );
        assert_eq!(fields[10], "500.25,503.5");
    }

    #[test]
    fn kill_seconds_are_written_so_they_read_back_as_the_same_numbers() {
        // The table the box's Duration and Studio's Dur. are both checked
        // against (#1601): every time must reach the game unchanged, or the
        // game's subtraction is not the one Dur. makes.
        let table = include_str!("../../test-fixtures/review_durations.tsv");
        let mut rows = 0;
        for row in table
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        {
            let cols: Vec<&str> = row.split('\t').collect();
            let times: Vec<f64> = cols[..2].iter().map(|t| t.parse().unwrap()).collect();
            let mut h = highlight();
            h.kill_seconds = times.clone();
            let line = second_line(h);
            let field = line.split('\t').nth(10).expect("an eleventh field");
            let back: Vec<f64> = field.split(',').map(|t| t.parse().unwrap()).collect();
            assert_eq!(
                back.iter().map(|t| t.to_bits()).collect::<Vec<_>>(),
                times.iter().map(|t| t.to_bits()).collect::<Vec<_>>(),
                "{row}"
            );
            rows += 1;
        }
        assert!(rows > 0);
    }

    #[test]
    fn kill_seconds_that_are_not_one_finite_time_per_kill_are_left_out() {
        for bad in [vec![500.0], vec![500.0, f64::NAN], Vec::new()] {
            let mut h = highlight();
            h.kill_seconds = bad;
            assert_eq!(second_line(h).split('\t').count(), 8);
        }
    }

    #[test]
    fn kill_seconds_are_read_from_the_frontends_payload() {
        let h: ReviewHighlight = serde_json::from_value(serde_json::json!({
            "demo": "a.dem", "key": "1", "kill_times": [1.0, 2.0], "from": 1, "to": 2,
            "kill_seconds": [10.5, 11.5]
        }))
        .unwrap();
        assert_eq!(h.kill_seconds, vec![10.5, 11.5]);
        // An older frontend's payload has none.
        let h: ReviewHighlight = serde_json::from_value(serde_json::json!({
            "demo": "a.dem", "key": "1", "kill_times": [1.0], "from": 1, "to": 1
        }))
        .unwrap();
        assert!(h.kill_seconds.is_empty());
    }

    fn kill(victim: &str, weapon: &str) -> ReviewKill {
        ReviewKill {
            victim: victim.to_string(),
            weapon: weapon.to_string(),
        }
    }

    #[test]
    fn a_highlights_kills_go_in_a_tenth_field_after_a_dash_for_a_pov_demo() {
        let mut h = highlight();
        h.note = String::new();
        h.kills = vec![kill("gskiLL", "K98"), kill("{$T}\tBrain", "Colt")];
        let line = format_queue(&[h.clone()], None, None)
            .lines()
            .nth(1)
            .unwrap()
            .to_string();
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 10);
        assert_eq!(fields[8], "-");
        // A tab in a name became a space, so the line still splits right.
        assert_eq!(
            fields[9],
            format!("gskiLL{PART_SEP}K98{KILL_SEP}{{$T}} Brain{PART_SEP}Colt")
        );
        h.spectate = Some(4);
        let line = format_queue(&[h], None, None)
            .lines()
            .nth(1)
            .unwrap()
            .to_string();
        assert_eq!(line.split('\t').nth(8), Some("4"));
    }

    #[test]
    fn from_here_goes_on_the_header_line() {
        let text = format_queue(&[highlight()], Some(8.0), Some(356.25));
        assert_eq!(
            text.lines().next(),
            Some("dodstudio-review 1\tgap=8\tspeed=4\tfrom=356.250")
        );
        let text = format_queue(&[highlight()], None, Some(f64::NAN));
        assert_eq!(text.lines().next(), Some("dodstudio-review 1"));
    }

    #[test]
    fn kills_that_are_not_one_per_kill_time_are_left_out() {
        let mut h = highlight();
        h.kills = vec![kill("a", "K98")];
        let line = format_queue(&[h], None, None)
            .lines()
            .nth(1)
            .unwrap()
            .to_string();
        assert_eq!(line.split('\t').count(), 8);
    }

    #[test]
    fn an_hltv_highlight_adds_the_camera_player_as_a_ninth_field() {
        let mut h = highlight();
        h.spectate = Some(7);
        h.note = String::new();
        assert_eq!(
            format_queue(&[h], None, None).lines().nth(1),
            Some("C:\\demos\\a b.dem\t3\tm00cat\t100.500,104.000\t1\t2\t-\t\t7")
        );
    }

    #[test]
    fn the_queue_is_the_header_then_a_line_per_highlight() {
        let mut second = highlight();
        second.answered = Some("yes".to_string());
        second.note = String::new();
        assert_eq!(
            format_queue(&[highlight(), second], None, None),
            "dodstudio-review 1\n\
             C:\\demos\\a b.dem\t3\tm00cat\t100.500,104.000\t1\t2\t-\tnice flick\n\
             C:\\demos\\a b.dem\t3\tm00cat\t100.500,104.000\t1\t2\tyes\t\n"
        );
    }

    #[test]
    fn fast_forward_goes_on_the_header_line() {
        let text = format_queue(&[highlight()], Some(8.0), None);
        assert_eq!(
            text.lines().next(),
            Some("dodstudio-review 1\tgap=8\tspeed=4")
        );
        // Off, zero or nonsense leave the header bare.
        for gap in [None, Some(0.0), Some(f64::NAN)] {
            assert_eq!(
                format_queue(&[highlight()], gap, None).lines().next(),
                Some(QUEUE_HEADER)
            );
        }
    }

    #[test]
    fn an_answer_line_is_parsed() {
        assert_eq!(
            parse_event("[dod-studio] REVIEW\tC:/d/a.dem\t4\tyes\t2\t3\ttwo lines here"),
            Some(ReviewEvent::Answer {
                demo: "C:/d/a.dem".to_string(),
                key: "4".to_string(),
                verdict: "yes".to_string(),
                from: 2,
                to: 3,
                note: "two lines here".to_string(),
            })
        );
    }

    #[test]
    fn an_answer_without_a_note_is_still_an_answer() {
        let Some(ReviewEvent::Answer { note, verdict, .. }) =
            parse_event("[dod-studio] REVIEW\tC:/d/a.dem\t4\tno\t1\t1")
        else {
            panic!("not parsed");
        };
        assert_eq!(note, "");
        assert_eq!(verdict, "no");
    }

    #[test]
    fn maybe_goes_both_ways() {
        let mut h = highlight();
        h.answered = Some("maybe".to_string());
        assert!(format_queue(&[h], None, None).contains("\tmaybe\t"));
        let Some(ReviewEvent::Answer { verdict, .. }) =
            parse_event("[dod-studio] REVIEW\tC:/d/a.dem\t4\tmaybe\t1\t1")
        else {
            panic!("not parsed");
        };
        assert_eq!(verdict, "maybe");
    }

    /// The game's `review::edit_label` line (#1139), and the JSON the
    /// frontend's review_mode.js reads (`kind`, `from`, `to`, `note`).
    #[test]
    fn a_form_save_is_parsed_as_an_edit() {
        let event =
            parse_event("[dod-studio] REVIEW_EDIT\tC:/d/a.dem\t4\t2\t3\tnice flick").unwrap();
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            serde_json::json!({
                "kind": "edit", "demo": "C:/d/a.dem", "key": "4",
                "from": 2, "to": 3, "note": "nice flick"
            })
        );
        let Some(ReviewEvent::Edit { note, .. }) =
            parse_event("[dod-studio] REVIEW_EDIT\tC:/d/a.dem\t4\t1\t1")
        else {
            panic!("not parsed");
        };
        assert_eq!(note, "");
        assert_eq!(parse_event("[dod-studio] REVIEW_EDIT\ta\tb\tx\t1"), None);
    }

    /// What `read_review` passes on of `lines` for review 7, and whether it ended.
    fn read(lines: &[&str]) -> (Vec<String>, bool) {
        let mut heard = Vec::new();
        let ended = read_review(
            lines.iter().map(|line| format!("{TAG} {line}")),
            || Some(7),
            |event| {
                heard.push(match event {
                    ReviewEvent::Answer { key, .. } => key,
                    ReviewEvent::Started { id, .. } => format!("start {id:?}"),
                    ReviewEvent::Ended { reason, .. } => reason,
                    other => format!("{other:?}"),
                })
            },
        );
        (heard, ended)
    }

    /// Studio closed during a review that then ended in the game: the next
    /// review's reader met that end first and stopped at it, so this review's
    /// answers went unread. Also when nothing had read the earlier start.
    #[test]
    fn an_earlier_reviews_end_is_passed_over() {
        let (heard, ended) = read(&[
            "REVIEW_START\t1\tid=6",
            "REVIEW\ta.dem\ta#1\tyes\t1\t2",
            "REVIEW_END\tdone\tid=6",
            "REVIEW_START\t2\tid=7",
            "REVIEW\tb.dem\tb#1\tyes\t1\t2",
            "REVIEW_END\tdone\tid=7",
            "REVIEW\tnot\tread\tyes\t1\t2",
        ]);
        assert_eq!(
            heard,
            ["start Some(6)", "a#1", "start Some(7)", "b#1", "done"]
        );
        assert!(ended);
        assert!(!read(&["REVIEW_END\tdone\tid=6"]).1);
    }

    /// Another reader took the start, the hook DLL is an older one, or the
    /// review couldn't start: its end still ends it.
    #[test]
    fn a_reviews_own_end_ends_it_without_its_start() {
        for end in ["done\tid=7", "done", "failed: could not read q.tsv"] {
            assert!(read(&[&format!("REVIEW_END\t{end}")]).1, "{end}");
        }
    }

    #[test]
    fn an_end_names_its_demo_and_its_review() {
        let ended = |rest: &str| parse_event(&format!("{TAG} REVIEW_END\tload_timeout{rest}"));
        let event = |demo: Option<&str>, id| {
            Some(ReviewEvent::Ended {
                reason: LOAD_TIMEOUT_REASON.to_string(),
                demo: demo.map(str::to_string),
                id,
            })
        };
        assert_eq!(
            ended("\tC:/a b.dem\tid=7"),
            event(Some("C:/a b.dem"), Some(7))
        );
        assert_eq!(ended("\tC:/a b.dem"), event(Some("C:/a b.dem"), None));
        assert_eq!(ended("\tid=7"), event(None, Some(7)));
        assert!(with_id("h\tgap=8\nrow\n", 7).starts_with("h\tgap=8\tid=7\nrow"));
    }

    /// The game's `review_lock::refused_label` line, and the JSON the
    /// frontend's review_mode.js reads (`kind`, `command`).
    #[test]
    fn a_refused_line_is_parsed() {
        let event = parse_event("[dod-studio] REVIEW_REFUSED\tviewdemo").unwrap();
        assert_eq!(
            event,
            ReviewEvent::Refused {
                command: "viewdemo".to_string()
            }
        );
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            serde_json::json!({ "kind": "refused", "command": "viewdemo" })
        );
        assert_eq!(parse_event("[dod-studio] REVIEW_REFUSED"), None);
    }

    #[test]
    fn start_and_end_are_parsed_and_other_markers_ignored() {
        assert_eq!(
            parse_event("[dod-studio] REVIEW_START\t12"),
            Some(ReviewEvent::Started {
                count: 12,
                id: None
            })
        );
        assert_eq!(
            parse_event("[dod-studio] REVIEW_END\tstopped"),
            Some(ReviewEvent::Ended {
                reason: "stopped".to_string(),
                demo: None,
                id: None,
            })
        );
        assert_eq!(
            parse_event("[dod-studio] REVIEW_END\tload_timeout\tG:/My Drive/a b.dem"),
            Some(ReviewEvent::Ended {
                reason: LOAD_TIMEOUT_REASON.to_string(),
                demo: Some("G:/My Drive/a b.dem".to_string()),
                id: None,
            })
        );
        assert_eq!(parse_event("[dod-studio] DEMO_START 1 2 3"), None);
        assert_eq!(parse_event("dodstudio-hooks events 1"), None);
        assert_eq!(
            parse_event("[dod-studio] REVIEW\ta\tb\tperhaps\t1\t1"),
            None
        );
    }
}
