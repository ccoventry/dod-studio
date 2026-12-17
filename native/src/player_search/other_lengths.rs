//! One row per recording in Find by Player (#2075): matches whose demos are
//! the same recording at other lengths (a trim, a cut, a repaired copy, a
//! Split Maps first piece; `super::recording`) fold into the longest, which
//! lists the rest as its other lengths, the way a demo lists its exact copies.

use super::{DemoMatch, OtherLength};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// `matches`, each with its roster's recording key, folded: every group of
/// matches with one recording key and one kind of match becomes its longest
/// match (no length counts as shortest; equal lengths go by path), the
/// others in its `other_lengths`, longest first. A match without a key
/// stays as it is. Order: the input's, each group where its first match was.
pub fn fold(matches: Vec<(Option<String>, DemoMatch)>) -> Vec<DemoMatch> {
    let mut groups: Vec<Vec<DemoMatch>> = Vec::new();
    let mut group_of: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (recording, found) in matches {
        let Some(recording) = recording else {
            groups.push(vec![found]);
            continue;
        };
        let kind = format!("{:?}", found.kind);
        match group_of.get(&(recording.clone(), kind.clone())) {
            Some(&i) => groups[i].push(found),
            None => {
                group_of.insert((recording, kind), groups.len());
                groups.push(vec![found]);
            }
        }
    }
    groups.into_iter().map(longest_first).collect()
}

/// The group's longest match, holding the others.
fn longest_first(mut group: Vec<DemoMatch>) -> DemoMatch {
    group.sort_by(|a, b| longer(a, b).then_with(|| a.path.cmp(&b.path)));
    let mut shown = group.remove(0);
    shown.other_lengths = group
        .into_iter()
        .map(|m| OtherLength {
            path: m.path,
            copies: m.copies,
            key: m.key,
            length_secs: m.length_secs,
        })
        .collect();
    shown
}

/// `a` before `b` when it is longer; no length is shorter than any.
fn longer(a: &DemoMatch, b: &DemoMatch) -> Ordering {
    let secs = |m: &DemoMatch| m.length_secs.filter(|s| s.is_finite());
    match (secs(a), secs(b)) {
        (Some(x), Some(y)) => y.total_cmp(&x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::super::matching::MatchKind;
    use super::super::roster::DemoType;
    use super::*;

    fn found(path: &str, secs: Option<f32>, kind: MatchKind) -> DemoMatch {
        DemoMatch {
            path: path.into(),
            copies: vec![format!("{path}.copy")],
            key: format!("key-{path}"),
            kind,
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
        }
    }

    fn rec(key: &str) -> Option<String> {
        Some(key.into())
    }

    #[test]
    fn trims_of_one_recording_fold_into_the_longest_with_the_rest_longest_first() {
        let folded = fold(vec![
            (rec("r1"), found("a_trim.dem", Some(5.0), MatchKind::InHltv)),
            (
                rec("r1"),
                found("b_whole.dem", Some(2629.1), MatchKind::InHltv),
            ),
            (rec("r1"), found("c_cut.dem", None, MatchKind::InHltv)),
            (
                rec("r1"),
                found("d_half.dem", Some(1340.3), MatchKind::InHltv),
            ),
        ]);

        assert_eq!(folded.len(), 1);
        assert_eq!(folded[0].path, "b_whole.dem");
        let others: Vec<(&str, Option<f32>)> = folded[0]
            .other_lengths
            .iter()
            .map(|o| (o.path.as_str(), o.length_secs))
            .collect();
        assert_eq!(
            others,
            [
                ("d_half.dem", Some(1340.3)),
                ("a_trim.dem", Some(5.0)),
                ("c_cut.dem", None)
            ]
        );
        assert_eq!(folded[0].other_lengths[0].key, "key-d_half.dem");
        assert_eq!(folded[0].other_lengths[0].copies, ["d_half.dem.copy"]);
    }

    #[test]
    fn other_recordings_and_demos_without_a_key_stay_rows_of_their_own() {
        let folded = fold(vec![
            (rec("r1"), found("a.dem", Some(10.0), MatchKind::InHltv)),
            (rec("r2"), found("b.dem", Some(20.0), MatchKind::InHltv)),
            (None, found("c.dem", Some(30.0), MatchKind::InHltv)),
            (None, found("d.dem", Some(30.0), MatchKind::InHltv)),
        ]);

        let paths: Vec<&str> = folded.iter().map(|m| m.path.as_str()).collect();
        assert_eq!(paths, ["a.dem", "b.dem", "c.dem", "d.dem"]);
        assert!(folded.iter().all(|m| m.other_lengths.is_empty()));
    }

    #[test]
    fn one_recording_matched_two_ways_is_not_folded() {
        let folded = fold(vec![
            (rec("r1"), found("a.dem", Some(10.0), MatchKind::Recorded)),
            (rec("r1"), found("b.dem", Some(20.0), MatchKind::InPov)),
        ]);
        assert_eq!(folded.len(), 2);
    }

    #[test]
    fn equal_lengths_show_the_first_path() {
        let folded = fold(vec![
            (rec("r1"), found("z.dem", Some(10.0), MatchKind::InHltv)),
            (rec("r1"), found("a.dem", Some(10.0), MatchKind::InHltv)),
        ]);
        assert_eq!(folded[0].path, "a.dem");
        assert_eq!(folded[0].other_lengths[0].path, "z.dem");
    }
}
