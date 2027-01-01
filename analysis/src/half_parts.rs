//! Several demos that are one recording of a match half, split where the
//! recording player crashed and reconnected (#1646).
//!
//! Each reconnect starts a new demo file, so a half can come as three or
//! four short POV demos. Parts of one half are:
//!
//! - **One recorder:** the same POV player (SteamID). HLTV demos and players
//!   with a per-demo `CONNECTION_n` id are never joined.
//! - **One server and map:** the same map, and the same hostname, allowing
//!   for a suffix the server adds while a match runs (KTP's
//!   `K@R - Atlanta` becomes `K@R - Atlanta - KTP Match In Progress`).
//! - **One half of one match:** the clan-match grouping's same-half test
//!   ([`relation`]): the same players on the same sides. At least one part
//!   saw a clan match (`clan_match.rs`).
//! - **Back to back on the server clock:** the next part starts at most
//!   [`MAX_GAP_SECS`] after the last one ended. The server clock
//!   (`svc_time`) restarts at every map load, so a half replayed after a map
//!   reload, or the next half on a freshly loaded map, starts earlier on the
//!   clock and is never a continuation. Overlapping parts (two recordings of
//!   the same stretch) aren't either. A part's start is read from the server
//!   times it carried ([`start_clock`]), since a tech pause freezes the
//!   clock while the recording runs on. After a part that never saw a
//!   score (a warm-up piece) the gap must be short
//!   ([`WARM_UP_MAX_GAP_SECS`]): nothing else ties it to the next part's
//!   map load. Copies of one part (the same start) count once, the longest.
//! - **The match carries on:** neither team's score goes down from one part
//!   to the next, and the later part doesn't see the match go live again
//!   once the earlier one was live (a restart, or the next half on the same
//!   map). A warm-up piece followed by the part where the match goes live
//!   joins.
//!
//! File names and file dates are never read: copies carry copy times, and
//! names are whatever the recorder typed.
//!
//! Measured with `half_parts_tests.rs`'s real-demo test (#1646): on KTP
//! season 8 week 8 (dod_saints2_b2: stealth's halves in 3 and 2 parts,
//! dyelife's first half in 2, five single-file recorders as controls) and
//! WSOD25 and KTP week 7 negative controls, every split half found and
//! nothing else joined. Over the movie install's `dod` folder (493 demos,
//! 35 recorders) it adds three sets, each right by its contents: two 12-20 s
//! warm-up pieces on the second half's map load joined to that half (their
//! file names say h1), and a WSOD25 first half joined to the repaired copy
//! of its second part. Untested: a server that keeps its clock and scores
//! over a half-time without a map reload and without a new live (the
//! same-half test's side check is then the only guard).

use crate::Analysis;
use crate::match_group::{Features, Relation, relation};
use dod::Team;

/// Longest wait on the server clock between one part's end and the next
/// part's start. A crash, a game restart and a reconnect took 15-29 s in
/// the KTP week 8 demos; this leaves room for a slow restart or a long
/// queue at the server. A half replayed or the next one played on a fresh
/// map load is caught by the clock going back, not by this.
const MAX_GAP_SECS: f64 = 600.0;
/// Longest gap after a part that never saw a score (a warm-up piece). The
/// clock restarts at every map load, so a scoreless piece from one night
/// would otherwise join a half of the same teams on another; nothing but
/// the clock ties the two. Measured warm-up joins: 1.4, 8.6 and 29 s.
const WARM_UP_MAX_GAP_SECS: f64 = 60.0;
/// The next part may start this much before the last one ended on the
/// server clock, for frame times rounded at either end. More is an overlap:
/// two recordings of the same stretch, not one split in two.
const OVERLAP_SLACK_SECS: f64 = 1.0;

/// How sure the detection is that the parts are one half.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PartsConfidence {
    /// Every join has both teams' scores carried on from one part to the
    /// next, besides the server clock.
    Strong,
    /// At least one join rests on the server clock alone (a part with no
    /// score yet, such as a warm-up piece).
    Likely,
}

