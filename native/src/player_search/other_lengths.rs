//! One row per recording in Find by Player (#2075): demos that are the same
//! recording at other lengths (a trim, a cut, a repaired copy, a Split Maps
//! first piece; `super::recording`) fold into the longest one the player is
//! in, which lists the rest as its other lengths, the way a demo lists its
//! exact copies. Every file of the recording counts, the player in it or not,
//! so a trim cut before they joined is still listed (and found in the
//! project) whatever name was searched.

use super::{DemoMatch, OtherLength};
use std::cmp::Ordering;
use std::collections::HashMap;

/// One demo found under the searched folders: its file, its roster's
/// recording key, and its match when the player is in it.
pub struct Candidate {
    pub recording: Option<String>,
    pub file: OtherLength,
    /// How much of the recording the file holds, in bytes: its size, or where
    /// the zeros begin that a copy that stopped part way ends in.
    pub data_bytes: u64,
    pub found: Option<DemoMatch>,
}

/// The matches, folded: the candidates sharing a recording key in which the
/// player is in at least one become the fullest such one's row
/// ([`longer_first`]), every other file of the recording in its
/// `other_lengths`, in the same order. A match without a key stays as it
/// is; a candidate without a match only ever shows as another length.
pub fn fold(candidates: Vec<Candidate>) -> Vec<DemoMatch> {
    let mut rows = Vec::new();
    let mut by_recording: HashMap<String, Vec<Candidate>> = HashMap::new();
    for c in candidates {
        match c.recording.clone() {
            Some(recording) => by_recording.entry(recording).or_default().push(c),
            None => rows.extend(c.found),
        }
    }
    for mut group in by_recording.into_values() {
        group.sort_by(longer_first);
        let Some(shown) = group.iter().position(|c| c.found.is_some()) else {
            continue;
        };
        let Some(mut row) = group.remove(shown).found else {
            continue;
        };
        row.other_lengths = group.into_iter().map(|c| c.file).collect();
        rows.push(row);
    }
    rows
}

