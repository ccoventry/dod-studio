//! Tests on `test-fixtures/ci_fixture.dem`, a real POV recording checked in so
//! CI runs the analyzer on real network traffic (see `test-fixtures/README.md`).
//! The expected values are what the recording contains: the recorder played
//! Allies rifleman against five Sturmbot bots on dod_anzio.

use crate::*;
use dod::Class;
use std::collections::HashMap;

pub(crate) fn fixture() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    );
    std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

pub(crate) fn analysis() -> &'static Analysis {
    static ANALYSIS: std::sync::OnceLock<Analysis> = std::sync::OnceLock::new();
    ANALYSIS.get_or_init(|| Analysis::try_from_bytes(&fixture()).unwrap())
}

const RECORDER: &str = "76561197961831029";

fn player(name: &str) -> &'static Player {
    analysis()
        .state
        .players
        .iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no player {name}"))
}

#[test]
fn demo_header_and_server() {
    let a = analysis();
    assert_eq!(a.demo_info.demo_type, "POV");
    assert_eq!(a.demo_info.map_name, "dod_anzio");
    assert_eq!(a.demo_info.demo_protocol, 5);
    assert_eq!(a.demo_info.network_protocol, 48);
    assert_eq!(a.state.server_name.as_deref(), Some("DoD v1.2"));
    assert!(!a.state.allies_are_british);
}

#[test]
fn scoreboard() {
    // (name, team, score, kills, deaths), as the game's scoreboard ended.
    let expected = [
        ("CI_FIXTURE DEMO TESTER", Team::Allies, 4, 8, 3),
        ("Cpl. Preddy", Team::Allies, 7, 3, 4),
        ("Pvt. Clopton", Team::Allies, 3, 2, 4),
        ("Gefr. Fortune", Team::Axis, 8, 5, 2),
        ("Maj. Metzler", Team::Axis, 6, 3, 5),
        ("Gmnr. Krause", Team::Axis, 6, 0, 6),
    ];
    assert_eq!(analysis().state.players.len(), expected.len());
    for (name, team, score, kills, deaths) in expected {
        let p = player(name);
        assert_eq!(p.team, Some(team), "{name}");
        assert_eq!(p.stats, (score, kills, deaths), "{name}");
    }
    let recorder = player("CI_FIXTURE DEMO TESTER");
    assert_eq!(recorder.id.to_string(), RECORDER);
    assert_eq!(recorder.class, Some(Class::Rifleman));
}

#[test]
fn team_scores() {
    let scores = &analysis().state.team_scores;
    assert_eq!(scores.get_team_score(Team::Allies), 10);
    assert_eq!(scores.get_team_score(Team::Axis), 66);
}

#[test]
fn weapon_breakdowns() {
    // weapon -> (kills, team kills)
    let recorder: HashMap<Weapon, (u32, u32)> = [
        (Weapon::Garand, (4, 0)),
        (Weapon::Kabar, (2, 0)),
        (Weapon::M1911, (1, 0)),
        (Weapon::Mk2Grenade, (1, 1)),
        (Weapon::Unknown, (0, 1)),
    ]
    .into();
    assert_eq!(player("CI_FIXTURE DEMO TESTER").weapon_breakdown, recorder);

    let fortune: HashMap<Weapon, (u32, u32)> =
        [(Weapon::ScopedK98, (3, 0)), (Weapon::Spade, (2, 0))].into();
    assert_eq!(player("Gefr. Fortune").weapon_breakdown, fortune);
}

#[test]
fn rounds() {
    let rounds = &analysis().state.rounds;
    assert_eq!(rounds.len(), 3);
    assert!(matches!(
        rounds[1],
        Round::Completed {
            winner_stats: Some((Team::Axis, 5)),
            ..
        }
    ));
}