/// Demos that are one half split by reconnects, first part first.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HalfParts<I> {
    /// Two or more, in server-clock order.
    pub parts: Vec<I>,
    /// Lower-cased map name.
    pub map: String,
    /// The recording player's global id (SteamID64 or `PLAYER_<fid>`).
    pub recorder: String,
    /// The recording player's name in the last part.
    pub recorder_name: String,
    /// The first part's hostname, if it had one.
    pub server: Option<String>,
    /// How sure the grouping is that the parts belong to one half.
    pub confidence: PartsConfidence,
    /// What each join saw, for a tooltip or a log: "part 2 starts 15 s after
    /// part 1 on the server clock; scores 12-2 then 13-3".
    pub reason: String,
}

/// Why two demos of one recorder are not one half's parts in a row, for
/// the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotJoined {
    OtherServer,
    OtherHalf,
    /// The later part starts before the earlier one ended on the server
    /// clock: a map reload in between, or the same stretch twice.
    ClockWentBack,
    GapTooLong,
    /// The earlier part never saw a score and the later one starts more
    /// than [`WARM_UP_MAX_GAP_SECS`] after it.
    WarmUpGapTooLong,
    ScoreWentDown,
    /// The later part saw the match go live after the earlier was live.
    WentLiveAgain,
}

/// What one join saw.
struct Join {
    gap_secs: f64,
    /// `(earlier's last, later's first)` as "allied-axis", when both parts
    /// had scores.
    scores: Option<(String, String)>,
}

/// The teams a score can be kept for. A map's Allied side is US or British,
/// never both.
const TEAMS: [Team; 3] = [Team::Allies, Team::British, Team::Axis];

/// A hostname without its case and surrounding spaces.
fn host_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Same server: both hostnames known, and equal or one the other plus a
/// suffix after " - " (a status the server appends while a match runs).
/// Two known addresses that differ are two servers whatever the names say.
fn same_server(a: &Analysis, b: &Analysis) -> bool {
    if let (Some(x), Some(y)) = (&a.state.server_address, &b.state.server_address)
        && x != y
    {
        return false;
    }
    let (Some(x), Some(y)) = (&a.state.server_name, &b.state.server_name) else {
        return false;
    };
    let (x, y) = (host_key(x), host_key(y));
    if x.is_empty() || y.is_empty() {
        return false;
    }
    let (short, long) = if x.len() <= y.len() { (x, y) } else { (y, x) };
    long == short
        || long
            .strip_prefix(&short)
            .is_some_and(|rest| rest.starts_with(" - "))
}

/// Whether a team had scored by the demo's end.
fn has_scored(a: &Analysis) -> bool {
    TEAMS
        .iter()
        .any(|t| a.state.team_scores.last_score(t).is_some_and(|s| s > 0))
}

/// Whether the demo saw the match live before its end: it saw it go live,
/// or a team had scored.
fn was_live(a: &Analysis) -> bool {
    a.state.match_start_witnessed || has_scored(a)
}

/// The server clock when the recording started, from the times the demo
/// carried ([`AnalyzerState::recording_began`](crate::AnalyzerState)): not
/// from the first alone, which can be a round replayed from before the
/// recording, with the clock of then; nor from the end clock minus the
/// recording's length, which a KTP tech pause puts a minute early, as it
/// freezes the server clock while the recording runs on (#1646 review: 63 s
/// on a KTP season 9 demo).
///
/// A broken recording whose frames all carry the same time has nothing to tell
/// it by. There the earliest time is the nearest known: of several as early, a
/// chat line's before a score's or a round's.
fn start_clock(f: &Features) -> f64 {
    let s = &f.analysis.state;
    let began = s.recording_began();
    if !began.is_zero() {
        return began.as_secs_f64();
    }
    let rounds = s.rounds.iter().map(|round| match round {
        crate::Round::Active { start_time, .. } | crate::Round::Completed { start_time, .. } => {
            start_time
        }
    });
    s.chat_messages
        .iter()
        .map(|m| &m.time)
        .chain(s.team_scores.iter().map(|(time, _, _)| time))
        .chain(rounds)
        // A time read before the first `svc_time` has no server clock yet.
        .filter(|time| !time.viewdemo_offset.is_zero())
        .min_by_key(|time| time.real_offset)
        .map(|time| time.viewdemo_offset.saturating_sub(time.real_offset))
        .unwrap_or_default()
        .as_secs_f64()
}

/// "allied-axis" from `score(team)`, `None` unless both sides have one.
fn score_text(score: impl Fn(&Team) -> Option<i32>) -> Option<String> {
    let allied = score(&Team::Allies).or_else(|| score(&Team::British))?;
    let axis = score(&Team::Axis)?;
    Some(format!("{allied}-{axis}"))
}

