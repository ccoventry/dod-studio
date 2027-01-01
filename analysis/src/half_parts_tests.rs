use super::*;
use crate::{AnalyzerState, Player, time::GameTime};
use std::time::Duration;

fn at(clock: f64, start: f64) -> GameTime {
    GameTime {
        real_offset: Duration::from_secs_f64(clock - start),
        viewdemo_offset: Duration::from_secs_f64(clock),
        frame_index: 0,
    }
}

/// One synthetic POV recording: six `alpha` players against six `bravo`
/// players, recorded by `recorder`, on a server clock from `clock_start`
/// for `length` seconds.
#[derive(Clone)]
struct Part {
    recorder: &'static str,
    map: &'static str,
    server: &'static str,
    address: Option<&'static str>,
    clock_start: f64,
    length: f64,
    /// alpha on the Axis side: the other half.
    swapped: bool,
    /// The recording saw the match go live.
    live: bool,
    clan: bool,
    hltv: bool,
    /// `(allied, axis)` at the recording's start and end.
    scores: Option<((i32, i32), (i32, i32))>,
    /// Seconds the server clock stood still inside the recording (a KTP
    /// tech pause): the recording runs that much longer than the clock.
    pause_secs: f64,
    /// The recorder has a per-demo `CONNECTION_n` id, not a SteamID.
    connection_recorder: bool,
}

impl Default for Part {
    fn default() -> Self {
        Part {
            recorder: "alpha1",
            map: "dod_saints2_b2",
            server: "K@R - Atlanta - KTP Match In Progress",
            address: None,
            clock_start: 600.0,
            length: 200.0,
            swapped: false,
            live: false,
            clan: true,
            hltv: false,
            scores: None,
            pause_secs: 0.0,
            connection_recorder: false,
        }
    }
}

impl Part {
    /// The part that follows this one after `gap` seconds on the server
    /// clock, the scores carrying on.
    fn then(&self, gap: f64, length: f64) -> Part {
        let end = self.scores.map(|(_, end)| end).unwrap_or((0, 0));
        Part {
            clock_start: self.clock_start + self.length + gap,
            length,
            live: false,
            scores: Some((end, (end.0 + 5, end.1 + 3))),
            ..self.clone()
        }
    }

    fn analysis(&self) -> Analysis {
        let mut state = AnalyzerState::default();
        let sides = if self.swapped {
            [("alpha", Team::Axis), ("bravo", Team::Allies)]
        } else {
            [("alpha", Team::Allies), ("bravo", Team::Axis)]
        };
        for (tag, team) in sides {
            for n in 1..=6 {
                let key = format!("{tag}{n}");
                let slot = state.players.len() as u8;
                if key == self.recorder && !self.hltv {
                    state.pov_player_index = Some(slot);
                }
                let mut p = Player::new_mock(slot, &key);
                if key == self.recorder && self.connection_recorder {
                    p.id = serde_json::from_str(&format!("\"CONNECTION_{slot}\"")).unwrap();
                }
                p.team = Some(team.clone());
                state.players.push(p);
            }
        }
        let end = self.clock_start + self.length;
        if let Some(((a0, x0), (a1, x1))) = self.scores {
            let s = &mut state.team_scores;
            s.add_team_score(
                at(self.clock_start + 1.0, self.clock_start),
                Team::Allies,
                a0,
            );
            s.add_team_score(at(self.clock_start + 1.0, self.clock_start), Team::Axis, x0);
            s.add_team_score(at(end, self.clock_start), Team::Allies, a1);
            s.add_team_score(at(end, self.clock_start), Team::Axis, x1);
        }
        state.match_start_witnessed = self.live;
        state.clan_match_detected = self.clan;
        state.server_name = Some(self.server.to_string());
        state.server_address = self.address.map(String::from);
        state.current_time = GameTime {
            real_offset: Duration::from_secs_f64(self.length + self.pause_secs),
            viewdemo_offset: Duration::from_secs_f64(end),
            frame_index: 0,
        };
        Analysis {
            demo_info: crate::DemoInfo {
                map_name: self.map.to_string(),
                demo_type: if self.hltv { "HLTV" } else { "POV" }.to_string(),
                playback_time: self.length as f32,
                ..Default::default()
            },
            state,
        }
    }
}

