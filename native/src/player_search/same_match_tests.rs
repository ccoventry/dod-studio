use super::super::matching::MatchKind;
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
            user_ids: BTreeMap::new(),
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
        end: None,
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
    group(rows, |row| rosters.get(&row.key), &AtomicBool::new(false))
        .into_iter()
        .map(|r| (r.path, r.same_match))
        .collect()
}

/// `roster` with each player's user id at the start: `first` for the
/// first player, then one more for each.
fn with_user_ids(mut roster: Roster, first: i32) -> Roster {
    let ids: BTreeMap<String, i32> = roster
        .players
        .iter()
        .zip(first..)
        .filter_map(|(p, n)| Some((p.steam_id.clone()?, n)))
        .collect();
    if let Some(server) = roster.server.as_mut() {
        server.user_ids = ids;
    }
    roster
}

/// `players` with the names at `which` changed.
fn renamed(players: &[(String, String)], which: &[usize]) -> Vec<(String, String)> {
    let mut renamed = players.to_vec();
    for &i in which {
        renamed[i].1 = format!("renamed{i}");
    }
    renamed
}

fn shown(rows: &[(String, Option<usize>)]) -> Vec<(&str, Option<usize>)> {
    rows.iter().map(|(p, m)| (p.as_str(), *m)).collect()
}

const ARMORY: &str = "dod_armory_b6";
const HARRINGTON: &str = "dod_harrington";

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
            roster(HARRINGTON, Some(("KTP - Chicago 1 - HLTV", 3)), &s7),
        ),
        (
            "s8_w6.dem",
            DemoType::Pov,
            roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &s8),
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
    // An added word that numbers another server, a bare league name, and a
    // third part that differs.
    assert!(!agree("KTP - Chicago", "KTP - Chicago 2"));
    assert!(!agree("dicE Match Server", "dicE Match Server 2"));
    assert!(!agree("Clan Server", "Clan Server #2"));
    assert!(!agree("KTP", "KTP - Dallas 1"));
    assert!(!agree(
        "NineTeen - Chicago - Match",
        "NineTeen - Chicago - Pub"
    ));
    assert!(agree(
        "KTP - Denver 1 - KTP - PENDING",
        "KTP - Denver 1 - HLTV"
    ));
    // A one-part name of several words, with parts a match plugin adds (the
    // WSOD26 LAN servers).
    assert!(agree("KTP LAN 4", "KTP LAN 4 - KTP - PENDING"));
    assert!(agree("KTP LAN 1", "KTP LAN 1 - PRACTICE"));
    assert!(agree("KTP LAN 1", "KTP LAN 1 - DRAFT - PENDING"));
    assert!(agree("KTP LAN 4 - HLTV", "KTP LAN 4 - KTP - PENDING"));
    assert!(!agree("KTP LAN 4", "KTP LAN 1 - KTP - PENDING"));
    assert!(!agree("KTP LAN", "KTP LAN 4 - KTP - PENDING"));
    assert!(!agree("KTP LAN 4 - HLTV", "KTP LAN 1 - KTP - PENDING"));
}

/// `roster` with these user ids at the start, by SteamID.
fn with_ids(mut roster: Roster, ids: &[(&str, i32)]) -> Roster {
    if let Some(server) = roster.server.as_mut() {
        server.user_ids = ids.iter().map(|(s, n)| (s.to_string(), *n)).collect();
    }
    roster
}

#[test]
fn halves_on_a_one_part_server_that_adds_a_status_part_pair_when_the_players_reconnected() {
    // The owner's two halves of WSOD26 playoff 1 match 1 on harrington:
    // `k4_wsod26_ply1_m1_ax.dem` (count 31, `KTP LAN 4 - KTP - PENDING`)
    // and `_al.dem` (count 32, `KTP LAN 4`), the players reconnected.
    let players = twelve("dicE ", "k1 ");
    let rows = grouped(vec![
        (
            "k4_wsod26_ply1_m1_al.dem",
            DemoType::Pov,
            with_user_ids(roster(HARRINGTON, Some(("KTP LAN 4", 32)), &players), 40),
        ),
        (
            "k4_wsod26_ply1_m1_ax.dem",
            DemoType::Pov,
            with_user_ids(
                roster(
                    HARRINGTON,
                    Some(("KTP LAN 4 - KTP - PENDING", 31)),
                    &players,
                ),
                2,
            ),
        ),
    ]);
    assert_eq!(
        shown(&rows),
        [
            ("k4_wsod26_ply1_m1_ax.dem", Some(1)),
            ("k4_wsod26_ply1_m1_al.dem", Some(1)),
        ]
    );
}

