//! A side's clan tag, read from its players' names (#445).
//!
//! Demos don't carry clan names, but players tag their names. The tag is the
//! longest start (or end) that most of a side's names share, cleaned down to
//! letters, digits and single spaces. "Most" is at least 60% and at least 3
//! players, so one untagged ringer doesn't break it. Measured on the movie
//! install's analyzer cache (2026-09-28): a tag for 117 of 120 team rosters,
//! the 3 misses being mixed or untagged teams.

use crate::{AnalyzerState, Player};
use dod::Team;
use std::collections::HashMap;

/// Fewest names that must share a part for it to count.
const MIN_PLAYERS: usize = 3;
/// Share of a side's names that must share a part for it to count.
const MIN_SHARE: f64 = 0.6;
/// A cleaned part shorter than this (in characters) is not a tag.
const MIN_TAG_CHARS: usize = 2;

/// One playing side of a demo and the tag found on it, if any.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TeamTag {
    /// "Allies", "British" or "Axis".
    pub side: String,
    /// The clan tag, or none when no part of the names is shared enough.
    pub tag: Option<String>,
}

/// The tag shared by most of `names`, or `None` when there isn't one.
///
/// Identical names count once. When both a shared start and a shared end
/// qualify, the longer cleaned one wins, the start on a tie.
pub fn detect_team_tag<S: AsRef<str>>(names: &[S]) -> Option<String> {
    let mut unique: Vec<Vec<char>> = Vec::new();
    for name in names {
        let chars: Vec<char> = name.as_ref().chars().collect();
        if !unique.contains(&chars) {
            unique.push(chars);
        }
    }
    let needed = MIN_PLAYERS.max((unique.len() as f64 * MIN_SHARE).ceil() as usize);
    if unique.len() < needed {
        return None;
    }

    let start = clean_tag(&shared_start(&unique, needed));
    let reversed: Vec<Vec<char>> = unique
        .iter()
        .map(|n| n.iter().rev().copied().collect())
        .collect();
    let mut end_chars = shared_start(&reversed, needed);
    end_chars.reverse();
    let end = clean_tag(&end_chars);

    let start_len = start.chars().count();
    let end_len = end.chars().count();
    if start_len >= MIN_TAG_CHARS && start_len >= end_len {
        Some(start)
    } else if end_len >= MIN_TAG_CHARS {
        Some(end)
    } else {
        None
    }
}

/// The longest start at least `needed` of `names` share. Since `needed` is
/// over half, at most one group of names can reach it at each length.
fn shared_start(names: &[Vec<char>], needed: usize) -> Vec<char> {
    let mut best: &[char] = &[];
    let longest = names.iter().map(Vec::len).max().unwrap_or(0);
    for len in 1..=longest {
        let mut counts: HashMap<&[char], usize> = HashMap::new();
        for name in names.iter().filter(|n| n.len() >= len) {
            *counts.entry(&name[..len]).or_default() += 1;
        }
        match counts.into_iter().find(|&(_, count)| count >= needed) {
            Some((start, _)) => best = start,
            None => break,
        }
    }
    best.to_vec()
}