/// The first part of a half: it saw the match go live, 12-2 at its end.
fn first_part() -> Part {
    Part {
        live: true,
        scores: Some(((0, 0), (12, 2))),
        ..Part::default()
    }
}

fn find(parts: &[(&'static str, Part)]) -> Vec<HalfParts<&'static str>> {
    let analyses: Vec<Analysis> = parts.iter().map(|(_, p)| p.analysis()).collect();
    let input: Vec<(&'static str, &Analysis, Option<u64>)> = parts
        .iter()
        .zip(&analyses)
        .map(|((id, _), a)| (*id, a, None))
        .collect();
    find_half_parts(&input)
}

fn joined(a: &Part, b: &Part) -> Result<(), NotJoined> {
    check_join(&a.analysis(), &b.analysis())
}

#[test]
fn three_parts_in_a_row_are_one_half_in_clock_order() {
    let p1 = first_part();
    let p2 = p1.then(15.0, 500.0);
    let p3 = p2.then(29.0, 450.0);
    // Given out of order: the server clock orders them.
    let found = find(&[("p3", p3), ("p1", p1), ("p2", p2)]);
    assert_eq!(found.len(), 1);
    let half = &found[0];
    assert_eq!(half.parts, ["p1", "p2", "p3"]);
    assert_eq!(half.map, "dod_saints2_b2");
    assert_eq!(half.recorder_name, "alpha1");
    assert_eq!(half.confidence, PartsConfidence::Strong);
    assert_eq!(
        half.reason,
        "part 2 starts 15 s after part 1 on the server clock; scores 12-2 then 12-2; \
         part 3 starts 29 s after part 2 on the server clock; scores 17-5 then 17-5"
    );
}

#[test]
fn a_whole_half_alone_is_no_split_half() {
    assert!(find(&[("h1", first_part())]).is_empty());
}

#[test]
fn another_recorder_is_not_a_part() {
    let p1 = first_part();
    let other = Part {
        recorder: "alpha2",
        ..p1.then(15.0, 500.0)
    };
    assert!(find(&[("p1", p1), ("other", other)]).is_empty());
}

#[test]
fn another_map_is_not_a_part() {
    let p1 = first_part();
    let other = Part {
        map: "dod_anzio",
        ..p1.then(15.0, 500.0)
    };
    assert!(find(&[("p1", p1), ("other", other)]).is_empty());
}

#[test]
fn a_server_suffix_added_during_the_match_is_the_same_server() {
    let p1 = Part {
        server: "K@R - Atlanta",
        ..first_part()
    };
    let p2 = p1.then(15.0, 500.0);
    let p2 = Part {
        server: "K@R - Atlanta - KTP Match In Progress",
        ..p2
    };
    assert_eq!(joined(&p1, &p2), Ok(()));
}

#[test]
fn another_server_is_not_a_part() {
    let p1 = first_part();
    let p2 = Part {
        server: "K@R - Dallas",
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::OtherServer));
}

#[test]
fn a_name_that_only_starts_the_same_is_another_server() {
    let p1 = Part {
        server: "K@R - Atlanta",
        ..first_part()
    };
    let p2 = Part {
        server: "K@R - Atlanta2",
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::OtherServer));
}

#[test]
fn two_addresses_that_differ_are_two_servers() {
    let p1 = Part {
        address: Some("1.2.3.4:27015"),
        ..first_part()
    };
    let p2 = Part {
        address: Some("1.2.3.4:27016"),
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::OtherServer));
}

#[test]
fn a_demo_without_a_hostname_is_never_joined() {
    let p1 = first_part();
    let p2 = Part {
        server: "",
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::OtherServer));
}

#[test]
fn the_other_half_is_not_a_part() {
    let p1 = first_part();
    let p2 = Part {
        swapped: true,
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::OtherHalf));
}

#[test]
fn a_part_after_a_map_reload_is_not_a_continuation() {
    // The server clock restarts at a map load.
    let p1 = first_part();
    let p2 = Part {
        clock_start: 4.0,
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::ClockWentBack));
}