#[test]
fn one_half_recorded_twice_with_most_players_reconnected_is_one_match() {
    // `ktps8w8-dyelife_ih_saints_h1_p1.dem` and `_h1_p2.dem`: one half, one
    // recorder, the server renamed with a part added, three compared user
    // ids of which one agrees (two players reconnected in between).
    let saints = "dod_saints2_b2";
    let players = twelve("dicE ", "ih ");
    let (p0, p1, p2) = (
        players[0].0.as_str(),
        players[1].0.as_str(),
        players[2].0.as_str(),
    );
    let h1_p1 = with_ids(
        roster(saints, Some(("K@R - Atlanta", 45)), &players),
        &[(p0, 4), (p1, 5), (p2, 6)],
    );
    let h1_p2 = with_ids(
        roster(
            saints,
            Some(("K@R - Atlanta - KTP Match In Progress", 45)),
            &players,
        ),
        &[(p0, 4), (p1, 15), (p2, 16)],
    );
    let rows = grouped(vec![
        ("h1_p1.dem", DemoType::Pov, h1_p1.clone()),
        ("h1_p2.dem", DemoType::Pov, h1_p2.clone()),
    ]);
    assert_eq!(
        shown(&rows),
        [("h1_p1.dem", Some(1)), ("h1_p2.dem", Some(1))]
    );
    // With the second half listed too: one match of three.
    let h2 = with_user_ids(roster(saints, Some(("K@R - Atlanta", 46)), &players), 30);
    let rows = grouped(vec![
        ("h1_p1.dem", DemoType::Pov, h1_p1),
        ("h1_p2.dem", DemoType::Pov, h1_p2),
        ("h2.dem", DemoType::Pov, h2),
    ]);
    assert_eq!(
        shown(&rows),
        [
            ("h1_p1.dem", Some(1)),
            ("h1_p2.dem", Some(1)),
            ("h2.dem", Some(1)),
        ]
    );
}

#[test]
fn one_user_id_in_common_of_two_does_not_join_two_occasions() {
    // Two occasions on unrelated servers, every player renamed; each start
    // holds two of the shared players, one with user id 1 in both by chance.
    let a = twelve("gsk ", "ih ");
    let b: Vec<(String, String)> = a
        .iter()
        .map(|(id, name)| (id.clone(), format!("{name} new")))
        .collect();
    let (p0, p1) = (a[0].0.as_str(), a[1].0.as_str());
    for spawn_b in [3, 4] {
        let rows = grouped(vec![
            (
                "day1.dem",
                DemoType::Pov,
                with_ids(
                    roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &a),
                    &[(p0, 1), (p1, 2)],
                ),
            ),
            (
                "day2.dem",
                DemoType::Pov,
                with_ids(
                    roster(HARRINGTON, Some(("Some Other Server", spawn_b)), &b),
                    &[(p0, 1), (p1, 7)],
                ),
            ),
        ]);
        assert_eq!(
            shown(&rows),
            [("day1.dem", None), ("day2.dem", None)],
            "spawn count {spawn_b}"
        );
    }
}

#[test]
fn two_user_ids_in_common_of_two_join_a_renamed_server() {
    // The same two starts with both user ids agreeing: one server run, so
    // the server's new name and the renames do not matter.
    let a = twelve("gsk ", "ih ");
    let b: Vec<(String, String)> = a
        .iter()
        .map(|(id, name)| (id.clone(), format!("{name} new")))
        .collect();
    let (p0, p1) = (a[0].0.as_str(), a[1].0.as_str());
    let rows = grouped(vec![
        (
            "a_h1.dem",
            DemoType::Pov,
            with_ids(
                roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &a),
                &[(p0, 1), (p1, 2)],
            ),
        ),
        (
            "b_h1.dem",
            DemoType::Pov,
            with_ids(
                roster(HARRINGTON, Some(("KTP DOD Match In Progress", 3)), &b),
                &[(p0, 1), (p1, 2)],
            ),
        ),
    ]);
    assert_eq!(shown(&rows), [("a_h1.dem", Some(1)), ("b_h1.dem", Some(1))]);
}

/// `compared` of the twelve players carry a user id in both starts, `agreeing`
/// of them the same one.
fn run_of(compared: usize, agreeing: usize) -> Run {
    let players = twelve("gsk ", "ih ");
    let steam = |i: usize| players[i].0.as_str();
    let a: Vec<(&str, i32)> = (0..compared).map(|i| (steam(i), 1 + i as i32)).collect();
    let b: Vec<(&str, i32)> = (0..compared)
        .map(|i| {
            (
                steam(i),
                if i < agreeing {
                    1 + i as i32
                } else {
                    100 + i as i32
                },
            )
        })
        .collect();
    let one = with_ids(
        roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &players),
        &a,
    );
    let two = with_ids(
        roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &players),
        &b,
    );
    let (fa, fb) = (Facts::of(&one).unwrap(), Facts::of(&two).unwrap());
    let (_, common) = fa.shared(&fb);
    fa.run(&fb, &common)
}

#[test]
fn the_user_id_thresholds_hold_at_their_boundaries() {
    // (compared, agreeing, what the user ids say).
    let table = [
        (1, 1, Run::Unknown), // below MIN_IDS compared
        (2, 2, Run::Same),    // MIN_USER_IDS_AGREEING, all of them
        (2, 1, Run::Unknown), // one chance agreement
        (3, 1, Run::Unknown),
        (4, 1, Run::Unknown), // exactly OTHER_RUN: `<`, not `<=`
        (5, 1, Run::Other),   // 0.2
        (6, 3, Run::Same),    // exactly SAME_RUN
        (6, 2, Run::Unknown), // 1 in 3 with 2 agreeing: not enough alone
        (9, 3, Run::Same),    // 3 agreeing at 1 in 3
        (12, 4, Run::Same),
        (12, 3, Run::Unknown), // 3 agreeing at 1 in 4
        (11, 3, Run::Unknown), // 3 agreeing, 3 of 11 is under 1 in 3
        (12, 0, Run::Other),
    ];
    for (compared, agreeing, want) in table {
        assert_eq!(run_of(compared, agreeing), want, "{agreeing} of {compared}");
    }
}