/// Keeps letters (accented ones too), digits and single spaces, drops
/// everything else, and trims: `[g/s/k/i/L/L]_` gives `gskiLL`.
pub fn clean_tag(part: &[char]) -> String {
    let mut out = String::new();
    for &c in part {
        if c.is_alphanumeric() {
            out.push(c);
        } else if c.is_whitespace() && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim_end().to_string()
}

/// The side `player` played: their team at the end of the demo, or for one who
/// had gone to the spectators by then, the side of their last kill or death. So
/// it is the demo's last half, as the other players' teams are, and not the
/// side with the most kills and deaths, by which `match_group` tells which half
/// a demo is.
pub fn side_played<'a>(state: &'a AnalyzerState, player: &'a Player) -> Option<&'a Team> {
    let playing = |team: &'a Option<Team>| team.as_ref().filter(|t| t.is_playing());
    playing(&player.team).or_else(|| {
        state.kill_positions.iter().rev().find_map(|kill| {
            if kill.killer.as_ref() == Some(&player.id) {
                playing(&kill.killer_team)
            } else if kill.victim.as_ref() == Some(&player.id) {
                playing(&kill.victim_team)
            } else {
                None
            }
        })
    })
}

/// Each playing side of the demo with its tag, Allied side first; a side
/// nobody played on is left out.
pub fn team_tags(state: &AnalyzerState) -> Vec<TeamTag> {
    let mut allied: Vec<&str> = Vec::new();
    let mut axis: Vec<&str> = Vec::new();
    let mut british = state.allies_are_british;
    for player in &state.players {
        match side_played(state, player) {
            Some(Team::Allies) => allied.push(&player.name),
            Some(Team::British) => {
                british = true;
                allied.push(&player.name);
            }
            Some(Team::Axis) => axis.push(&player.name),
            _ => {}
        }
    }
    let mut tags = Vec::new();
    if !allied.is_empty() {
        tags.push(TeamTag {
            side: if british { "British" } else { "Allies" }.to_string(),
            tag: detect_team_tag(&allied),
        });
    }
    if !axis.is_empty() {
        tags.push(TeamTag {
            side: "Axis".to_string(),
            tag: detect_team_tag(&axis),
        });
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(names: &[&str]) -> Option<String> {
        detect_team_tag(names)
    }

    #[test]
    fn the_issue_examples() {
        assert_eq!(
            tag(&[
                "dicE[: :]warchyld[dd]",
                "dicE[: :]m00cat :D",
                "dicE[: :]Hobo",
                "dicE[: :]zeph",
            ]),
            Some("dicE".into())
        );
        assert_eq!(
            tag(&["-={TEK}=- Gorilla[bc]", "-={TEK}=- Khoi", "-={TEK}=- Rast"]),
            Some("TEK".into())
        );
        assert_eq!(
            tag(&["choochoo ° baronn", "choochoo ° TillJim", "choochoo ° Wez"]),
            Some("choochoo".into())
        );
        assert_eq!(
            tag(&[
                "r3c0i1 has bad manners",
                "cory has bad manners| rip rdk",
                "krod has bad manners",
                "Pyro has bad manners",
            ]),
            Some("has bad manners".into())
        );
    }

    #[test]
    fn the_majority_spelling_wins_and_accents_are_kept() {
        assert_eq!(
            tag(&[
                "-#över. joniii",
                "-#over. KumKum",
                "-#over. Zed",
                "-#over. Bo"
            ]),
            Some("over".into())
        );
        assert_eq!(
            tag(&[
                "-#över. joniii",
                "-#över. KumKum",
                "-#över. Zed",
                "-#over. Bo"
            ]),
            Some("över".into())
        );
    }

    #[test]
    fn one_untagged_ringer_does_not_break_it() {
        assert_eq!(
            tag(&[
                "[g/s/k/i/L/L]_a",
                "[g/s/k/i/L/L]_b",
                "[g/s/k/i/L/L]_c",
                "ringer",
                "[g/s/k/i/L/L]_d"
            ]),
            Some("gskiLL".into())
        );
    }

    #[test]
    fn needs_sixty_percent_and_three_players() {
        // Two of two share it, but two is not enough players.
        assert_eq!(tag(&["[AB] x", "[AB] y"]), None);
        // Three of six is half, under 60%.
        assert_eq!(tag(&["[AB] x", "[AB] y", "[AB] z", "p", "q", "r"]), None);
        // Four of six is 67%.
        assert_eq!(
            tag(&["[AB] x", "[AB] y", "[AB] z", "[AB] w", "q", "r"]),
            Some("AB".into())
        );
    }

    #[test]
    fn identical_names_count_once() {
        assert_eq!(tag(&["[AB] x", "[AB] x", "[AB] x", "p", "q"]), None);
    }

    #[test]
    fn a_part_under_two_characters_is_not_a_tag() {
        assert_eq!(tag(&["x.one", "x.two", "x.three"]), None);
        assert_eq!(tag(&["alpha", "bravo", "charlie"]), None);
        assert_eq!(tag(&[] as &[&str]), None);
    }

    #[test]
    fn cleaning_keeps_letters_digits_and_single_spaces() {
        let clean = |s: &str| clean_tag(&s.chars().collect::<Vec<_>>());
        assert_eq!(clean("[g/s/k/i/L/L]_"), "gskiLL");
        assert_eq!(clean("dicE[: :]"), "dicE");
        assert_eq!(clean("  a  -  b  "), "a b");
        assert_eq!(clean("-#över. "), "över");
        assert_eq!(clean("pb j"), "pb j");
        assert_eq!(clean("[]"), "");
    }

    #[test]
    fn a_start_and_an_end_the_longer_wins() {
        assert_eq!(
            tag(&["=AB= x -longtag-", "=AB= y -longtag-", "=AB= z -longtag-"]),
            Some("longtag".into())
        );
        assert_eq!(
            tag(&["=AB= x -CD-", "=AB= y -CD-", "=AB= z -CD-"]),
            Some("AB".into())
        );
    }

    /// Three players with a tag each side; one kills and one dies, then both go
    /// to the spectators before the demo ends.
    #[test]
    fn players_who_end_as_spectators_count_on_the_side_they_played() {
        let mut state = AnalyzerState::default();
        for (slot, name) in (0..).zip(["[AB] kim", "[AB] lou", "[AB] max"]) {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(Team::Axis);
            state.players.push(player);
        }
        for (slot, name) in (3..).zip(["[CD] pat", "[CD] rio", "[CD] sky"]) {
            let mut player = Player::new_mock(slot, name);
            player.team = Some(Team::Allies);
            state.players.push(player);
        }
        let Ok(kill) = dod::UserMessage::new(b"DeathMsg", &[1, 4, 10]) else {
            panic!("DeathMsg did not parse");
        };
        let event = crate::AnalyzerEvent::UserMessage(kill);
        crate::position::use_position_updates(&mut state, &event);
        state.players[0].team = Some(Team::Spectators);
        state.players[3].team = Some(Team::Spectators);
        let tags: Vec<_> = team_tags(&state)
            .into_iter()
            .map(|t| (t.side, t.tag))
            .collect();
        assert_eq!(
            tags,
            [
                ("Allies".to_string(), Some("CD".to_string())),
                ("Axis".to_string(), Some("AB".to_string()))
            ]
        );
    }

    /// A demo of both halves: the other players' teams are the second half's.
    #[test]
    fn a_player_who_swapped_sides_and_ends_as_spectator_counts_on_the_last_one() {
        let mut state = AnalyzerState::default();
        for (slot, team) in [(0, Team::Axis), (1, Team::Allies)] {
            let mut player = Player::new_mock(slot, &format!("player {slot}"));
            player.team = Some(team);
            state.players.push(player);
        }
        for _half in 0..2 {
            let Ok(kill) = dod::UserMessage::new(b"DeathMsg", &[1, 2, 10]) else {
                panic!("DeathMsg did not parse");
            };
            let event = crate::AnalyzerEvent::UserMessage(kill);
            crate::position::use_position_updates(&mut state, &event);
            let (first, second) = state.players.split_at_mut(1);
            std::mem::swap(&mut first[0].team, &mut second[0].team);
        }
        for player in &mut state.players {
            player.team = Some(Team::Spectators);
        }
        // A death told after the move is stamped with the spectators, and says nothing.
        let Ok(late) = dod::UserMessage::new(b"DeathMsg", &[1, 2, 10]) else {
            panic!("DeathMsg did not parse");
        };
        let event = crate::AnalyzerEvent::UserMessage(late);
        crate::position::use_position_updates(&mut state, &event);
        let sides: Vec<_> = state
            .players
            .iter()
            .map(|p| side_played(&state, p).cloned())
            .collect();
        assert_eq!(sides, [Some(Team::Allies), Some(Team::Axis)]);
    }
}