/// The recorder joins mid-round, so the demo's first time is that round's
/// start, replayed with the clock of a minute and a half before.
#[test]
fn a_round_replayed_from_before_the_recording_does_not_move_its_start() {
    let p2 = Part {
        scores: None,
        ..first_part().then(20.0, 500.0)
    };
    for replayed_at_ms in [400, 1200] {
        let mut joined_late = p2.analysis();
        joined_late.state.rounds.push(crate::Round::Completed {
            start_time: GameTime {
                real_offset: Duration::from_millis(replayed_at_ms),
                viewdemo_offset: Duration::from_secs_f64(p2.clock_start - 90.0),
                frame_index: 0,
            },
            end_time: at(p2.clock_start + 60.0, p2.clock_start),
            winner_stats: None,
        });
        let began = start_clock(&Features::of(&joined_late, None));
        assert!((began - p2.clock_start).abs() < 0.1, "{began}");
    }
}

/// A recording begun at a map load with a minute's pause in it has no time
/// before the load: a copy that ends ahead of the pause has the same start.
#[test]
fn a_pause_in_a_recording_from_a_map_load_does_not_start_it_below_zero() {
    let whole = Part {
        clock_start: 0.0,
        pause_secs: 60.0,
        scores: None,
        ..first_part()
    };
    assert_eq!(start_clock(&Features::of(&whole.analysis(), None)), 0.0);
}

/// A broken recording whose frames all say 1 ms: the second part of a half
/// still follows the first, by the first server time it carried.
#[test]
fn a_second_part_whose_frames_carry_no_time_still_follows_the_first() {
    let p1 = first_part();
    let p2 = p1.then(15.0, 500.0);
    let mut timeless = p2.analysis();
    timeless.state.current_time.real_offset = Duration::from_millis(1);
    let mut scores = crate::TeamScores::default();
    for (time, team, score) in p2.analysis().state.team_scores.iter() {
        let time = GameTime {
            real_offset: Duration::from_millis(1),
            ..time.clone()
        };
        scores.add_team_score(time, team.clone(), *score);
    }
    timeless.state.team_scores = scores;
    // The round every analysis starts with, from before the server's clock.
    timeless.state.rounds.push(crate::Round::Active {
        start_time: GameTime::default(),
        allies_kills: 0,
        axis_kills: 0,
    });
    let began = start_clock(&Features::of(&timeless, None));
    assert!((began - p2.clock_start).abs() <= 1.0, "{began}");
    assert_eq!(check_join(&p1.analysis(), &timeless), Ok(()));
}

/// The frame that closes an older Studio's repair is at 0 s with the server's
/// clock of the end: the repaired copy starts where its original does.
#[test]
fn a_repaired_copy_closed_at_0_s_starts_with_its_original() {
    let whole = Part {
        clock_start: 0.0,
        ..first_part()
    };
    let mut repaired = whole.analysis();
    repaired.state.current_time.real_offset = Duration::ZERO;
    assert_eq!(start_clock(&Features::of(&repaired, None)), 0.0);
}

#[test]
fn an_overlapping_recording_is_not_a_continuation() {
    let p1 = first_part();
    let overlapping = Part {
        clock_start: p1.clock_start + p1.length - 30.0,
        ..p1.then(0.0, 500.0)
    };
    assert_eq!(joined(&p1, &overlapping), Err(NotJoined::ClockWentBack));
    // Frame times rounded at either end are not an overlap.
    let touching = Part {
        clock_start: p1.clock_start + p1.length - 0.5,
        ..p1.then(0.0, 500.0)
    };
    assert_eq!(joined(&p1, &touching), Ok(()));
}

#[test]
fn a_part_after_a_long_gap_is_not_a_continuation() {
    let p1 = first_part();
    assert_eq!(joined(&p1, &p1.then(MAX_GAP_SECS, 500.0)), Ok(()));
    assert_eq!(
        joined(&p1, &p1.then(MAX_GAP_SECS + 1.0, 500.0)),
        Err(NotJoined::GapTooLong)
    );
}