#[test]
fn a_small_comparison_with_one_agreeing_user_id_lets_the_names_decide() {
    // A restarted server counting from 1 again: same name, same count, the
    // same twelve players. With 2 to 4 user ids compared, one chance
    // agreement reads `Unknown`, and the server name and the names then join
    // the two days (the limit the module doc states); with 12 compared and
    // none agreeing, they stay apart.
    let players = twelve("gsk ", "ih ");
    let steam = |i: usize| players[i].0.as_str();
    for compared in 2..=4 {
        let a: Vec<(&str, i32)> = (0..compared).map(|i| (steam(i), 1 + i as i32)).collect();
        let b: Vec<(&str, i32)> = (0..compared)
            .map(|i| (steam(i), if i == 0 { 1 } else { 50 + i as i32 }))
            .collect();
        let rows = grouped(vec![
            (
                "day1.dem",
                DemoType::Pov,
                with_ids(
                    roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &players),
                    &a,
                ),
            ),
            (
                "day2.dem",
                DemoType::Pov,
                with_ids(
                    roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &players),
                    &b,
                ),
            ),
        ]);
        assert_eq!(
            shown(&rows),
            [("day1.dem", Some(1)), ("day2.dem", Some(1))],
            "{compared} compared"
        );
    }
}

#[test]
fn three_user_ids_at_one_in_three_join_a_server_renamed_outright() {
    // A draft half: the HLTV demo's server name shares nothing with its
    // POV's, 4 of the 12 players' user ids agree (the rest reconnected).
    let players = twelve("gsk ", "ih ");
    let ids = |agree: usize| -> Vec<(&str, i32)> {
        (0..12)
            .map(|i| {
                (
                    players[i].0.as_str(),
                    if i < agree {
                        1 + i as i32
                    } else {
                        100 + i as i32
                    },
                )
            })
            .collect()
    };
    let start: Vec<(&str, i32)> = (0..12)
        .map(|i| (players[i].0.as_str(), 1 + i as i32))
        .collect();
    for (agree, joined) in [(4, true), (3, false), (2, false)] {
        let rows = grouped(vec![
            (
                "pov.dem",
                DemoType::Pov,
                with_ids(
                    roster(HARRINGTON, Some(("Cory's BBJ - New York", 4)), &players),
                    &start,
                ),
            ),
            (
                "hltv.dem",
                DemoType::Hltv,
                with_ids(
                    roster(HARRINGTON, Some(("CORY'S BBJ - NY - HLTV", 4)), &players),
                    &ids(agree),
                ),
            ),
        ]);
        let labels: Vec<Option<usize>> = rows.iter().map(|(_, n)| *n).collect();
        let want = if joined { Some(1) } else { None };
        assert_eq!(labels, [want, want], "{agree} of 12");
    }
}

/// `players` on `server` at each spawn count, one POV row each, named by
/// `names` in that order, every row with the same user ids.
fn loads<'a>(names: &[&'a str], counts: &[i32]) -> Vec<(&'a str, DemoType, Roster)> {
    let players = twelve("dicE ", "gsk ");
    names
        .iter()
        .zip(counts)
        .map(|(name, &spawn)| {
            (
                *name,
                DemoType::Pov,
                with_user_ids(
                    roster(ARMORY, Some(("KTP - Chicago 1", spawn)), &players),
                    2,
                ),
            )
        })
        .collect()
}

#[test]
fn four_loads_in_a_row_pair_in_time_order_whatever_the_file_names() {
    // A match and a rematch straight after on one server (or a match that
    // went to overtime): spawn counts 10, 11, 12 and 13, every pair of them
    // within reach, and file names that sort out of time order.
    let rows = grouped(loads(
        &["c_m1h1.dem", "a_m1h2.dem", "b_m2h1.dem", "d_m2h2.dem"],
        &[10, 11, 12, 13],
    ));
    assert_eq!(
        shown(&rows),
        [
            ("c_m1h1.dem", Some(1)),
            ("a_m1h2.dem", Some(1)),
            ("b_m2h1.dem", Some(2)),
            ("d_m2h2.dem", Some(2)),
        ]
    );
}

#[test]
fn a_well_recorded_middle_does_not_pair_across_two_games() {
    // One recording of the first and last halves, three of each middle one:
    // the 3x3 rows of the middle pair must not outvote time.
    let rows = grouped(loads(
        &[
            "a_m1h1.dem",
            "b_m1h2_p1.dem",
            "b_m1h2_p2.dem",
            "b_m1h2_p3.dem",
            "c_m2h1_p1.dem",
            "c_m2h1_p2.dem",
            "c_m2h1_p3.dem",
            "d_m2h2.dem",
        ],
        &[10, 11, 11, 11, 12, 12, 12, 13],
    ));
    assert_eq!(
        shown(&rows),
        [
            ("a_m1h1.dem", Some(1)),
            ("b_m1h2_p1.dem", Some(1)),
            ("b_m1h2_p2.dem", Some(1)),
            ("b_m1h2_p3.dem", Some(1)),
            ("c_m2h1_p1.dem", Some(2)),
            ("c_m2h1_p2.dem", Some(2)),
            ("c_m2h1_p3.dem", Some(2)),
            ("d_m2h2.dem", Some(2)),
        ]
    );
}