#[test]
fn chat() {
    let said = |kind: ChatType, text: &str| {
        analysis().state.chat_messages.iter().any(|c| {
            c.chat_type == kind
                && c.text == text
                && c.sender_name.as_deref() == Some("CI_FIXTURE DEMO TESTER")
        })
    };
    assert!(said(ChatType::Mm1, "hello"), "all chat");
    assert!(said(ChatType::Mm2, "hi"), "team chat");
}

#[test]
fn flag_captures() {
    let objectives = &analysis().state.objectives;
    assert_eq!(objectives.flags.len(), 5);
    assert_eq!(objectives.captures.len(), 15);
    let by_recorder: Vec<_> = objectives
        .captures
        .iter()
        .filter(|c| {
            c.capper
                .as_ref()
                .is_some_and(|id| id.to_string() == RECORDER)
        })
        .map(|c| c.flag_name.as_str())
        .collect();
    assert_eq!(by_recorder, ["POINT_ANZIO_HILL", "POINT_ANZIO_HILL"]);
}

#[test]
fn cap_breaks() {
    // Two timed captures, both completed: nothing to break (#192). This pins
    // that a recording with no cancel credits nobody and counts nothing.
    let state = &analysis().state;
    let outcomes: Vec<_> = state
        .objectives
        .attempts
        .iter()
        .map(|a| (a.outcome.clone(), a.cancel_cause.clone()))
        .collect();
    assert_eq!(
        outcomes,
        [
            (AttemptOutcome::Captured, None),
            (AttemptOutcome::Captured, None)
        ]
    );
    assert_eq!(state.objectives.blocks_unattributed, 0);
    assert_eq!(state.objectives.attempts_abandoned, 0);
    assert!(state.players.iter().all(|p| p.cap_breaks == 0));
}

#[test]
fn highlights_keep_their_kill_time_slots() {
    // Everyone is still in the game at this demo's end, so each highlight's
    // slot is also the one they end in, and none is dropped.
    let found = crate::highlights::highlights(analysis());
    let mut per_player: Vec<(&str, usize)> = Vec::new();
    for h in &found.all {
        let p = player(&h.player);
        let Connection::Connected { client_id } = p.connection else {
            panic!("{} left before the end", h.player);
        };
        assert_eq!(h.slot, Some(client_id), "{}", h.player);
        match per_player.iter_mut().find(|(name, _)| *name == p.name) {
            Some((_, n)) => *n += 1,
            None => per_player.push((p.name.as_str(), 1)),
        }
    }
    assert_eq!(per_player, EXPECTED_HIGHLIGHTS);
}

/// Highlights per player, in the analysis' player order.
const EXPECTED_HIGHLIGHTS: [(&str, usize); 4] = [
    ("Cpl. Preddy", 1),
    ("CI_FIXTURE DEMO TESTER", 3),
    ("Pvt. Clopton", 1),
    ("Gefr. Fortune", 2),
];

#[test]
fn optimized_matches_unoptimized() {
    crate::tests::assert_optimized_matches_unoptimized(&fixture()).unwrap();
}

/// So a folder run can skip it and go on (#2140).
#[test]
fn a_demo_that_does_not_parse_is_an_error_not_a_panic() {
    let mut demo = fixture();
    demo[540..544].copy_from_slice(&i32::MAX.to_le_bytes());
    let why = crate::tests::assert_optimized_matches_unoptimized(&demo).unwrap_err();
    assert!(why.contains("cannot parse demo"), "{why}");
}

#[test]
fn pov_stats() {
    let pov = &analysis().state.pov_stats;
    assert_eq!(pov.suicides, 2);
    assert_eq!(pov.hits_taken, 4);
    let garand = &pov.weapon_stats[&Weapon::Garand];
    assert_eq!(
        (garand.kills, garand.bullets_fired, garand.reloads),
        (4, 10, 1)
    );
}

/// #811: a damaged copy of the fixture is analysed up to the break, and says
/// where that is. Built here, so CI runs it.
pub(crate) mod damaged {
    use super::*;