#[test]
fn a_score_that_went_down_is_not_a_continuation() {
    let p1 = first_part();
    let p2 = Part {
        scores: Some(((11, 2), (20, 9))),
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::ScoreWentDown));
}

#[test]
fn going_live_again_after_a_live_part_is_a_restart() {
    let p1 = first_part();
    let p2 = Part {
        live: true,
        scores: Some(((12, 2), (14, 2))),
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::WentLiveAgain));
}

#[test]
fn a_warm_up_piece_joins_the_part_that_goes_live_as_likely() {
    // stealth's 13 s piece before the second half went live (KTP week 8).
    let warm_up = Part {
        live: false,
        clan: false,
        scores: Some(((0, 0), (0, 0))),
        clock_start: 100.0,
        length: 13.0,
        ..Part::default()
    };
    let live = Part {
        live: true,
        clan: true,
        scores: Some(((1, 0), (23, 11))),
        ..warm_up.then(29.0, 400.0)
    };
    let found = find(&[("warm-up", warm_up), ("live", live)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parts, ["warm-up", "live"]);
    assert_eq!(found[0].confidence, PartsConfidence::Likely);
}

#[test]
fn parts_without_a_clan_match_are_not_a_match_half() {
    let p1 = Part {
        clan: false,
        ..first_part()
    };
    let p2 = p1.then(15.0, 500.0);
    assert_eq!(joined(&p1, &p2), Ok(()));
    assert!(find(&[("p1", p1), ("p2", p2)]).is_empty());
}

#[test]
fn hltv_demos_are_never_parts() {
    let p1 = Part {
        hltv: true,
        ..first_part()
    };
    let p2 = p1.then(15.0, 500.0);
    assert!(find(&[("p1", p1), ("p2", p2)]).is_empty());
}

#[test]
fn a_break_in_the_chain_ends_the_run() {
    let p1 = first_part();
    let p2 = p1.then(15.0, 500.0);
    // A map reload, then a whole new half recorded by the same player.
    let after_reload = Part {
        clock_start: 50.0,
        live: true,
        swapped: true,
        scores: Some(((0, 0), (20, 30))),
        ..p2.clone()
    };
    let found = find(&[("p1", p1), ("p2", p2), ("next", after_reload)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parts, ["p1", "p2"]);
}

#[test]
fn two_recorders_split_in_the_same_half_are_two_results_in_input_order() {
    let a1 = first_part();
    let a2 = a1.then(15.0, 500.0);
    let b1 = Part {
        recorder: "bravo3",
        ..first_part()
    };
    let b2 = b1.then(40.0, 300.0);
    let found = find(&[("b1", b1), ("a1", a1), ("b2", b2), ("a2", a2)]);
    let parts: Vec<_> = found.iter().map(|h| h.parts.clone()).collect();
    assert_eq!(parts, [vec!["b1", "b2"], vec!["a1", "a2"]]);
}

/// The demos of `DS_GROUP_DEMOS` (a folder), else the PRE install's `dod`
/// folder: prints each demo with the split half it was put in, and checks
/// the halves known to be split (KTP season 8 week 8 on dod_saints2_b2:
/// stealth's first half in three parts and second in two, dyelife's first
/// half in two) and the controls known not to be (whole halves, the other
/// half, other recorders) when those files are in the folder. Fails when
/// it finds no demo.
/// `DS_GROUP_DEMOS=<folder> cargo test -p analysis --release -- --ignored --nocapture half_parts_on_real_demos`.
#[test]
#[ignore = "reads the split-half demos: DS_GROUP_DEMOS or the PRE install's dod folder"]
fn half_parts_on_real_demos() {
    let folder = std::env::var_os("DS_GROUP_DEMOS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
            )
        });
    let mut paths: Vec<_> = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e} (set DS_GROUP_DEMOS)", folder.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dem")))
        .collect();
    paths.sort();
    assert!(
        !paths.is_empty(),
        "no .dem files in {} (set DS_GROUP_DEMOS)",
        folder.display()
    );
    let mut names = Vec::new();
    let mut analyses = Vec::new();
    for p in &paths {
        let Ok(bytes) = std::fs::read(p) else {
            continue;
        };
        let Ok(mut a) = Analysis::try_from_bytes(&bytes) else {
            println!("skipped (no parse): {}", p.display());
            continue;
        };
        // A whole folder's analyses wait in memory for one call.
        crate::trim_for_grouping(&mut a);
        names.push(p.file_name().unwrap().to_string_lossy().to_string());
        analyses.push(a);
    }
    let input: Vec<(String, &Analysis, Option<u64>)> = names
        .iter()
        .zip(&analyses)
        .map(|(n, a)| (n.clone(), a, None))
        .collect();
    let found = find_half_parts(&input);

    println!("file\trecorder\tserver\tmap\tclock start-end\tgroup");
    for (n, a) in names.iter().zip(&analyses) {
        let f = Features::of(a, None);
        let start = start_clock(&f);
        let group = found
            .iter()
            .position(|h| h.parts.contains(n))
            .map_or("-".to_string(), |g| format!("{}", g + 1));
        println!(
            "{n}\t{}\t{}\t{}\t{:.0}-{:.0}\t{group}",
            f.recorder.as_deref().unwrap_or("?"),
            a.state.server_name.as_deref().unwrap_or("?"),
            f.map,
            start,
            f.clock_end,
        );
    }
    for (g, h) in found.iter().enumerate() {
        println!(
            "group {}: {:?} {:?} {} ({}): {}",
            g + 1,
            h.parts,
            h.confidence,
            h.map,
            h.recorder_name,
            h.reason
        );
    }

    let has = |n: &str| names.iter().any(|x| x == n);
    let group_of = |n: &str| found.iter().find(|h| h.parts.iter().any(|p| p == n));
    let expect_group = |parts: &[&str]| {
        if parts.iter().all(|p| has(p)) {
            let h = group_of(parts[0]).unwrap_or_else(|| panic!("{} in no group", parts[0]));
            assert_eq!(h.parts, parts, "the split half of {}", parts[0]);
        }
    };
    expect_group(&[
        "ktps8w8-stealth_ih_saints_h1_p1.dem",
        "ktps8w8-stealth_ih_saints_h1_p2.dem",
        "ktps8w8-stealth_ih_saints_h1_p3.dem",
    ]);
    expect_group(&[
        "ktps8w8-stealth_ih_saints_h2_p1.dem",
        "ktps8w8-stealth_ih_saints_h2_p2.dem",
    ]);
    expect_group(&[
        "ktps8w8-dyelife_ih_saints_h1_p1.dem",
        "ktps8w8-dyelife_ih_saints_h1_p2.dem",
    ]);
    for alone in [
        "ktps8w8-dyelife_ih_saints_h2.dem",
        "ktps8w8-element_ih_saints_h1.dem",
        "ktps8w8-element_ih_saints_h2.dem",
        "ktps8w8-gorilla_ih_saints_h1.dem",
        "ktps8w8-m00cat_ih_saints_h1.dem",
        "ktps8w8-m00cat_ih_saints_h2.dem",
        "ktps8w7-stealth_over_harr_h1.dem",
        "ktps8w7-stealth_over_harr_h2.dem",
        "wsod25_ply2_m1_h1_warchyld_dod_anzio_1.dem",
        "wsod25_ply2_m1_h1_warchyld_dod_anzio_3.dem",
        "wsod25_ply2_m3_h2_dyelife_dod_harrington_2.dem",
        "wsod25_ply2_m3_h2_dyelife_dod_harrington_6.dem",
    ] {
        assert!(group_of(alone).is_none(), "{alone} should be in no group");
    }
    // Whatever the folder: one recorder and map per group, clock in order.
    for h in &found {
        assert!(h.parts.len() >= 2);
        let fs: Vec<Features> = h
            .parts
            .iter()
            .map(|p| {
                let i = names.iter().position(|n| n == p).unwrap();
                Features::of(&analyses[i], None)
            })
            .collect();
        assert!(fs.iter().all(|f| f.map == h.map));
        assert!(
            fs.iter()
                .all(|f| f.recorder.as_deref() == Some(&h.recorder))
        );
        assert!(fs.windows(2).all(|w| w[0].clock_start <= w[1].clock_start));
    }
}