#[test]
fn halves_pair_by_the_share_of_their_rows_that_agree_then_the_gap_then_time() {
    // Rows 0 | 1 2 3 | 4 5 6 | 7: four halves at spawn counts 10-13, every
    // row related to every row of another half.
    let half_of = [0, 1, 1, 1, 4, 4, 4, 7];
    let spawn: [i32; 8] = [10, 11, 11, 11, 12, 12, 12, 13];
    let mut links = Vec::new();
    for i in 0..8 {
        for j in i + 1..8 {
            if half_of[i] != half_of[j] {
                links.push((i, j, spawn[i].abs_diff(spawn[j])));
            }
        }
    }
    let partner = pair_halves(&half_of, &spawn, &links);
    assert_eq!(
        (partner[&0], partner[&1], partner[&4], partner[&7]),
        (1, 0, 7, 4)
    );

    // A pair whose rows all agree wins over one with more votes where only
    // some do.
    let half_of = [0, 0, 2, 2, 4];
    let spawn = [10, 10, 11, 11, 12];
    let links = [(0, 2, 1), (1, 3, 1), (2, 4, 1), (3, 4, 1)];
    let partner = pair_halves(&half_of, &spawn, &links);
    assert_eq!(partner.get(&2), Some(&4));
    assert_eq!(partner.get(&0), None);
}

#[test]
fn a_rematch_straight_after_with_one_half_of_each_listed_is_one_match() {
    // The known limit: the second half of one game and the first half of a
    // rematch on the same server, one map load apart, nobody reconnecting.
    // Nothing in the fast read tells them apart from the two halves of one
    // match, so they are listed as one. A change here is deliberate.
    let rows = grouped(loads(&["a_m1h2.dem", "b_m2h1.dem"], &[11, 12]));
    assert_eq!(
        shown(&rows),
        [("a_m1h2.dem", Some(1)), ("b_m2h1.dem", Some(1))]
    );
}

#[test]
fn the_same_count_on_a_restarted_server_with_unchanged_names_is_another_match() {
    // Same server, map, spawn count, SteamIDs and names, months apart: only
    // the user ids show the server restarted in between.
    let players = twelve("gsk ", "ih ");
    let at = |ids| {
        with_user_ids(
            roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), &players),
            ids,
        )
    };
    let rows = grouped(vec![
        ("s7_final.dem", DemoType::Pov, at(2)),
        ("s8_w6.dem", DemoType::Pov, at(40)),
    ]);
    assert_eq!(shown(&rows), [("s7_final.dem", None), ("s8_w6.dem", None)]);
    // The same, one server run: one match.
    let rows = grouped(vec![
        ("s7_final.dem", DemoType::Pov, at(2)),
        ("s7_hltv.dem", DemoType::Hltv, at(2)),
    ]);
    assert_eq!(
        shown(&rows),
        [("s7_hltv.dem", Some(1)), ("s7_final.dem", Some(1))]
    );
}

#[test]
fn a_public_server_regular_on_two_days_is_two_rows() {
    // A public server restarted daily shows a map at the same spawn count
    // each day. Day 1: the player and two regulars; day 2: twenty players,
    // those three among them (3 of 3 shared).
    let regulars: Vec<(String, String)> = (0..3)
        .map(|n| (format!("7656119790000010{n}"), format!("reg{n}")))
        .collect();
    let mut day2 = regulars.clone();
    day2.extend((0..17).map(|n| (format!("76561197900002{n:03}"), format!("pubber{n}"))));
    let rows = grouped(vec![
        (
            "day1.dem",
            DemoType::Pov,
            with_user_ids(
                roster("dod_avalanche", Some(("dicE Public", 4)), &regulars),
                5,
            ),
        ),
        (
            "day2.dem",
            DemoType::Pov,
            with_user_ids(roster("dod_avalanche", Some(("dicE Public", 4)), &day2), 31),
        ),
    ]);
    assert_eq!(shown(&rows), [("day1.dem", None), ("day2.dem", None)]);
}

#[test]
fn a_server_renamed_between_recordings_is_one_match_when_the_user_ids_agree() {
    // bandits vs clinic on lennon2, KTP season 5 week 8: the server was
    // renamed mid-match. The owner's two POV halves and another POV.
    let lennon = "dod_lennon2";
    let players = twelve("BAN ", "clinic ");
    let on =
        |server, spawn, ids| with_user_ids(roster(lennon, Some((server, spawn)), &players), ids);
    let rows = grouped(vec![
        (
            "k4-s5-clinic-lennon2-allies.dem",
            DemoType::Pov,
            on(
                "Cory Price Big Boner Jam - Chicago - KTP Match In Progress",
                4,
                3,
            ),
        ),
        (
            "k4-s5-clinic-lennon2-axis.dem",
            DemoType::Pov,
            on("NoGo - Chicago", 5, 3),
        ),
        ("other-h1.dem", DemoType::Pov, on("NoGo - Chicago", 4, 3)),
    ]);
    assert_eq!(
        shown(&rows),
        [
            ("k4-s5-clinic-lennon2-allies.dem", Some(1)),
            ("other-h1.dem", Some(1)),
            ("k4-s5-clinic-lennon2-axis.dem", Some(1)),
        ]
    );
}

