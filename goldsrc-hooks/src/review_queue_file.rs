//! The review's queue file (#623): what Studio writes for `ds_demo_review
//! start` and how the review reads it.
//!
//! [`QUEUE_HEADER`] on the first line, optionally followed by tab-separated
//! `key=value` options ([`Options`]), then one highlight per line, tab
//! separated: the demo's full path, Studio's key for the row, the player,
//! each kill's time on the demo player's clock (comma separated), the kill
//! range's first and last kill (from 1), the answer already given (`yes`,
//! `maybe`, `no` or `-`), the note, and, for an HLTV demo, the player's
//! number (#822; `-` or missing for a POV demo), and each kill's victim and
//! weapon ([`KILL_SEP`] between kills, [`PART_SEP`] between a kill's two;
//! #1140; empty or missing from an older Studio), and each kill's time in
//! the recording, as a Highlight Details card reads it (comma
//! separated; #1601; missing from an older Studio). The review starts at the
//! first highlight: Studio's Review box decides what the queue holds, so
//! picking up where a review left off is its Unmarked choice. A header's
//! `from=<seconds>` starts it at the first highlight whose first kill is at
//! or after that time instead (#1142's From here); Back still reaches the
//! ones before. A header's `check=<size>:<modified>:<path>`, one per demo, is
//! that demo's file as Studio last saw it ([`parse_checks`], #1978; missing
//! from an older Studio, ignored by an older hook DLL). A header's
//! `id=<number>` is which review this is: the lines on its start and its end
//! carry it back ([`with_id`]), as one that ended while Studio was closed is
//! read by the next review.

use std::collections::HashMap;

use crate::demo_check::DemoStamp;
use crate::review::{Highlight, KillDetail, Options, Verdict};

/// The queue file's first line.
pub(crate) const QUEUE_HEADER: &str = "dodstudio-review 1";

/// Between two kills in the queue's details field, and between a kill's
/// victim and weapon: control characters, which Studio keeps out of every
/// name. Must match `native::review_queue::KILL_SEP` and `PART_SEP`.
pub(crate) const KILL_SEP: char = '\u{1f}';
pub(crate) const PART_SEP: char = '\u{1e}';

/// The details field, or none when it is missing or doesn't hold one entry
/// per kill.
pub(crate) fn parse_details(field: Option<&str>, count: usize) -> Vec<KillDetail> {
    let Some(field) = field.filter(|f| !f.trim().is_empty()) else {
        return Vec::new();
    };
    let details: Vec<KillDetail> = field
        .split(KILL_SEP)
        .map(|kill| {
            let (victim, weapon) = kill.split_once(PART_SEP).unwrap_or((kill, ""));
            KillDetail {
                victim: victim.trim().to_string(),
                weapon: weapon.trim().to_string(),
            }
        })
        .collect();
    if details.len() == count {
        details
    } else {
        Vec::new()
    }
}

/// The kills' times in the recording (#1601), or none when the field is
/// missing, unreadable or doesn't hold one time per kill: the box then works
/// the duration out from the demo player's clock instead.
pub(crate) fn parse_kill_seconds(field: Option<&str>, count: usize) -> Vec<f64> {
    let times: Option<Vec<f64>> = field.map(|f| {
        f.split(',')
            .map(|t| t.trim().parse::<f64>().ok().filter(|t| t.is_finite()))
            .collect::<Option<Vec<f64>>>()
            .unwrap_or_default()
    });
    times.filter(|t| t.len() == count).unwrap_or_default()
}

/// The header line's `key=value` options. Unknown keys and bad values are
/// ignored, so an older or newer Studio still gets a review.
pub(crate) fn parse_options<'a>(fields: impl Iterator<Item = &'a str>) -> Options {
    let mut options = Options::default();
    for field in fields {
        match field.trim().split_once('=') {
            Some(("gap", v)) => {
                if let Ok(gap) = v.trim().parse::<f64>()
                    && gap.is_finite()
                {
                    options.gap = gap.clamp(0.0, 600.0);
                }
            }
            Some(("speed", v)) => {
                if let Ok(speed) = v.trim().parse::<f32>()
                    && speed.is_finite()
                {
                    options.speed = speed.clamp(1.0, 16.0);
                }
            }
            Some(("from", v)) => {
                options.from = v
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|from| from.is_finite() && *from >= 0.0);
            }
            Some((ID_KEY, v)) => options.id = v.trim().parse().ok(),
            _ => {}
        }
    }
    options
}