/// The order a recording's files are listed in, fullest first: by the bytes
/// they hold, since every file of one recording is its start up to some point
/// (a file without a directory, often a recording that never finished, may be
/// the fullest and has no length; a copy that stopped part way has its full
/// size, the rest zeros); then by length, none counting as shortest; then by
/// path. A total order, as `sort_by` needs.
fn longer_first(a: &Candidate, b: &Candidate) -> Ordering {
    let secs = |c: &Candidate| c.file.length_secs.filter(|s| s.is_finite());
    let by_length = match (secs(a), secs(b)) {
        (Some(x), Some(y)) => y.total_cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    b.data_bytes
        .cmp(&a.data_bytes)
        .then(by_length)
        .then_with(|| a.file.path.cmp(&b.file.path))
}

#[cfg(test)]
mod tests {
    use super::super::matching::MatchKind;
    use super::super::roster::DemoType;
    use super::*;

    fn file(path: &str, secs: Option<f32>) -> OtherLength {
        OtherLength {
            path: path.into(),
            copies: vec![format!("{path}.copy")],
            key: format!("key-{path}"),
            end: None,
            length_secs: secs,
        }
    }

    fn found(path: &str, secs: Option<f32>) -> DemoMatch {
        DemoMatch {
            path: path.into(),
            copies: vec![format!("{path}.copy")],
            key: format!("key-{path}"),
            end: None,
            kind: MatchKind::InHltv,
            demo_type: DemoType::Hltv,
            map: "dod_armory_b6".into(),
            maps: vec!["dod_armory_b6".into()],
            length_secs: secs,
            recorder_name: None,
            recorder_id: None,
            recorder_names: Vec::new(),
            hltv_name: Some("Philly LAN Server 1 - HLTV".into()),
            player_name: "m00cat".into(),
            other_lengths: Vec::new(),
            same_match: None,
        }
    }

    /// A demo of `recording`, `data_bytes` long, the player in it when
    /// `matched`.
    fn demo(
        recording: Option<&str>,
        path: &str,
        secs: Option<f32>,
        data_bytes: u64,
        matched: bool,
    ) -> Candidate {
        Candidate {
            recording: recording.map(str::to_string),
            file: file(path, secs),
            data_bytes,
            found: matched.then(|| found(path, secs)),
        }
    }

    fn sorted(mut rows: Vec<DemoMatch>) -> Vec<DemoMatch> {
        rows.sort_by(|a, b| a.path.cmp(&b.path));
        rows
    }

    fn others(row: &DemoMatch) -> Vec<&str> {
        row.other_lengths.iter().map(|o| o.path.as_str()).collect()
    }

    #[test]
    fn trims_of_one_recording_fold_into_the_longest_with_the_rest_longest_first() {
        let folded = fold(vec![
            demo(Some("r1"), "a_trim.dem", Some(5.0), 130_000, true),
            demo(Some("r1"), "b_whole.dem", Some(2629.1), 54_000_000, true),
            demo(Some("r1"), "c_cut.dem", None, 1_000_000, true),
            demo(Some("r1"), "d_half.dem", Some(1340.3), 26_000_000, true),
        ]);

        assert_eq!(folded.len(), 1);
        assert_eq!(folded[0].path, "b_whole.dem");
        assert_eq!(
            others(&folded[0]),
            ["d_half.dem", "c_cut.dem", "a_trim.dem"]
        );
        assert_eq!(folded[0].other_lengths[0].key, "key-d_half.dem");
        assert_eq!(folded[0].other_lengths[0].copies, ["d_half.dem.copy"]);
    }

    #[test]
    fn other_recordings_and_demos_without_a_key_stay_rows_of_their_own() {
        let folded = sorted(fold(vec![
            demo(Some("r1"), "a.dem", Some(10.0), 10, true),
            demo(Some("r2"), "b.dem", Some(20.0), 20, true),
            demo(None, "c.dem", Some(30.0), 30, true),
            demo(None, "d.dem", Some(30.0), 30, true),
            demo(None, "e.dem", Some(30.0), 30, false),
        ]));

        let paths: Vec<&str> = folded.iter().map(|m| m.path.as_str()).collect();
        assert_eq!(paths, ["a.dem", "b.dem", "c.dem", "d.dem"]);
        assert!(folded.iter().all(|m| m.other_lengths.is_empty()));
    }

    #[test]
    fn a_file_the_player_is_not_in_is_still_an_other_length() {
        // A trim cut before the player joined: not a match itself.
        let folded = fold(vec![
            demo(Some("r1"), "whole.dem", Some(2629.1), 54_000_000, true),
            demo(Some("r1"), "trim_5s.dem", Some(5.0), 130_000, false),
        ]);
        assert_eq!(folded.len(), 1);
        assert_eq!(others(&folded[0]), ["trim_5s.dem"]);
    }

    #[test]
    fn the_row_is_the_longest_file_the_player_is_in() {
        let folded = fold(vec![
            demo(Some("r1"), "long.dem", Some(100.0), 100, false),
            demo(Some("r1"), "short.dem", Some(50.0), 50, true),
        ]);
        assert_eq!(folded[0].path, "short.dem");
        assert_eq!(others(&folded[0]), ["long.dem"]);
    }

    #[test]
    fn a_recording_the_player_is_in_nowhere_makes_no_row() {
        let folded = fold(vec![
            demo(Some("r1"), "a.dem", Some(10.0), 10, false),
            demo(Some("r1"), "b.dem", Some(20.0), 20, false),
        ]);
        assert!(folded.is_empty());
    }

    #[test]
    fn without_a_length_the_bigger_file_is_the_longer() {
        // A recording that never finished (no directory) and an end trim of
        // it with one: the unfinished original is the row.
        let folded = fold(vec![
            demo(Some("r1"), "trim.dem", Some(600.0), 20_000_000, true),
            demo(Some("r1"), "unfinished.dem", None, 90_000_000, true),
        ]);
        assert_eq!(folded[0].path, "unfinished.dem");
        // Two without a length go by size, not by path.
        let folded = fold(vec![
            demo(Some("r2"), "a_small.dem", None, 1_000, true),
            demo(Some("r2"), "z_big.dem", None, 9_000, true),
        ]);
        assert_eq!(folded[0].path, "z_big.dem");
    }

    #[test]
    fn equal_lengths_and_sizes_show_the_first_path() {
        let folded = fold(vec![
            demo(Some("r1"), "z.dem", Some(10.0), 10, true),
            demo(Some("r1"), "a.dem", Some(10.0), 10, true),
        ]);
        assert_eq!(folded[0].path, "a.dem");
        assert_eq!(others(&folded[0]), ["z.dem"]);
    }
}