#[test]
fn a_match_moved_to_another_server_stays_two() {
    // The documented miss: halves on two servers (KTP season 9 week 1,
    // Atlanta 5 then Dallas 3), the players reconnected.
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "h1.dem",
            DemoType::Pov,
            with_user_ids(roster(ARMORY, Some(("KTP - Atlanta 5", 7)), &players), 2),
        ),
        (
            "h2.dem",
            DemoType::Pov,
            with_user_ids(roster(ARMORY, Some(("KTP - Dallas 3", 8)), &players), 20),
        ),
    ]);
    assert_eq!(shown(&rows), [("h1.dem", None), ("h2.dem", None)]);
}

#[test]
fn halves_whose_players_reconnected_still_pair_by_server_and_names() {
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "h1.dem",
            DemoType::Pov,
            with_user_ids(roster(ARMORY, Some(("KTP - Chicago 1", 7)), &players), 2),
        ),
        (
            "h2.dem",
            DemoType::Pov,
            with_user_ids(roster(ARMORY, Some(("KTP - Chicago 1", 8)), &players), 20),
        ),
    ]);
    assert_eq!(shown(&rows), [("h1.dem", Some(1)), ("h2.dem", Some(1))]);
}

#[test]
fn two_renames_of_twelve_between_halves_are_still_one_match() {
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "a_h1.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 5)), &players),
        ),
        (
            "b_h2.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 6)), &renamed(&players, &[0, 7])),
        ),
    ]);
    assert_eq!(shown(&rows), [("a_h1.dem", Some(1)), ("b_h2.dem", Some(1))]);
}

#[test]
fn one_rename_in_a_three_a_side_is_still_one_match() {
    let all = twelve("dicE ", "gsk ");
    let six: Vec<(String, String)> = all[..3].iter().chain(&all[6..9]).cloned().collect();
    let rows = grouped(vec![
        (
            "a_h1.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 5)), &six),
        ),
        (
            "b_h2.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 6)), &renamed(&six, &[0])),
        ),
    ]);
    assert_eq!(shown(&rows), [("a_h1.dem", Some(1)), ("b_h2.dem", Some(1))]);
}

#[test]
fn name_keys_keep_letters_and_digits_only() {
    assert_eq!(name_key("pb&j m00cat #dpk"), name_key("pb j m00cat #dpk"));
    assert_eq!(name_key("Hildebrand?"), "hildebrand");
    assert_eq!(name_key("clinicMANSION   тωὶﮐт~"), "clinicmansionтωὶﮐт");
    assert_eq!(name_key("~ ! :D"), "d");
    assert_eq!(name_key("[: :] ~~"), "[: :] ~~");
}

#[test]
fn players_with_symbol_only_names_do_not_agree_by_their_names() {
    // Both halves' only name for each player is symbols, and different ones:
    // different symbol-only names do not agree, so the names cannot join the
    // halves.
    let first: Vec<(String, String)> = ids("11").into_iter().map(|id| (id, "~~".into())).collect();
    let second: Vec<(String, String)> =
        ids("11").into_iter().map(|id| (id, "!!!".into())).collect();
    let rows = grouped(vec![
        (
            "h1.dem",
            DemoType::Pov,
            with_user_ids(roster(ARMORY, Some(("S", 5)), &first), 2),
        ),
        (
            "h2.dem",
            DemoType::Pov,
            with_user_ids(roster(ARMORY, Some(("S", 6)), &second), 20),
        ),
    ]);
    assert_eq!(shown(&rows), [("h1.dem", None), ("h2.dem", None)]);
}

#[test]
fn players_with_the_same_symbol_only_name_in_both_halves_agree_by_it() {
    // Five shared players, all named `~~` in both halves, same server, no
    // user ids: the names alone join the halves.
    let players: Vec<(String, String)> = ids("5").into_iter().map(|id| (id, "~~".into())).collect();
    let rows = grouped(vec![
        (
            "h1.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 5)), &players),
        ),
        (
            "h2.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", 6)), &players),
        ),
    ]);
    assert_eq!(shown(&rows), [("h1.dem", Some(1)), ("h2.dem", Some(1))]);
}