/// The header option that says which review a queue file is, and the field
/// that says it back. Must match `native::review_queue::ID_KEY`.
pub(crate) const ID_KEY: &str = "id";

/// An events-pipe line on a review's start or end, saying which review.
/// Nothing is added for a queue from an older Studio, which gave no id.
pub(crate) fn with_id(line: &str, id: Option<u64>) -> String {
    id.map_or_else(|| line.to_string(), |id| format!("{line}\t{ID_KEY}={id}"))
}

/// The header option with one demo's [`DemoStamp`] and path. Must match
/// `native::patch::handed_demos::REVIEW_CHECK`.
pub(crate) const CHECK_KEY: &str = "check";

/// Each demo's file as Studio last saw it, by the path its highlights name.
/// One that can't be read is left out: its demo then plays unchecked.
pub(crate) fn parse_checks(text: &str) -> HashMap<String, DemoStamp> {
    let header = text.lines().next().unwrap_or("");
    header
        .split('\t')
        .filter_map(|field| {
            let (key, check) = field.trim().split_once('=')?;
            if key != CHECK_KEY {
                return None;
            }
            // The path holds a colon of its own (`C:/`).
            let (size, rest) = check.split_once(':')?;
            let (modified, demo) = rest.split_once(':')?;
            let stamp = DemoStamp::parse(&format!("{size}:{modified}"))?;
            Some((demo.trim().to_string(), stamp))
        })
        .collect()
}

/// Reads a queue file.
pub(crate) fn parse_queue(text: &str) -> Result<(Vec<Highlight>, Options), String> {
    let mut lines = text.lines();
    let mut header = lines.next().unwrap_or("").split('\t');
    if header.next().map(str::trim) != Some(QUEUE_HEADER) {
        return Err(format!("not a review queue (no \"{QUEUE_HEADER}\" line)"));
    }
    let options = parse_options(header);
    let mut queue = Vec::new();
    for (n, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 7 {
            return Err(format!(
                "line {} has {} fields, fewer than the 7 a highlight needs",
                n + 2,
                fields.len()
            ));
        }
        let kills = fields[3]
            .split(',')
            .filter(|t| !t.trim().is_empty())
            .map(|t| t.trim().parse::<f64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| format!("line {}: kill times {:?}", n + 2, fields[3]))?;
        if kills.is_empty() {
            return Err(format!("line {}: no kill times", n + 2));
        }
        let count = kills.len();
        let from = fields[4]
            .trim()
            .parse::<usize>()
            .unwrap_or(1)
            .clamp(1, count);
        let to = fields[5]
            .trim()
            .parse::<usize>()
            .unwrap_or(count)
            .clamp(from, count);
        let verdict = match fields[6].trim() {
            "yes" => Some(Verdict::Yes),
            "maybe" => Some(Verdict::Maybe),
            "no" => Some(Verdict::No),
            _ => None,
        };
        queue.push(Highlight {
            demo: fields[0].trim().to_string(),
            key: fields[1].trim().to_string(),
            player: fields[2].trim().to_string(),
            kills,
            from,
            to,
            verdict,
            note: fields
                .get(7)
                .map_or(String::new(), |n| n.trim().to_string()),
            spectate: fields
                .get(8)
                .and_then(|n| n.trim().parse::<i32>().ok())
                .filter(|n| (1..=32).contains(n)),
            details: parse_details(fields.get(9).copied(), count),
            kill_seconds: parse_kill_seconds(fields.get(10).copied(), count),
        });
    }
    if queue.is_empty() {
        return Err("the queue has no highlights".to_string());
    }
    Ok((queue, options))
}