/// Whether `b` carries on from `a` (both by one recorder on one map), and
/// what that rests on. `b_start` is `b`'s [`start_clock`].
fn join(a: &Features, b: &Features, b_start: f64) -> Result<Join, NotJoined> {
    if !same_server(a.analysis, b.analysis) {
        return Err(NotJoined::OtherServer);
    }
    if relation(a, b) != Relation::SameHalf {
        return Err(NotJoined::OtherHalf);
    }
    let gap_secs = b_start - a.clock_end;
    if gap_secs < -OVERLAP_SLACK_SECS {
        return Err(NotJoined::ClockWentBack);
    }
    if gap_secs > MAX_GAP_SECS {
        return Err(NotJoined::GapTooLong);
    }
    if gap_secs > WARM_UP_MAX_GAP_SECS && !has_scored(a.analysis) {
        return Err(NotJoined::WarmUpGapTooLong);
    }
    let (sa, sb) = (&a.analysis.state, &b.analysis.state);
    if sb.match_start_witnessed && was_live(a.analysis) {
        return Err(NotJoined::WentLiveAgain);
    }
    for team in &TEAMS {
        if let (Some(last), Some(first)) = (
            sa.team_scores.last_score(team),
            sb.team_scores.first_score(team),
        ) && first < last
        {
            return Err(NotJoined::ScoreWentDown);
        }
    }
    let last = score_text(|t| sa.team_scores.last_score(t));
    let first = score_text(|t| sb.team_scores.first_score(t));
    Ok(Join {
        gap_secs: gap_secs.max(0.0),
        scores: last.zip(first),
    })
}

/// Whether `a` (earlier) and `b` (later) are one half's parts in a row.
#[cfg(test)]
fn check_join(a: &Analysis, b: &Analysis) -> Result<(), NotJoined> {
    let fb = Features::of(b, None);
    join(&Features::of(a, None), &fb, start_clock(&fb)).map(|_| ())
}

/// A join's scores show the match carrying on: the earlier part ended with
/// a score the later one starts from. Ending at 0-0 (a warm-up) proves
/// nothing, since any later score is at least that.
fn has_score_evidence(j: &Join) -> bool {
    j.scores.as_ref().is_some_and(|(last, _)| last != "0-0")
}