#[test]
fn halves_of_one_match_whose_team_changed_its_tag_punctuation_are_one_match() {
    // The owner's `k4-phillyday1-draft-map1-lennon-axis2.dem` (spawn 3) and
    // `-allies.dem` (spawn 6), `Philly Lan Server 5`: every player
    // reconnected (user ids 19-28 against 36-46, none the same; 0 below is a
    // player with no user id at that start), one team's tag went from `pb&j `
    // to `pb j `, so only half the names matched as written.
    const LENNON: &str = "dod_lennon2";
    type Names = &'static [&'static str];
    /// A player: SteamID, the names in the first and in the second recording.
    fn player(
        id: &'static str,
        first: Names,
        second: Names,
        uids: (i32, i32),
    ) -> (&'static str, Names, Names, (i32, i32)) {
        (id, first, second, uids)
    }
    let team = [
        player(
            "76561197960299694",
            &["icyhot ~ vertex", "clinicMANSION   vertex"],
            &["clinicMANSION   vertex"],
            (26, 42),
        ),
        player("76561197960391597", &["pb&j ddro"], &["pb j ddro"], (0, 46)),
        player(
            "76561197961765158",
            &["NoGo ! тωὶﮐт~", "clinicMANSION   тωὶﮐт~"],
            &["clinicMANSION   тωὶﮐт~"],
            (24, 38),
        ),
        player(
            "76561197972576011",
            &["dicE[: :]m00cat :D", "pb&j m00cat #dpk"],
            &["pb j m00cat #dpk"],
            (28, 43),
        ),
        player(
            "76561197977739760",
            &["SwAvE", "clinicMANSION   SwAvE"],
            &["clinicMANSION   SwAvE"],
            (25, 0),
        ),
        player(
            "76561197980727224",
            &["hildebrand?", "clinicMANSION   hildebrand?"],
            &["clinicMANSION   hildebrand?"],
            (19, 36),
        ),
        player(
            "76561197989314451",
            &["pb&j shred"],
            &["pb j shred"],
            (0, 39),
        ),
        player(
            "76561198116134166",
            &["u^ pb_", "pb&j pb_"],
            &["pb j pb_"],
            (23, 37),
        ),
        player(
            "76561198169165944",
            &["pb&j reppoh"],
            &["pb j reppoh"],
            (0, 45),
        ),
        player(
            "76561198869413586",
            &["big ALaska", "clinicMANSION   big ALaska"],
            &["clinicMANSION   big ALaska"],
            (21, 41),
        ),
        player(
            "76561199883394153",
            &["s i k", "clinicMANSION   s i k"],
            &["clinicMANSION   s i k"],
            (22, 40),
        ),
        player(
            "76561199884258826",
            &["pb&j monday"],
            &["pb j monday"],
            (0, 44),
        ),
    ];
    let build = |spawn: i32, second: bool| {
        let mut r = roster(LENNON, Some(("Philly Lan Server 5", spawn)), &[]);
        let mut user_ids = BTreeMap::new();
        for (id, first_names, second_names, (a, b)) in &team {
            let (names, uid) = if second {
                (second_names, *b)
            } else {
                (first_names, *a)
            };
            r.players.push(RosterPlayer {
                steam_id: Some(id.to_string()),
                names: names.iter().map(|n| n.to_string()).collect(),
                recorder: false,
            });
            if uid != 0 {
                user_ids.insert(id.to_string(), uid);
            }
        }
        if let Some(server) = r.server.as_mut() {
            server.user_ids = user_ids;
        }
        r
    };
    let rows = grouped(vec![
        ("axis2.dem", DemoType::Pov, build(3, false)),
        ("allies.dem", DemoType::Pov, build(6, true)),
    ]);
    assert_eq!(
        shown(&rows),
        [("axis2.dem", Some(1)), ("allies.dem", Some(1))]
    );
}

#[test]
fn a_two_player_recording_does_not_join_two_matches() {
    // Two occasions at one count on a restarted server, kept apart, and a
    // short recording holding two players who kept their names: it relates
    // to the occasion whose user ids it shares, not to both.
    let a = twelve("gsk ", "ih ");
    let mut b = a.clone();
    for (_, name) in b.iter_mut().step_by(2) {
        name.push_str(" new");
    }
    let c: Vec<(String, String)> = vec![a[1].clone(), a[3].clone()];
    let at = |players: &[(String, String)], ids| {
        with_user_ids(
            roster(HARRINGTON, Some(("KTP - Chicago 1", 3)), players),
            ids,
        )
    };
    // c's players are a's second and fourth: user ids 3 and 5 there.
    let mut short = at(&c, 0);
    if let Some(server) = short.server.as_mut() {
        server.user_ids = BTreeMap::from([(a[1].0.clone(), 3), (a[3].0.clone(), 5)]);
    }
    let rows = grouped(vec![
        ("a_s7.dem", DemoType::Pov, at(&a, 2)),
        ("b_s8.dem", DemoType::Pov, at(&b, 40)),
        ("c_short.dem", DemoType::Pov, short),
    ]);
    assert_eq!(
        shown(&rows),
        [
            ("a_s7.dem", Some(1)),
            ("c_short.dem", Some(1)),
            ("b_s8.dem", None),
        ]
    );
}

#[test]
fn a_demo_recorded_across_loads_is_placed_by_its_first_load() {
    // A whole demo that starts at spawn count 52 and records on into 54,
    // beside its Split Maps piece at 54 and another POV at 55: the piece and
    // the POV pair (nearest), the whole demo stays a row of its own.
    let players = twelve("dicE ", "gsk ");
    let at = |spawn| with_user_ids(roster(ARMORY, Some(("KTP - Denver 2", spawn)), &players), 2);
    let mut whole = at(52);
    whole.maps = vec![ARMORY.into(), ARMORY.into()];
    let rows = grouped(vec![
        ("bewton-armory-allied.dem", DemoType::Pov, whole),
        (
            "bewton-armory-allied_dod_armory_b6_3.dem",
            DemoType::Pov,
            at(54),
        ),
        ("bewton-armory-axis.dem", DemoType::Pov, at(55)),
    ]);
    assert_eq!(
        shown(&rows),
        [
            ("bewton-armory-allied.dem", None),
            ("bewton-armory-allied_dod_armory_b6_3.dem", Some(1)),
            ("bewton-armory-axis.dem", Some(1)),
        ]
    );
}