#[test]
fn another_match_between_the_parts_on_the_clock_does_not_break_the_half() {
    // One player's demo of another match on the same map: its own map load
    // puts its clock between this half's parts (seen in the movie install's
    // dod folder: dyelife's KTP week 8 parts around his other saints demos).
    let p1 = first_part();
    let p2 = p1.then(15.0, 500.0);
    let other_match = Part {
        clock_start: p1.clock_start + 50.0,
        length: 1300.0,
        live: true,
        scores: Some(((0, 0), (40, 30))),
        ..first_part()
    };
    let found = find(&[("p1", p1), ("other", other_match), ("p2", p2)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parts, ["p1", "p2"]);
}

#[test]
fn of_two_copies_of_a_part_the_first_listed_is_used() {
    let p1 = first_part();
    let p2 = p1.then(15.0, 500.0);
    let found = find(&[("p1", p1), ("copy a", p2.clone()), ("copy b", p2)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parts, ["p1", "copy a"]);
}

#[test]
fn a_tech_pause_inside_the_later_part_does_not_hide_the_half() {
    // The server clock stood still for 60 s while the recording ran on, so
    // the end clock minus the recording's length lands before part 1 ended;
    // the first score the part carried gives its real start (#1646 review).
    let p1 = first_part();
    let p2 = Part {
        pause_secs: 60.0,
        ..p1.then(11.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Ok(()));
    assert_eq!(find(&[("p1", p1), ("p2", p2)]).len(), 1);
}

#[test]
fn a_warm_up_piece_far_from_the_next_part_is_not_a_part() {
    // A scoreless piece from one map load against a half of the same teams
    // from another: only the clock ties them, so it must be close.
    let warm_up = Part {
        live: false,
        scores: Some(((0, 0), (0, 0))),
        clock_start: 100.0,
        length: 13.0,
        ..Part::default()
    };
    let near = Part {
        live: true,
        scores: Some(((1, 0), (23, 11))),
        ..warm_up.then(60.0, 400.0)
    };
    assert_eq!(joined(&warm_up, &near), Ok(()));
    let far = Part {
        live: true,
        scores: Some(((1, 0), (40, 30))),
        ..warm_up.then(387.0, 400.0)
    };
    assert_eq!(joined(&warm_up, &far), Err(NotJoined::WarmUpGapTooLong));
}

#[test]
fn of_several_copies_of_a_part_the_longest_is_used() {
    // A damaged original (its clock stops early) and two repaired copies.
    let p1 = first_part();
    let p2 = p1.then(6.0, 1290.0);
    let damaged = Part {
        length: 70.0,
        ..p2.clone()
    };
    let found = find(&[
        ("p1", p1),
        ("damaged", damaged),
        ("repair a", p2.clone()),
        ("repair b", p2),
    ]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parts, ["p1", "repair a"]);
}

#[test]
fn two_copies_of_a_short_piece_do_not_lose_the_half() {
    // Scoreless and not live, so each copy would carry on from the other.
    let piece = Part {
        length: 0.5,
        ..Part::default()
    };
    let next = piece.then(10.0, 500.0);
    let found = find(&[("a", piece.clone()), ("b", piece), ("next", next)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].parts, ["a", "next"]);
}

#[test]
fn a_recorder_without_a_steam_id_is_never_joined() {
    // A per-demo connection number identifies nobody across demos.
    let p1 = Part {
        connection_recorder: true,
        ..first_part()
    };
    let p2 = p1.then(15.0, 500.0);
    assert!(find(&[("p1", p1), ("p2", p2)]).is_empty());
}

#[test]
fn a_part_that_scored_is_live_even_without_seeing_the_live() {
    // Joined late (it never saw the match go live) but a team had scored:
    // a later part that sees the match go live again is a restart.
    let p1 = Part {
        live: false,
        ..first_part()
    };
    let p2 = Part {
        live: true,
        ..p1.then(15.0, 500.0)
    };
    assert_eq!(joined(&p1, &p2), Err(NotJoined::WentLiveAgain));
}
