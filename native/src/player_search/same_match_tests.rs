use super::super::matching::MatchKind;
use super::super::recording::ServerStart;
use super::super::roster::RosterPlayer;
use super::*;

/// Six SteamIDs of one team and six of the other, as `dice_1`..`gsk_6`.
fn ids(team: &str) -> Vec<String> {
    (1..=6).map(|n| format!("765611979{team}{n:05}")).collect()
}

/// A roster of `map` on `server` at `spawn` with these players, each by
/// their SteamID and one name (`<tag><n>`).
fn roster(map: &str, server: Option<(&str, i32)>, players: &[(String, String)]) -> Roster {
    Roster {
        demo_type: DemoType::Pov,
        map: map.into(),
        maps: vec![map.into()],
        maps_read: true,
        recording: None,
        recording_read: true,
        server: server.map(|(name, spawn_count)| ServerStart {
            name: name.into(),
            spawn_count,
        }),
        length_secs: Some(1300.0),
        hltv_name: None,
        players: players
            .iter()
            .map(|(id, name)| RosterPlayer {
                steam_id: Some(id.clone()),
                names: vec![name.clone()],
                recorder: false,
            })
            .collect(),
    }
}

/// Both teams' twelve players, named `<tag>[i]`.
fn twelve(tag_a: &str, tag_b: &str) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = ids("11")
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, format!("{tag_a}{i}")))
        .collect();
    all.extend(
        ids("22")
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, format!("{tag_b}{i}"))),
    );
    all
}

fn row(path: &str, demo_type: DemoType) -> DemoMatch {
    DemoMatch {
        path: path.into(),
        copies: Vec::new(),
        key: path.into(),
        kind: if demo_type == DemoType::Hltv {
            MatchKind::InHltv
        } else {
            MatchKind::Recorded
        },
        demo_type,
        map: "dod_armory_b6".into(),
        maps: vec!["dod_armory_b6".into()],
        length_secs: Some(1300.0),
        recorder_name: None,
        recorder_id: None,
        recorder_names: Vec::new(),
        hltv_name: None,
        player_name: "m00cat".into(),
        other_lengths: Vec::new(),
        same_match: None,
    }
}

/// Groups rows given as (path, type, roster); the rows go in sorted by path.
fn grouped(demos: Vec<(&str, DemoType, Roster)>) -> Vec<(String, Option<usize>)> {
    let mut rows: Vec<DemoMatch> = demos.iter().map(|(p, t, _)| row(p, *t)).collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    let rosters: HashMap<String, Roster> = demos
        .into_iter()
        .map(|(p, _, r)| (p.to_string(), r))
        .collect();
    group(rows, |key| rosters.get(key))
        .into_iter()
        .map(|r| (r.path, r.same_match))
        .collect()
}

fn shown(rows: &[(String, Option<usize>)]) -> Vec<(&str, Option<usize>)> {
    rows.iter().map(|(p, m)| (p.as_str(), *m)).collect()
}

const ARMORY: &str = "dod_armory_b6";

#[test]
fn the_hltv_and_povs_of_both_halves_sit_together_first_half_first() {
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "a_unrelated.dem",
            DemoType::Pov,
            roster("dod_anzio", Some(("Other", 9)), &twelve("x", "y")),
        ),
        (
            "b_m00cat_h2.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("Philly Lan Server 1", 7)), &players),
        ),
        (
            "c_hltv_h1.dem",
            DemoType::Hltv,
            roster(ARMORY, Some(("Philly Lan Server 1:0", 5)), &players),
        ),
        (
            "d_unrelated.dem",
            DemoType::Pov,
            roster("dod_flash", Some(("Other", 9)), &twelve("p", "q")),
        ),
        (
            "e_element_h1.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("Philly Lan Server 1", 5)), &players),
        ),
        (
            "f_hltv_h2.dem",
            DemoType::Hltv,
            roster(ARMORY, Some(("Philly Lan Server 1:0", 7)), &players),
        ),
    ]);
    assert_eq!(
        shown(&rows),
        [
            ("a_unrelated.dem", None),
            ("c_hltv_h1.dem", Some(1)),
            ("e_element_h1.dem", Some(1)),
            ("f_hltv_h2.dem", Some(1)),
            ("b_m00cat_h2.dem", Some(1)),
            ("d_unrelated.dem", None),
        ]
    );
}