#[test]
fn spawn_counts_at_the_ends_of_i32_are_unrelated_not_a_panic() {
    let players = twelve("dicE ", "gsk ");
    let rows = grouped(vec![
        (
            "a.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", i32::MIN)), &players),
        ),
        (
            "b.dem",
            DemoType::Pov,
            roster(ARMORY, Some(("S", i32::MAX)), &players),
        ),
    ]);
    assert_eq!(shown(&rows), [("a.dem", None), ("b.dem", None)]);
}

#[test]
fn a_cancelled_search_lists_the_rows_as_they_came_unnumbered() {
    let rows: Vec<DemoMatch> = ["b.dem", "a.dem"]
        .iter()
        .map(|p| row(p, DemoType::Pov))
        .collect();
    let players = twelve("dicE ", "gsk ");
    let r = roster(ARMORY, Some(("S", 5)), &players);
    let out = group(rows, |_| Some(&r), &AtomicBool::new(true));
    let out: Vec<(&str, Option<usize>)> = out
        .iter()
        .map(|r| (r.path.as_str(), r.same_match))
        .collect();
    assert_eq!(out, [("b.dem", None), ("a.dem", None)]);
}

/// Rows over 12 maps and 40 servers, map loads spread over 2,000 counts:
/// each six rows one match (two halves of three recordings), rosters drawn
/// from 400 players.
fn many(n: usize) -> Vec<(String, DemoType, Roster)> {
    (0..n)
        .map(|i| {
            let game = i / 6;
            let players: Vec<(String, String)> = (0..12)
                .map(|p| {
                    let who = (game * 7 + p * 13) % 400;
                    (format!("76561197900{who:06}"), format!("p{who}"))
                })
                .collect();
            let server = format!("KTP - Server {}", game % 40);
            let spawn = (i / 3 % 2000) as i32;
            let map = format!("dod_map{}", game % 12);
            let demo_type = if i % 3 == 0 {
                DemoType::Hltv
            } else {
                DemoType::Pov
            };
            (
                format!("demo{i:05}.dem"),
                demo_type,
                with_user_ids(roster(&map, Some((&server, spawn)), &players), 2),
            )
        })
        .collect()
}

/// Pairs of rows compared for each row, at most, in [`many`]'s library.
const MOST_COMPARED_PER_ROW: usize = 10;

#[test]
fn twenty_thousand_rows_compare_a_few_pairs_each_not_every_pair() {
    // Comparing every pair of 20,000 rows is 200 million comparisons (16 s
    // in a release build, minutes in a debug one); comparing nearby loads
    // of a map is a few per row (about 62,000 pairs here). Counted, not
    // timed, so a slow runner cannot fail it.
    let demos = many(20_000);
    let facts: Vec<Option<Facts>> = demos.iter().map(|(_, _, r)| Facts::of(r)).collect();
    let Some(found) = halves(&facts, &AtomicBool::new(false)) else {
        panic!("not cancelled");
    };
    assert!(
        found.compared > 0 && found.compared <= MOST_COMPARED_PER_ROW * demos.len(),
        "{} pairs compared for {} rows",
        found.compared,
        demos.len()
    );
    let rows: Vec<DemoMatch> = demos.iter().map(|(p, t, _)| row(p, *t)).collect();
    let rosters: HashMap<&str, &Roster> = demos.iter().map(|(p, _, r)| (p.as_str(), r)).collect();
    let out = group(
        rows,
        |row| rosters.get(row.key.as_str()).copied(),
        &AtomicBool::new(false),
    );
    assert_eq!(out.len(), 20_000);
    assert!(out.iter().any(|r| r.same_match.is_some()));
}

#[test]
fn comparing_only_nearby_loads_of_a_map_finds_what_comparing_every_pair_finds() {
    let demos = many(1_500);
    let facts: Vec<Option<Facts>> = demos.iter().map(|(_, _, r)| Facts::of(r)).collect();
    let Some(Halves {
        half_of, mut links, ..
    }) = halves(&facts, &AtomicBool::new(false))
    else {
        panic!("not cancelled");
    };
    // Every pair, the plain way.
    let mut parent: Vec<usize> = (0..facts.len()).collect();
    let mut every = Vec::new();
    for i in 0..facts.len() {
        for j in i + 1..facts.len() {
            let (Some(a), Some(b)) = (&facts[i], &facts[j]) else {
                continue;
            };
            match a.relation(b) {
                Relation::SameHalf => {
                    let (x, y) = (root(&mut parent, i), root(&mut parent, j));
                    parent[x.max(y)] = x.min(y);
                }
                Relation::OtherHalf(gap) => every.push((i, j, gap)),
                Relation::Unrelated => {}
            }
        }
    }
    let every_half: Vec<usize> = (0..facts.len()).map(|i| root(&mut parent, i)).collect();
    links.sort_unstable();
    every.sort_unstable();
    assert_eq!(half_of, every_half);
    assert_eq!(links, every);
    assert!(!links.is_empty() && half_of.iter().enumerate().any(|(i, h)| i != *h));
}