    fn total_kills(analysis: &Analysis) -> usize {
        analysis
            .state
            .players
            .iter()
            .map(|p| p.stats.1.max(0) as usize)
            .sum()
    }

    fn assert_partial(damaged: &Analysis) {
        let full = analysis();
        let damage = damaged
            .demo_info
            .damage
            .as_ref()
            .expect("the break is noted");
        let end = full.state.current_time.viewdemo_offset.as_secs_f32();
        assert!(
            damage.read_up_to_secs > 0.0 && damage.read_up_to_secs < end,
            "{damage:?}, the whole demo runs to {end}"
        );
        // The analysis is the demo's up to there.
        assert!(
            damaged.state.current_time.viewdemo_offset.as_secs_f32() <= damage.read_up_to_secs,
            "{damage:?}"
        );
        assert!(total_kills(damaged) <= total_kills(full));
        assert!(damage.bytes_unread > 0 && !damage.reason.is_empty());
    }

    #[test]
    fn an_intact_demo_is_not_damaged() {
        assert_eq!(analysis().demo_info.damage, None);
    }

    /// Cut right after a whole frame, every frame reads, but the directory is
    /// gone with the end of the file, so `playdemo` refuses it (#1983):
    /// damaged all the same, at the end, with nothing unread.
    #[test]
    fn a_file_cut_on_a_frame_edge_is_damaged_at_its_end() {
        let bytes = fixture();
        let edge = crate::repair::find_first_hole(&bytes[..bytes.len() / 2])
            .expect("cut")
            .byte_offset as usize;
        let damaged = Analysis::try_from_bytes(&bytes[..edge]).expect("reads");
        let damage = damaged.demo_info.damage.expect("the cut is noted");
        assert_eq!(damage.byte_offset, edge as u64);
        assert_eq!(damage.bytes_unread, 0);
        assert!(damage.is_cut_off(), "{damage:?}");
        assert!(damage.read_up_to_secs > 0.0, "{damage:?}");
    }

    /// Cut 10 bytes into its directory, every frame is whole: the damage is
    /// where the frames end, the directory's offset, not the file's end.
    #[test]
    fn a_file_cut_inside_its_directory_is_damaged_where_its_frames_end() {
        let bytes = fixture();
        let directory = dod::le::u32_at(&bytes, 540).unwrap() as u64;
        let damaged = Analysis::try_from_bytes(&bytes[..bytes.len() - 10]).expect("reads");
        let damage = damaged.demo_info.damage.expect("the cut is noted");
        assert_eq!(damage.byte_offset, directory, "{damage:?}");
    }

    /// A recording that never finished has no directory either, so it counts
    /// as cut off where its frames end (#1983), and its zeros in a stopped
    /// copy change nothing of that (#2059). Every frame reads.
    #[test]
    fn an_unfinished_demo_is_cut_off_where_its_frames_end() {
        let bytes = unfinished();
        let read = Analysis::try_from_bytes(&bytes).expect("read by its frames");
        assert_eq!(total_kills(&read), total_kills(analysis()));
        let damage = read.demo_info.damage.expect("the lost directory is noted");
        assert!(damage.is_cut_off(), "{damage:?}");
        assert_eq!(damage.byte_offset, bytes.len() as u64);
    }

    #[test]
    fn a_file_cut_short_is_read_up_to_the_cut() {
        let bytes = fixture();
        let damaged =
            Analysis::try_from_bytes(&bytes[..bytes.len() / 2]).expect("half a demo reads");
        assert_partial(&damaged);
    }

    /// Cut partway through a frame, the file has lost its directory too, and
    /// its damage says so (viewdemo plays it up to the cut, the console's
    /// playdemo refuses it), not just where it stops.
    #[test]
    fn a_file_cut_partway_through_a_frame_says_it_was_cut_off() {
        let bytes = fixture();
        let damaged = Analysis::try_from_bytes(&bytes[..bytes.len() / 2]).unwrap();
        let damage = damaged.demo_info.damage.unwrap();
        assert!(damage.is_cut_off(), "{damage:?}");
        assert!(
            damage.summary().starts_with("Damaged demo: cut off at "),
            "{}",
            damage.summary()
        );
    }