fn describe(joins: &[Join]) -> String {
    joins
        .iter()
        .enumerate()
        .map(|(k, j)| {
            let mut s = format!(
                "part {} starts {:.0} s after part {} on the server clock",
                k + 2,
                j.gap_secs,
                k + 1
            );
            if let Some((last, first)) = &j.scores {
                s.push_str(&format!("; scores {last} then {first}"));
            }
            s
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The POV recorder's id, `None` for HLTV demos and per-demo ids.
fn pov_recorder(f: &Features) -> Option<String> {
    let id = f.recorder.as_ref()?;
    (f.analysis.demo_info.demo_type != "HLTV"
        && !id.starts_with("hltv:")
        && !id.starts_with("CONNECTION_"))
    .then(|| id.clone())
}

/// The recorder's name in `a`.
fn recorder_name(a: &Analysis, id: &str) -> String {
    a.state
        .players
        .iter()
        .find(|p| p.id.to_string() == id)
        .map(|p| p.name.clone())
        .unwrap_or_default()
}

/// A finished run of parts as a [`HalfParts`], when it is a clan match's
/// half of two or more parts.
fn run_to_parts<I: Clone>(
    demos: &[(I, &Analysis, Option<u64>)],
    features: &[Features],
    run: &[usize],
    joins: Vec<Join>,
) -> Option<HalfParts<I>> {
    if run.len() < 2
        || !run
            .iter()
            .any(|&i| features[i].analysis.state.clan_match_detected)
    {
        return None;
    }
    let first = &features[run[0]];
    let last = &features[run[run.len() - 1]];
    let recorder = pov_recorder(first)?;
    let confidence = if joins.iter().all(has_score_evidence) {
        PartsConfidence::Strong
    } else {
        PartsConfidence::Likely
    };
    Some(HalfParts {
        parts: run.iter().map(|&i| demos[i].0.clone()).collect(),
        map: first.map.clone(),
        recorder_name: recorder_name(last.analysis, &recorder),
        recorder,
        server: first.analysis.state.server_name.clone(),
        confidence,
        reason: describe(&joins),
    })
}

/// Finds the demos that are one half split by reconnects (see the module
/// docs for the rules). `demos` is `(id, analysis, file modified time)`, the
/// input of [`crate::group_matches`]; the time is not read. Returns each
/// split half with its parts in server-clock order, in the order of each
/// one's first part in `demos`. A demo is in at most one result; demos
/// that are whole halves are in none.
pub fn find_half_parts<I: Clone>(demos: &[(I, &Analysis, Option<u64>)]) -> Vec<HalfParts<I>> {
    let features: Vec<Features> = demos
        .iter()
        .map(|(_, a, _)| Features::of(a, None))
        .collect();
    let starts: Vec<f64> = features.iter().map(start_clock).collect();

    // One recorder on one map.
    let mut buckets: Vec<((String, String), Vec<usize>)> = Vec::new();
    for (i, f) in features.iter().enumerate() {
        let Some(recorder) = pov_recorder(f) else {
            continue;
        };
        let key = (recorder, f.map.clone());
        match buckets.iter_mut().find(|(k, _)| *k == key) {
            Some((_, members)) => members.push(i),
            None => buckets.push((key, vec![i])),
        }
    }

    let mut out: Vec<(usize, HalfParts<I>)> = Vec::new();
    for (_, members) in buckets {
        for (run, joins) in chains(&features, &starts, &members) {
            if let Some(parts) = run_to_parts(demos, &features, &run, joins) {
                out.push((run.iter().copied().min().unwrap_or(0), parts));
            }
        }
    }
    out.sort_by_key(|(first, _)| *first);
    out.into_iter().map(|(_, parts)| parts).collect()
}

/// `members` without the copies: demos that start within
/// [`OVERLAP_SLACK_SECS`] of each other on the server clock are one
/// recording (a damaged original and its repairs, or the same file twice).
/// Of each set the one whose clock runs longest stays (the complete copy),
/// the first listed on a tie. Without this, two copies would join each
/// other and leave the half without a head (#1646 review).
fn without_copies(starts: &[f64], features: &[Features], members: &[usize]) -> Vec<usize> {
    let mut kept: Vec<usize> = Vec::new();
    for &m in members {
        match kept
            .iter_mut()
            .find(|k| (starts[**k] - starts[m]).abs() <= OVERLAP_SLACK_SECS)
        {
            Some(k) => {
                if features[m].clock_end > features[*k].clock_end {
                    *k = m;
                }
            }
            None => kept.push(m),
        }
    }
    kept
}

/// The chains of parts among one recorder's demos on one map, each part
/// followed by the one that carries on from it soonest. Every pair is
/// tried, not just neighbours in clock order: one player's demos of other
/// matches on the same map fall between a half's parts on the clock, since
/// each map load restarts it. A part is taken by its closest predecessor;
/// on a tie the earlier demo in the input wins.
fn chains(
    features: &[Features],
    starts: &[f64],
    members: &[usize],
) -> Vec<(Vec<usize>, Vec<Join>)> {
    let members = without_copies(starts, features, members);
    let mut links: Vec<(f64, usize, usize, Join)> = Vec::new();
    for &a in &members {
        for &b in &members {
            if a != b
                && let Ok(j) = join(&features[a], &features[b], starts[b])
            {
                links.push((j.gap_secs, a, b, j));
            }
        }
    }
    links.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.2.cmp(&y.2)).then(x.1.cmp(&y.1)));
    let mut next: std::collections::HashMap<usize, (usize, Join)> = Default::default();
    let mut has_prev = std::collections::HashSet::new();
    for (_, a, b, j) in links {
        if next.contains_key(&a) || has_prev.contains(&b) {
            continue;
        }
        has_prev.insert(b);
        next.insert(a, (b, j));
    }

    let mut out = Vec::new();
    let mut heads: Vec<usize> = members
        .iter()
        .copied()
        .filter(|m| next.contains_key(m) && !has_prev.contains(m))
        .collect();
    heads.sort_unstable();
    for head in heads {
        let (mut run, mut joins) = (vec![head], Vec::new());
        let mut at = head;
        // A part is in one chain at most, so a chain ends within `members`.
        while let Some((b, j)) = next.remove(&at) {
            run.push(b);
            joins.push(j);
            at = b;
        }
        out.push((run, joins));
    }
    out
}

#[cfg(test)]
#[path = "half_parts_tests.rs"]
mod tests;