#[test]
fn a_rematch_of_the_same_teams_on_the_same_map_is_another_match() {
    // dicE vs gskill on armory, KTP S8 week 4 on Chicago 1 (spawns 35, 36)
    // and week 11 on Dallas 1 (36, 38), then WSOD25 on the LAN server (5, 7):
    // the same twelve players and names in each.
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "w04_h1.dem",
            DemoType::Pov,
            roster(
                ARMORY,
                Some(("KTP - Chicago 1 - KTP Match In Progress", 35)),
                &players,
            ),
        ),
        (
            "w04_h2.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("KTP - Chicago 1", 36)), &players),
        ),
        (
            "w11_h1.dem",
            DemoType::Pov,
            roster(
                ARMORY,
                Some(("KTP - Dallas 1 - KTP Match In Progress", 36)),
                &players,
            ),
        ),
        (
            "w11_h2.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("KTP - Dallas 1", 38)), &players),
        ),
        (
            "wsod_h1.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("Philly Lan Server 1", 5)), &players),
        ),
        (
            "wsod_h2.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("Philly Lan Server 1", 7)), &players),
        ),
    ]);
    assert_eq!(
        shown(&rows),
        [
            ("w04_h1.dem", Some(1)),
            ("w04_h2.dem", Some(1)),
            ("w11_h1.dem", Some(2)),
            ("w11_h2.dem", Some(2)),
            ("wsod_h1.dem", Some(3)),
            ("wsod_h2.dem", Some(3)),
        ]
    );
}

#[test]
fn a_rematch_on_the_same_server_far_from_the_first_is_another_match() {
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "a_h1.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("KTP - Chicago 1", 35)), &players),
        ),
        (
            "b_h1_later.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("KTP - Chicago 1", 52)), &players),
        ),
    ]);
    assert_eq!(shown(&rows), [("a_h1.dem", None), ("b_h1_later.dem", None)]);
}

#[test]
fn halves_whose_players_go_by_other_names_are_not_paired() {
    // Same server, two map loads apart, same SteamIDs, but every name
    // differs: a rematch after a server restart, not the other half.
    let rows = grouped(vec![
        (
            "a.dem",
            DemoType::Pov,
            roster(
                ARMORY,
                Some(("Philly Lan Server 1", 5)),
                &twelve("dicE ", "gsk "),
            ),
        ),
        (
            "b.dem",
            DemoType::Pov,
            roster(
                ARMORY,
                Some(("Philly Lan Server 1", 7)),
                &twelve("old ", "older "),
            ),
        ),
    ]);
    assert_eq!(shown(&rows), [("a.dem", None), ("b.dem", None)]);
}

#[test]
fn a_rematch_at_the_same_spawn_count_of_a_restarted_server_is_kept_apart_by_names() {
    // gskill vs icyHOT on harrington: KTP season 7's final and season 8 week
    // 6, both at spawn count 3 on KTP - Chicago 1, the same twelve players,
    // half of them renamed between the seasons.
    let s7 = twelve("gsk ", "ih ");
    let mut s8 = s7.clone();
    for (_, name) in s8.iter_mut().step_by(2) {
        name.push_str(" new");
    }
    let rows = grouped(vec![
        (
            "s7_final.dem",
            DemoType::Hltv,
            roster(ARMORY, Some(("KTP - Chicago 1 - HLTV", 3)), &s7),
        ),
        (
            "s8_w6.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("KTP - Chicago 1", 3)), &s8),
        ),
    ]);
    assert_eq!(shown(&rows), [("s7_final.dem", None), ("s8_w6.dem", None)]);
}