    #[test]
    fn a_bad_message_length_is_read_up_to_its_frame() {
        let bytes = fixture();
        let demo = dem::open_demo_from_bytes(&bytes).unwrap();
        let spans: Vec<_> = demo
            .directory
            .entries
            .iter()
            .flat_map(|e| &e.frames)
            .filter_map(|f| match &f.frame_data {
                FrameData::NetworkMessage(n) => n.1.source_span.clone(),
                _ => None,
            })
            .collect();
        let span = &spans[spans.len() * 2 / 3];
        let mut mangled = bytes.clone();
        mangled[span.start - 4..span.start].copy_from_slice(&0x0010_0000u32.to_le_bytes());

        let damaged = Analysis::try_from_bytes(&mangled).expect("the frames before it read");
        assert_partial(&damaged);
        let damage = damaged.demo_info.damage.unwrap();
        assert_eq!(damage.reason, "message length too long: 1048576");
        assert!(!damage.is_cut_off());
        let summary = damage.summary();
        assert!(
            summary.starts_with(&format!(
                "Damaged demo: {}, the rest (",
                damage.read_up_to_text()
            )),
            "{summary}"
        );
        assert!(damage.byte_offset < span.start as u64);
    }

    #[test]
    fn the_note_survives_the_cache() {
        let bytes = fixture();
        let damaged = Analysis::try_from_bytes(&bytes[..bytes.len() / 2]).unwrap();
        let json = serde_json::to_string(&damaged).unwrap();
        let back: Analysis = serde_json::from_str(&json).unwrap();
        assert_eq!(back.demo_info.damage, damaged.demo_info.damage);
    }

    /// The first `keep` of `bytes`, then zeros to its full size: a copy that
    /// stopped after Windows gave the file its full size, its directory among
    /// the zeros.
    pub(crate) fn padded(bytes: &[u8], keep: usize) -> Vec<u8> {
        let mut padded = bytes[..keep].to_vec();
        padded.resize(bytes.len(), 0);
        padded
    }

    /// `bytes` cut at `keep`, with and without zeros to its full size, read
    /// the same, its damage among it.
    pub(crate) fn assert_reads_as_the_same_cut(bytes: &[u8], keep: usize) {
        let damaged = Analysis::try_from_bytes(&padded(bytes, keep))
            .unwrap_or_else(|e| panic!("{keep}: {e}"));
        // Recording that ends in zero bytes can't be told from the padding:
        // the cut is where the last non-zero byte ends.
        let end = bytes[..keep].iter().rposition(|&b| b != 0).unwrap() + 1;
        let cut = Analysis::try_from_bytes(&bytes[..end]).unwrap();
        assert_eq!(damaged.demo_info.damage, cut.demo_info.damage, "{keep}");
        // The whole state, maps compared by key whatever their order.
        assert_eq!(
            serde_json::to_value(&damaged).unwrap(),
            serde_json::to_value(&cut).unwrap(),
            "{keep}"
        );
    }

    /// The fixture as a recording that never finished: header offset 0, no
    /// directory after its frames.
    pub(crate) fn unfinished() -> Vec<u8> {
        let mut bytes = fixture();
        let directory = dod::le::u32_at(&bytes, 540).unwrap() as usize;
        bytes.truncate(directory);
        bytes[540..544].fill(0);
        bytes
    }

    /// The zeros read as an empty directory, and the analysis was empty
    /// (#2059); then the frame the copy stopped in read with zeros for its
    /// rest, one frame more than a plain cut (at 2,406,312 bytes a zeroed
    /// clock made it "read up to 0:00"). The padded copy now reads exactly
    /// as the same cut without the zeros, at every cut point.
    #[test]
    fn a_copy_cut_off_at_full_size_reads_as_the_same_cut() {
        let bytes = fixture();
        let named = 2_406_312;
        let points = (0..24).map(|k| bytes.len() / 5 + k * (bytes.len() * 3 / 5) / 24);
        for keep in std::iter::once(named).chain(points) {
            assert_reads_as_the_same_cut(&bytes, keep);
        }
    }

