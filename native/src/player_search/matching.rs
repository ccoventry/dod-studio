//! Whether a demo's roster holds the player searched for, and how (#2061).
//! Pure: a roster and a query in, the kind of match out.

use super::roster::{DemoType, Roster, RosterPlayer};

/// Who to look for. The frontend turns a pasted SteamID in any of its forms
/// into the SteamID64 (`steam_ids.js`); anything else is a name.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum PlayerQuery {
    /// A SteamID64: matches that account only.
    SteamId(String),
    /// Part of a name, any case: matches any player who had a name holding it.
    Name(String),
}

impl PlayerQuery {
    /// Whether `player` is the one looked for. An empty name matches nobody.
    pub fn is(&self, player: &RosterPlayer) -> bool {
        match self {
            Self::SteamId(id) => player.steam_id.as_deref() == Some(id.as_str()),
            Self::Name(part) => {
                let part = part.trim().to_lowercase();
                !part.is_empty()
                    && player
                        .names
                        .iter()
                        .any(|n| n.to_lowercase().contains(&part))
            }
        }
    }
}

/// How the player is in a demo; each is a checkbox in the search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchKind {
    /// A POV demo the player recorded.
    Recorded,
    /// An HLTV demo the player is in.
    InHltv,
    /// A POV demo someone else recorded with the player in it.
    InPov,
}

/// How `query`'s player is in `roster`, and the player, or `None`. In a POV
/// demo the recorder wins over another match: a name query can match the
/// recorder and someone else at once.
pub fn find_match<'a>(
    roster: &'a Roster,
    query: &PlayerQuery,
) -> Option<(MatchKind, &'a RosterPlayer)> {
    let mut found = roster.players.iter().filter(|p| query.is(p));
    match roster.demo_type {
        DemoType::Hltv => found.next().map(|p| (MatchKind::InHltv, p)),
        DemoType::Pov => {
            let all: Vec<&RosterPlayer> = found.collect();
            all.iter()
                .find(|p| p.recorder)
                .map(|p| (MatchKind::Recorded, *p))
                .or_else(|| all.first().map(|p| (MatchKind::InPov, *p)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(sid: Option<&str>, names: &[&str], recorder: bool) -> RosterPlayer {
        RosterPlayer {
            steam_id: sid.map(str::to_string),
            names: names.iter().map(|n| n.to_string()).collect(),
            recorder,
        }
    }

    fn roster(demo_type: DemoType, players: Vec<RosterPlayer>) -> Roster {
        Roster {
            demo_type,
            map: "dod_anzio".into(),
            maps: Vec::new(),
            maps_read: true,
            recording: None,
            recording_read: true,
            server: None,
            length_secs: None,
            hltv_name: None,
            players,
        }
    }

    const ME: &str = "76561197972576010";

    #[test]
    fn the_recorder_of_a_pov_demo_matches_as_recorded() {
        let r = roster(DemoType::Pov, vec![player(Some(ME), &["m00cat"], true)]);
        let q = PlayerQuery::SteamId(ME.into());
        assert_eq!(find_match(&r, &q).unwrap().0, MatchKind::Recorded);
    }

    #[test]
    fn another_player_in_a_pov_demo_matches_as_in_pov() {
        let r = roster(
            DemoType::Pov,
            vec![
                player(Some("76561197960394859"), &["rec"], true),
                player(Some(ME), &["m00cat"], false),
            ],
        );
        let q = PlayerQuery::SteamId(ME.into());
        assert_eq!(find_match(&r, &q).unwrap().0, MatchKind::InPov);
    }

    #[test]
    fn a_player_in_an_hltv_demo_matches_as_in_hltv() {
        let r = roster(DemoType::Hltv, vec![player(Some(ME), &["m00cat"], false)]);
        let q = PlayerQuery::SteamId(ME.into());
        assert_eq!(find_match(&r, &q).unwrap().0, MatchKind::InHltv);
    }

    #[test]
    fn a_name_matches_any_name_the_player_had_in_any_case() {
        let r = roster(
            DemoType::Hltv,
            vec![player(None, &["dicE m00cat", "m00"], false)],
        );
        assert!(find_match(&r, &PlayerQuery::Name("M00CAT".into())).is_some());
        assert!(find_match(&r, &PlayerQuery::Name("  ".into())).is_none());
        assert!(find_match(&r, &PlayerQuery::Name("stealth".into())).is_none());
    }

    #[test]
    fn a_name_matching_the_recorder_and_another_player_is_recorded() {
        let r = roster(
            DemoType::Pov,
            vec![
                player(None, &["dicE a"], false),
                player(None, &["dicE b"], true),
            ],
        );
        let (kind, who) = find_match(&r, &PlayerQuery::Name("dice".into())).unwrap();
        assert_eq!(kind, MatchKind::Recorded);
        assert_eq!(who.names, ["dicE b"]);
    }

    #[test]
    fn a_steam_id_never_matches_a_player_without_one() {
        let r = roster(DemoType::Pov, vec![player(None, &[ME], true)]);
        assert!(find_match(&r, &PlayerQuery::SteamId(ME.into())).is_none());
    }

    #[test]
    fn the_query_reads_the_frontends_tagged_form() {
        let q: PlayerQuery = serde_json::from_str(r#"{"kind":"steamId","value":"7656"}"#).unwrap();
        assert_eq!(q, PlayerQuery::SteamId("7656".into()));
        let q: PlayerQuery = serde_json::from_str(r#"{"kind":"name","value":"cat"}"#).unwrap();
        assert_eq!(q, PlayerQuery::Name("cat".into()));
    }
}