#[test]
fn a_roster_mostly_of_other_players_is_another_game() {
    // One team the same, the other a different clan: 6 of 12 shared, 0.5.
    let mut other = twelve("dicE ", "gsk ");
    for (i, (id, name)) in other.iter_mut().enumerate().skip(6) {
        *id = format!("7656119790000{i:04}");
        *name = format!("ih {i}");
    }
    let rows = grouped(vec![
        (
            "a.dem",
            DemoType::Pov,
            roster(
                ARMORY,
                Some(("Philly Lan Server 1", 5)),
                &twelve("dicE ", "gsk "),
            ),
        ),
        (
            "b.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("Philly Lan Server 1", 5)), &other),
        ),
    ]);
    assert_eq!(shown(&rows), [("a.dem", None), ("b.dem", None)]);
}

#[test]
fn one_player_more_or_less_is_still_the_same_match() {
    let players = twelve("dicE ", "gsk ");
    let mut sub = players.clone();
    sub[3] = ("76561197900000099".into(), "dicE sub".into());
    let rows = grouped(vec![
        (
            "a.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("KTP - Denver 2", 52)), &players),
        ),
        (
            "b.dem",
            DemoType::Hltv,
            roster(ARMORY, Some(("KTP - Denver 2 - HLTV", 52)), &sub),
        ),
    ]);
    assert_eq!(shown(&rows), [("b.dem", Some(1)), ("a.dem", Some(1))]);
}

#[test]
fn a_half_pairs_with_one_other_half_at_most() {
    // Three map loads of one server with the same players: the first two
    // pair (nearest), the third stays a match of its own.
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "a.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 5)), &players),
        ),
        (
            "b.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 6)), &players),
        ),
        (
            "c.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 8)), &players),
        ),
    ]);
    assert_eq!(
        shown(&rows),
        [("a.dem", Some(1)), ("b.dem", Some(1)), ("c.dem", None)]
    );
}

#[test]
fn a_demo_without_a_server_or_steamids_stays_alone() {
    let players = twelve("dicE ", "gsk ");
    let few: Vec<(String, String)> = players[..1].to_vec();
    let rows = grouped(vec![
        (
            "a.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 5)), &players),
        ),
        ("b.dem", DemoType::Pov, roster(ARMORY, None, &players)),
        ("c.dem", DemoType::Pov, roster(ARMORY, Some(("S", 5)), &few)),
    ]);
    assert_eq!(
        shown(&rows),
        [("a.dem", None), ("b.dem", None), ("c.dem", None)]
    );
}

#[test]
fn server_names_agree_across_recorders_and_differ_between_servers() {
    let agree = |a: &str, b: &str| same_server(&server_parts(a), &server_parts(b));
    assert!(agree("Philly Lan Server 1", "Philly Lan Server 1:0"));
    assert!(agree("KTP - Denver 2", "KTP - Denver 2 - HLTV"));
    assert!(agree(
        "KTP - Chicago 1 - KTP Match In Progress",
        "KTP - Chicago 1 - HLTV"
    ));
    assert!(agree(
        "THUNDER - Chicago",
        "THUNDER - Chicago - KTP Match In Progress"
    ));
    assert!(agree("icyHOT - Dallas NFO", "icyHOT - Dallas - HLTV"));
    assert!(agree("Philly Lan Server 3", "Philly Lan Server 3:0:0"));
    assert!(!agree("KTP - Chicago 1", "KTP - Dallas 1"));
    assert!(!agree("KTP - Chicago 1", "KTP - Chicago 2 - HLTV"));
    assert!(!agree("KTP LAN 1", "KTP LAN 2"));
    assert!(!agree("Philly Lan Server 1", "Philly Lan Server 2:0"));
    assert!(!agree("", "KTP - Chicago 1"));
}