    /// A copy that stopped inside the directory keeps its entry count, and its
    /// entries' offsets are zeros. Read as entries they pointed at the demo's
    /// own header, and the damage was there (#2059).
    #[test]
    fn a_copy_cut_off_inside_its_directory_reads_as_the_same_cut() {
        let bytes = fixture();
        let directory = dod::le::u32_at(&bytes, 540).unwrap() as usize;
        for into in [1, 4 + 40, 4 + 92, 4 + 92 + 40] {
            assert_reads_as_the_same_cut(&bytes, directory + into);
        }
    }

    /// A recording that never finished has no directory for the zeros to hold,
    /// and they are told by their number instead (#2059).
    #[test]
    fn an_unfinished_demo_cut_off_at_full_size_reads_as_the_same_cut() {
        let bytes = unfinished();
        for k in 0..6 {
            assert_reads_as_the_same_cut(&bytes, bytes.len() / 5 + k * bytes.len() / 8);
        }
    }

    /// At two thirds the copy has kills and highlights before the cut.
    #[test]
    fn a_copy_cut_off_at_full_size_lists_its_highlights_up_to_the_cut() {
        let bytes = fixture();
        let damaged = Analysis::try_from_bytes(&padded(&bytes, bytes.len() * 2 / 3)).unwrap();
        assert!(total_kills(&damaged) > 0);
        assert!(!crate::highlights::highlights(&damaged).all.is_empty());
    }

    #[test]
    fn summary_reads_in_words() {
        let damage = DemoDamage {
            read_up_to_secs: 125.9,
            frame_index: 7,
            byte_offset: 1000,
            bytes_unread: 15 << 20,
            reason: "message length too long: 70000".into(),
        };
        assert_eq!(
            damage.summary(),
            "Damaged demo: read up to 2:05, the rest (15.0 MB) does not parse."
        );
        let small = DemoDamage {
            bytes_unread: 1500,
            ..damage
        };
        assert!(
            small.summary().contains("the rest (2 KB)"),
            "{}",
            small.summary()
        );
    }

    #[test]
    fn a_cut_off_files_summary_says_it_plays_up_to_the_cut() {
        let bytes = fixture();
        let damage = Analysis::try_from_bytes(&bytes[..bytes.len() / 2])
            .unwrap()
            .demo_info
            .damage
            .unwrap();
        let cut = DemoDamage {
            read_up_to_secs: 410.2,
            bytes_unread: 0,
            ..damage
        };
        assert_eq!(
            cut.summary(),
            "Damaged demo: cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console."
        );
        // As a build before the reason was shortened saved it in the cache.
        let saved = DemoDamage {
            reason: format!("{} and its directory is missing", cut.reason),
            ..cut
        };
        assert!(saved.is_cut_off());
    }