#[test]
fn a_short_false_start_does_not_take_the_first_half_from_its_second() {
    // WSOD26 group 4 on saints: two recordings of a load that was restarted
    // (46), then seven of each half (47, 48). Pairing 46 with 47 would leave
    // the second half alone; either way one load is left, so the pair with
    // the most rows agreeing wins.
    let first: Vec<String> = (1..=7).map(|n| format!("b47_{n}.dem")).collect();
    let second: Vec<String> = (1..=7).map(|n| format!("c48_{n}.dem")).collect();
    let names: Vec<&str> = ["a46_1.dem", "a46_2.dem"]
        .into_iter()
        .chain(first.iter().chain(&second).map(String::as_str))
        .collect();
    let mut counts = vec![46, 46];
    counts.extend([47; 7]);
    counts.extend([48; 7]);
    let rows = grouped(loads(&names, &counts));
    let label = |name: &str| rows.iter().find(|(p, _)| p == name).and_then(|(_, m)| *m);
    assert_eq!(label("a46_1.dem"), label("a46_2.dem"));
    assert_ne!(label("a46_1.dem"), label("b47_1.dem"));
    assert_eq!(label("b47_1.dem"), label("c48_7.dem"));
    assert!(label("b47_1.dem").is_some());
}

#[test]
fn a_false_start_and_a_fourth_load_pair_as_neighbours() {
    // The known limit: the false start above, both halves, and a fourth
    // load of the map with the same players (overtime, or a rematch's first
    // half). Pairing neighbours pairs all four loads, which outranks
    // keeping the first half with its second. A change here is deliberate.
    let first: Vec<String> = (1..=7).map(|n| format!("b47_{n}.dem")).collect();
    let second: Vec<String> = (1..=7).map(|n| format!("c48_{n}.dem")).collect();
    let names: Vec<&str> = ["a46_1.dem", "a46_2.dem"]
        .into_iter()
        .chain(first.iter().chain(&second).map(String::as_str))
        .chain(["d49_1.dem"])
        .collect();
    let mut counts = vec![46, 46];
    counts.extend([47; 7]);
    counts.extend([48; 7]);
    counts.push(49);
    let rows = grouped(loads(&names, &counts));
    let label = |name: &str| rows.iter().find(|(p, _)| p == name).and_then(|(_, m)| *m);
    assert!(label("a46_1.dem").is_some());
    assert_eq!(label("a46_1.dem"), label("b47_7.dem"));
    assert_eq!(label("c48_1.dem"), label("d49_1.dem"));
    assert_ne!(label("b47_1.dem"), label("c48_1.dem"));
}

#[test]
fn a_knot_of_many_loads_is_paired_greedily_in_time_order() {
    // Twelve loads in a row of one map with the same players (a public
    // server's regulars): too many to try every pairing, paired greedily.
    let files: Vec<String> = (0..12).map(|n| format!("load{n:02}.dem")).collect();
    let names: Vec<&str> = files.iter().map(String::as_str).collect();
    let counts: Vec<i32> = (10..22).collect();
    let rows = grouped(loads(&names, &counts));
    let labels: Vec<Option<usize>> = rows.iter().map(|(_, m)| *m).collect();
    assert_eq!(
        labels,
        (1..=6).flat_map(|n| [Some(n), Some(n)]).collect::<Vec<_>>()
    );
}

fn began(server: &ServerStart, loads: usize) -> Recorded<'_> {
    Recorded::of_start(ARMORY, server, loads).unwrap()
}

#[test]
fn a_start_alone_is_told_by_user_ids_beside_a_roster_or_another_start() {
    let players = twelve("dicE ", "gsk ");
    let h1 = with_user_ids(roster(ARMORY, Some(("KTP - Chicago 1", 5)), &players), 2);
    let start = h1.server.clone().unwrap();
    let whole = Recorded::of_roster(&h1).unwrap();
    assert!(began(&start, 1).same_time(&whole));
    assert!(whole.same_time(&began(&start, 1)));

    // Most reconnected since: only names could tell, and a start has none.
    let later = with_user_ids(h1.clone(), 40);
    assert!(!began(later.server.as_ref().unwrap(), 1).same_time(&whole));
    // Too few with a SteamID64.
    let lone = ServerStart {
        user_ids: start.user_ids.into_iter().take(1).collect(),
        ..start
    };
    assert!(Recorded::of_start(ARMORY, &lone, 1).is_none());
}

#[test]
fn a_demo_goes_on_through_as_many_loads_as_it_has_maps() {
    let players = twelve("dicE ", "gsk ");
    let at = |spawn| {
        with_user_ids(
            roster(ARMORY, Some(("KTP - Chicago 1", spawn)), &players),
            2,
        )
    };
    let (first, second, third) = (at(5), at(6), at(7));
    let of = |r: &Roster, loads| {
        began(r.server.as_ref().unwrap(), loads)
            .same_time(&began(third.server.as_ref().unwrap(), 1))
    };
    assert!(!of(&first, 2));
    assert!(of(&first, 3));
    assert!(!of(&second, 1));
    assert!(of(&second, 2));
    // The later one's loads say nothing of the earlier.
    let (one, two) = (
        first.server.as_ref().unwrap(),
        second.server.as_ref().unwrap(),
    );
    assert!(!began(one, 1).same_time(&began(two, 9)));
    assert!(began(one, 1).begins_before(&began(two, 1)));
}