    /// The demo #811 was seen on: an HLTV recording whose server crashed a
    /// minute or two after the clan match went live. Not in the tree (19.6 MB);
    /// set `DOD_DAMAGED_DEMO` to it, or keep it in the POST install's `dod\`.
    #[test]
    #[ignore = "needs hltv-2508021304-dod_solitude_b2.dem from #811: DOD_DAMAGED_DEMO or the POST install's dod folder"]
    fn the_damaged_demo_from_811_reads_up_to_its_break() {
        let path = std::env::var_os("DOD_DAMAGED_DEMO")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(concat!(
                    r"C:\Program Files (x86)\Steam\steamapps\common",
                    r"\Half-Life - POST-Anniversary for Movies\dod",
                    r"\hltv-2508021304-dod_solitude_b2.dem"
                ))
            });
        let bytes = std::fs::read(&path).unwrap_or_else(|e| {
            panic!(
                "{}: {e} (set DOD_DAMAGED_DEMO to the damaged demo from #811)",
                path.display()
            )
        });
        assert!(
            dem::open_demo_from_bytes(&bytes).is_err(),
            "the strict parse refuses it"
        );
        let analysis = Analysis::try_from_bytes(&bytes).expect("the frames before the break read");
        let damage = analysis
            .demo_info
            .damage
            .clone()
            .expect("the break is noted");
        assert!(damage.read_up_to_secs > 60.0, "{damage:?}");
        assert!(!analysis.state.players.is_empty());
        println!(
            "{}: {} at frame {}, byte {} ({}); {} players, {} kills",
            path.display(),
            damage.summary(),
            damage.frame_index,
            damage.byte_offset,
            damage.reason,
            analysis.state.players.len(),
            total_kills(&analysis)
        );
    }

    /// #15's four damaged POV demos (`docs/goldsrc_demo_salvage.md`), each
    /// with holes partway: read up to the first one. Not in the tree (80 to
    /// 115 MB each); set `DOD_SALVAGE_DEMOS` to the folder holding them, or
    /// keep them in the PRE install's `dod\`.
    #[test]
    #[ignore = "needs the four damaged monday-wsod25_r07 demos from #15: DOD_SALVAGE_DEMOS or the PRE install's dod folder"]
    fn the_damaged_pov_demos_from_15_read_up_to_their_first_hole() {
        const DEMOS: [&str; 4] = [
            "monday-wsod25_r07_m1_h1.dem",
            "monday-wsod25_r07_m1_h2.dem",
            "monday-wsod25_r07_m3_h1-1.dem",
            "monday-wsod25_r07_m3_h2.dem",
        ];
        let folder = std::env::var_os("DOD_SALVAGE_DEMOS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(
                    r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
                )
            });
        for name in DEMOS {
            let path = folder.join(name);
            let bytes = std::fs::read(&path).unwrap_or_else(|e| {
                panic!(
                    "{}: {e} (set DOD_SALVAGE_DEMOS to the folder holding #15's demos)",
                    path.display()
                )
            });
            let analysis = Analysis::try_from_bytes(&bytes)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let damage = analysis
                .demo_info
                .damage
                .clone()
                .unwrap_or_else(|| panic!("{}: no break noted", path.display()));
            println!(
                "{name}: {} at frame {}, byte {} of {} ({}); {} players, {} kills",
                damage.summary(),
                damage.frame_index,
                damage.byte_offset,
                bytes.len(),
                damage.reason,
                analysis.state.players.len(),
                total_kills(&analysis)
            );
        }
    }
}

#[test]
fn headshots_are_told_from_the_helmet_events() {
    let kills = &analysis().state.kill_positions;
    let count = |wanted| kills.iter().filter(|k| k.headshot == wanted).count();
    // 18 deaths, seven with a helmet pop on their frame; no British victim
    // and no double kill on a frame the position can't settle.
    assert_eq!(kills.len(), 18);
    assert_eq!(count(Headshot::Yes), 7);
    assert_eq!(count(Headshot::No), 11);
    assert_eq!(count(Headshot::Unknown), 0);
}

#[test]
fn the_recorders_kills_carry_their_shot() {
    let recorder = player("CI_FIXTURE DEMO TESTER").id.clone();
    let kills = &analysis().state.kill_positions;
    let (own, others): (Vec<_>, Vec<_>) = kills
        .iter()
        .partition(|k| k.killer.as_ref() == Some(&recorder));
    assert!(others.iter().all(|k| k.shot.is_none()));
    // No scope on a Garand, a Colt, a knife or a grenade.
    assert!(own.iter().all(|k| k.shot.unwrap().zoomed == Some(false)));
    // How the view turned into each, in demo order: degrees over 0.25 s and
    // over 0.6 s, and the peak. Worked out from the demo's own bytes by a
    // separate script. The second is a flick.
    let turns: Vec<_> = own
        .iter()
        .map(|k| k.shot.unwrap().turn.unwrap())
        .map(|turn| [turn.degrees, turn.degrees_longer, turn.peak])
        .collect();
    let expected = [
        [1.3, 4.4, 61.4],
        [45.9, 49.5, 249.1],
        [5.0, 6.4, 38.5],
        [4.4, 4.5, 46.3],
        [0.1, 1.1, 1.8],
        [1.7, 4.9, 29.0],
        [2.3, 2.9, 18.5],
        [6.0, 7.7, 35.0],
    ];
    assert_eq!(turns.len(), expected.len(), "{turns:?}");
    for (got, want) in turns.iter().zip(expected) {
        let close = got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.15);
        assert!(close, "{got:?} for {want:?}");
    }
    // Seconds the gun was quiet before and after the round that killed, as
    // the demo's `CurWeapon` messages time them, by gun kill in demo order.
    let quiet: Vec<_> = own
        .iter()
        .filter(|k| matches!(k.weapon, Weapon::Garand | Weapon::M1911))
        .map(|k| {
            let shot = k.shot.unwrap();
            (shot.quiet_before.unwrap(), shot.quiet_after.unwrap())
        })
        .collect();
    let expected = [
        (0.463, 10.0),
        (10.0, 8.931),
        (8.931, 0.388),
        (10.0, 10.0),
        (3.365, 0.15),
    ];
    assert_eq!(quiet.len(), expected.len());
    for (got, want) in quiet.iter().zip(expected) {
        assert!((got.0 - want.0).abs() < 0.002, "{got:?} for {want:?}");
        assert!((got.1 - want.1).abs() < 0.002, "{got:?} for {want:?}");
    }
    // A knife or a grenade fires no round.
    assert!(
        own.iter()
            .filter(|k| matches!(k.weapon, Weapon::Kabar | Weapon::Mk2Grenade))
            .all(|k| k.shot.unwrap().quiet_before.is_none())
    );
}

#[test]
fn a_highlight_counts_its_headshots() {
    let highlights = highlights::highlights(analysis());
    let total: usize = highlights.all.iter().map(|h| h.headshot_counts().0).sum();
    let kills: usize = highlights.all.iter().map(|h| h.kills.len()).sum();
    // Every kill a player scored (no teamkills in this demo) carries its verdict.
    assert!(total > 0 && total <= kills);
    assert!(highlights.all.iter().all(|h| h.headshot_counts().1 == 0));
}

#[test]
fn a_kill_by_another_player_carries_a_plausible_distance() {
    let kills = &analysis().state.kill_positions;
    let measured: Vec<f32> = kills.iter().filter_map(|k| k.distance).collect();
    // The recorder is in most of the demo's kills, so some have both origins.
    assert!(!measured.is_empty(), "no kill has a distance");
    // One world unit is an inch: a fight on dod_anzio is between 0 and 100 m.
    let limit = 100.0 / 0.0254;
    assert!(
        measured.iter().all(|d| *d > 0.0 && *d < limit),
        "{measured:?}"
    );
    // A distance needs a killer other than the victim, and both origins.
    for k in kills.iter().filter(|k| k.distance.is_some()) {
        assert!(k.killer.is_some() && k.killer != k.victim);
        assert!(k.killer_origin.is_some() && k.victim_origin.is_some());
    }
}

#[test]
fn capture_areas() {
    // #1132: the recorder's own kills and deaths say whether they were
    // capping (the demo has ClientAreas for them), nobody else's do, and with
    // no cancelled capture nothing cleared a flag.
    let state = &analysis().state;
    let recorder = &player("CI_FIXTURE DEMO TESTER").id;
    let mut capping = (0, 0);
    for kill in &state.kill_positions {
        let tags = kill.capture_area;
        let by_recorder = kill.killer.as_ref() == Some(recorder);
        let of_recorder = kill.victim.as_ref() == Some(recorder);
        assert_eq!(tags.killer_capping != Capping::Unknown, by_recorder);
        assert_eq!(tags.victim_capping != Capping::Unknown, of_recorder);
        assert!(!tags.cleared_flag);
        capping.0 += usize::from(tags.killer_capping == Capping::Yes);
        capping.1 += usize::from(tags.victim_capping == Capping::Yes);
    }
    let visits: Vec<_> = state
        .capture_areas
        .recorder_visits
        .iter()
        .map(|v| (v.area, v.left.is_some()))
        .collect();
    // Three of the recorder's eight kills came while on a flag.
    assert_eq!(capping, (3, 0));
    assert_eq!(visits.len(), 8);
    assert!(visits.iter().all(|(area, left)| *area <= 1 && *left));
    assert_eq!(state.capture_areas.attackers.len(), 21);
}

#[test]
fn distance_walked_follows_the_recorders_team_and_what_the_recorder_saw() {
    let state = &analysis().state;
    let recorder = player("CI_FIXTURE DEMO TESTER");
    // Pinned as measured (travel_probe): 38,150 units is 969 m over 282 s.
    assert!(
        (recorder.travel.distance - 38_150.0).abs() < 5.0,
        "{:?}",
        recorder.travel
    );
    assert!(
        (recorder.travel.seconds - 282.0).abs() < 0.5,
        "{:?}",
        recorder.travel
    );
    for p in &state.players {
        let t = p.travel;
        if t.seconds >= 30.0 {
            assert!(t.distance / t.seconds < 250.0, "{}: {t:?}", p.name);
        }
        // Followed time never passes the demo's length.
        assert!(t.seconds <= state.current_time.viewdemo_offset.as_secs_f32());
        // An enemy is followed only while the recorder could see them.
        if p.team != recorder.team {
            assert!(t.seconds < recorder.travel.seconds, "{}: {t:?}", p.name);
        }
    }
}

/// The recorder joined at 43.7 s of the server's clock and recorded from
/// about 303.5 s, so the replayed first round's own start isn't in the demo.
#[test]
fn rounds_start_no_earlier_than_the_recording() {
    let ends_at_zero = Analysis::try_from_bytes(&with_closing_frame_at_zero(fixture())).unwrap();
    assert_eq!(
        ends_at_zero.state.current_time.real_offset.as_secs(),
        0,
        "the closing frame is the last time read"
    );
    for state in [&analysis().state, &ends_at_zero.state] {
        check_round_spans(state);
    }
}

/// `bytes` with its last frame stamped 0 s, as repairs from before #2368 end.
fn with_closing_frame_at_zero(mut bytes: Vec<u8>) -> Vec<u8> {
    let i32_at = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let playback = i32_at(540) + 4 + 92;
    let closing = i32_at(playback + 84) + i32_at(playback + 88) - 9;
    assert_eq!(
        bytes[closing], 5,
        "the playback entry ends with a NextSection"
    );
    bytes[closing + 1..closing + 5].copy_from_slice(&0f32.to_le_bytes());
    bytes
}

fn check_round_spans(state: &AnalyzerState) {
    let began = state.recording_began();
    let spans: Vec<[f64; 2]> = state
        .rounds
        .iter()
        .filter_map(|round| match round {
            Round::Completed {
                start_time,
                end_time,
                ..
            } => {
                let (start, length) = clock_span(start_time, end_time, began);
                Some([start.as_secs_f64(), length.as_secs_f64()])
            }
            _ => None,
        })
        .collect();
    let expected = [[303.5, 295.5], [604.0, 8.2]];
    assert_eq!(spans.len(), expected.len(), "{spans:?}");
    for (span, expected) in spans.iter().flatten().zip(expected.iter().flatten()) {
        assert!((span - expected).abs() < 0.1, "{spans:?}");
    }
}
