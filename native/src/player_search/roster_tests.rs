use super::*;
use std::io::Cursor;

const STEAM_A: &str = "76561197972576010";
const STEAM_B: &str = "76561197960394859";

/// A demo header naming `map`, with the directory at `directory_offset`.
fn header(map: &str, directory_offset: i32) -> Vec<u8> {
    let mut h = vec![0u8; HEADER_BYTES];
    h[..8].copy_from_slice(b"HLDEMO\0\0");
    h[8..12].copy_from_slice(&5i32.to_le_bytes());
    h[12..16].copy_from_slice(&48i32.to_le_bytes());
    h[16..16 + map.len()].copy_from_slice(map.as_bytes());
    h[540..544].copy_from_slice(&directory_offset.to_le_bytes());
    h
}

/// A `svc_serverinfo` whose recording client is in `slot`.
fn server_info(slot: u8) -> Vec<u8> {
    server_info_on(slot, "dod_anzio")
}

/// A `svc_serverinfo` for `map` whose recording client is in `slot`.
fn server_info_on(slot: u8, map: &str) -> Vec<u8> {
    let mut m = vec![SVC_SERVER_INFO];
    m.extend_from_slice(&48i32.to_le_bytes());
    m.extend_from_slice(&1i32.to_le_bytes());
    m.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    m.extend_from_slice(&[0; 16]);
    m.extend_from_slice(&[32, slot, 1]);
    m.extend_from_slice(format!("dod\0server\0maps/{map}.bsp\0\0\0").as_bytes());
    m
}

/// A `svc_updateuserinfo` for `slot` carrying `info`.
fn user_info(slot: u8, user_id: i32, info: &str) -> Vec<u8> {
    let mut m = vec![SVC_UPDATE_USER_INFO, slot];
    m.extend_from_slice(&user_id.to_le_bytes());
    m.extend_from_slice(info.as_bytes());
    m.push(0);
    m.extend_from_slice(&[0xab; 16]);
    m
}

fn player(name: &str, sid: &str) -> String {
    format!("\\model\\gordon\\name\\{name}\\*sid\\{sid}")
}

/// A demo of `messages` after `padding` filler bytes, with a directory of
/// one LOADING and one playback entry of `seconds` when given.
fn demo(messages: &[Vec<u8>], padding: usize, seconds: Option<f32>) -> Vec<u8> {
    let mut body = vec![0x01u8; padding];
    for m in messages {
        body.extend_from_slice(m);
        body.extend_from_slice(&[0x01; 7]);
    }
    let directory = (HEADER_BYTES + body.len()) as i32;
    let mut bytes = header("dod_anzio", if seconds.is_some() { directory } else { 0 });
    bytes.extend_from_slice(&body);
    if let Some(seconds) = seconds {
        bytes.extend_from_slice(&2i32.to_le_bytes());
        for (kind, time) in [(LOADING_ENTRY, 99.0f32), (1, seconds)] {
            let mut entry = vec![0u8; DIRECTORY_ENTRY_BYTES];
            entry[..4].copy_from_slice(&kind.to_le_bytes());
            entry[ENTRY_TRACK_TIME_AT..ENTRY_TRACK_TIME_AT + 4]
                .copy_from_slice(&time.to_le_bytes());
            bytes.extend_from_slice(&entry);
        }
    }
    bytes
}

fn read(bytes: &[u8], chunk: usize) -> Roster {
    scan(&mut Cursor::new(bytes), chunk, &AtomicBool::new(false)).unwrap()
}

#[test]
fn the_player_in_the_recording_slot_is_the_pov_recorder() {
    let bytes = demo(
        &[
            server_info(3),
            user_info(1, 10, &player("other", STEAM_B)),
            user_info(3, 11, &player("m00cat", STEAM_A)),
        ],
        100,
        Some(300.5),
    );

    let roster = read(&bytes, CHUNK_BYTES);

    assert_eq!(roster.demo_type, DemoType::Pov);
    assert_eq!(roster.map, "dod_anzio");
    assert_eq!(roster.length_secs, Some(300.5));
    assert_eq!(
        roster.recorder().unwrap().steam_id.as_deref(),
        Some(STEAM_A)
    );
    assert_eq!(roster.players.len(), 2);
    assert!(!roster.players[0].recorder);
}

#[test]
fn an_hltv_userinfo_in_the_recording_slot_makes_an_hltv_demo_with_no_recorder() {
    let bytes = demo(
        &[
            server_info(0),
            user_info(
                0,
                1,
                "\\name\\Philly HLTV\\*hltv\\1\\*sid\\90071996842377216",
            ),
            user_info(4, 12, &player("m00cat", STEAM_A)),
        ],
        0,
        None,
    );

    let roster = read(&bytes, CHUNK_BYTES);

    assert_eq!(roster.demo_type, DemoType::Hltv);
    assert_eq!(roster.hltv_name.as_deref(), Some("Philly HLTV"));
    assert_eq!(roster.players.len(), 1, "the proxy is not a player");
    assert!(roster.recorder().is_none());
    assert_eq!(roster.length_secs, None, "no directory");
}

#[test]
fn an_hltv_demo_names_the_proxy_in_the_recording_slot() {
    let bytes = demo(
        &[
            server_info(4),
            user_info(1, 1, "\\name\\League HLTV\\*hltv\\1"),
            user_info(4, 2, "\\name\\Broadcast HLTV\\*hltv\\1"),
        ],
        0,
        None,
    );

    let roster = read(&bytes, CHUNK_BYTES);

    assert_eq!(roster.demo_type, DemoType::Hltv);
    assert_eq!(roster.hltv_name.as_deref(), Some("Broadcast HLTV"));
}

#[test]
fn an_hltv_proxy_on_the_server_of_a_pov_demo_leaves_it_pov() {
    let bytes = demo(
        &[
            server_info(5),
            user_info(0, 1, "\\name\\Server HLTV\\*hltv\\1"),
            user_info(5, 12, &player("m00cat", STEAM_A)),
        ],
        0,
        None,
    );

    let roster = read(&bytes, CHUNK_BYTES);

    assert_eq!(roster.demo_type, DemoType::Pov);
    assert_eq!(roster.hltv_name, None);
    assert!(roster.recorder().is_some());
}

#[test]
fn stray_bytes_that_pass_for_a_server_info_but_name_no_map_do_not_move_the_slot() {
    // solifotw-monday1.dem: bytes 17 MB into a POV demo read as a server
    // info for slot 0 (game folder ","), where the HLTV proxy sits.
    let mut stray = server_info(0);
    let strings = stray.len() - b"dod\0server\0maps/dod_anzio.bsp\0\0\0".len();
    stray.truncate(strings);
    stray.extend_from_slice(b",\0\xa6\x12\0T8\0");
    let bytes = demo(
        &[
            server_info(5),
            user_info(5, 12, &player("m00cat", STEAM_A)),
            stray,
            user_info(0, 1, "\\name\\Server HLTV\\*hltv\\1"),
        ],
        0,
        None,
    );

    let roster = read(&bytes, CHUNK_BYTES);

    assert_eq!(roster.demo_type, DemoType::Pov);
    assert_eq!(
        roster.recorder().unwrap().steam_id.as_deref(),
        Some(STEAM_A)
    );
}

#[test]
fn a_rename_adds_a_name_to_the_same_player() {
    let bytes = demo(
        &[
            server_info(2),
            user_info(4, 12, &player("old", STEAM_B)),
            user_info(4, 12, &player("new", STEAM_B)),
        ],
        0,
        None,
    );

    let roster = read(&bytes, CHUNK_BYTES);

    assert_eq!(roster.players.len(), 1);
    assert_eq!(roster.players[0].names, ["old", "new"]);
}

#[test]
fn a_message_cut_by_a_chunk_boundary_is_still_read() {
    let messages = [server_info(3), user_info(3, 11, &player("m00cat", STEAM_A))];
    let whole = read(&demo(&messages, 0, Some(10.0)), CHUNK_BYTES);
    // Every chunk size from tiny to past the message, so the cut falls at
    // each byte of both messages.
    for chunk in 1..400 {
        for padding in [0, 3, 17] {
            let roster = read(&demo(&messages, padding, Some(10.0)), chunk);
            assert_eq!(roster, whole, "chunk {chunk}, padding {padding}");
        }
    }
}

#[test]
fn bytes_that_only_look_like_a_userinfo_are_not_a_player() {
    let bytes = demo(
        &[
            server_info(1),
            // No leading backslash, an odd field count, no name, a control
            // byte, and a slot past 32.
            user_info(2, 1, "name\\x"),
            user_info(2, 1, "\\name\\x\\model"),
            user_info(2, 1, "\\model\\gordon"),
            user_info(2, 1, "\\name\\a\u{7}b"),
            user_info(40, 1, "\\name\\far"),
        ],
        0,
        None,
    );

    assert!(read(&bytes, CHUNK_BYTES).players.is_empty());
}

#[test]
fn a_player_without_a_steam_id_is_kept_by_name() {
    let bytes = demo(
        &[server_info(0), user_info(2, 7, "\\name\\Sgt. Bot\\*bot\\1")],
        0,
        None,
    );

    let roster = read(&bytes, CHUNK_BYTES);

    assert_eq!(roster.players.len(), 1);
    assert_eq!(roster.players[0].steam_id, None);
    assert_eq!(roster.players[0].names, ["Sgt. Bot"]);
}

#[test]
fn a_file_that_is_not_a_demo_is_refused() {
    let flag = AtomicBool::new(false);
    for bytes in [b"short".to_vec(), vec![b'x'; 2000]] {
        assert!(matches!(
            scan(&mut Cursor::new(bytes), CHUNK_BYTES, &flag),
            Err(RosterError::NotADemo)
        ));
    }
}

#[test]
fn a_cancelled_read_stops() {
    let bytes = demo(&[server_info(1)], 5000, None);
    let cancel = AtomicBool::new(true);
    assert!(matches!(
        scan(&mut Cursor::new(bytes), 64, &cancel),
        Err(RosterError::Cancelled)
    ));
}

/// The real recording agrees with the full analysis: type, recorder and
/// every player, by SteamID where there is one and by name for the bots.
#[test]
fn the_ci_fixtures_roster_matches_its_analysis() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    );
    let roster = read_roster(Path::new(path), &AtomicBool::new(false)).unwrap();
    let bytes = std::fs::read(path).unwrap();
    let analysis = analysis::Analysis::try_from_bytes(&bytes).unwrap();
    let analysed = analysis::cache::players_in(&analysis);

    assert_eq!(roster.demo_type, DemoType::Pov);
    assert_eq!(analysed.demo_type, "POV");
    assert_eq!(roster.map, analysis.demo_info.map_name);
    assert_eq!(roster.maps, analysis.state.signon_maps);
    let length = roster.length_secs.unwrap();
    assert!((length - analysis.demo_info.playback_time).abs() < 0.01);
    let recorder = analysed.players.iter().find(|p| p.recorder).unwrap();
    assert_eq!(roster.recorder().unwrap().steam_id, recorder.steam_id);
    for p in &analysed.players {
        assert!(
            roster
                .players
                .iter()
                .any(|r| r.names.contains(&p.name) && r.steam_id == p.steam_id),
            "{} is missing",
            p.name
        );
    }
}

/// A multi-map demo lists every map it signs on to, in order, as
/// `demo_split::quick_maps` does (#2076).
#[test]
fn every_map_a_demo_signs_on_to_is_listed_in_order() {
    let bytes = demo(
        &[
            server_info_on(3, "dod_anzio"),
            user_info(3, 11, &player("m00cat", STEAM_A)),
            server_info_on(3, "dod_flash"),
        ],
        0,
        Some(10.0),
    );
    let roster = read(&bytes, 7);
    assert_eq!(roster.maps, ["dod_anzio", "dod_flash"]);
    assert_eq!(roster.maps, crate::demo_split::quick_maps(&bytes, 48));
}

/// The roster's map list is the analysis' `signon_maps` for every multi-map
/// demo in the library (`DOD_ANALYSIS_DEMOS`, else the PRE install's `dod\`
/// folder), which the queue's Split Maps check compares it with (#2076).
#[test]
#[ignore = "reads a demo library: DOD_ANALYSIS_DEMOS or the PRE install's dod folder"]
fn the_rosters_maps_match_the_analysis_in_a_demo_library() {
    let dir = std::env::var_os("DOD_ANALYSIS_DEMOS").map_or_else(
        || {
            Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod")
                .to_path_buf()
        },
        Into::into,
    );
    let (mut demos, mut multi, mut recorders) = (0, 0, std::collections::HashSet::new());
    for entry in std::fs::read_dir(&dir).expect("the demo library is there") {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("dem"))
        {
            continue;
        }
        let Ok(roster) = read_roster(&path, &AtomicBool::new(false)) else {
            continue;
        };
        let Ok(analysis) = analysis::Analysis::try_from_bytes(&std::fs::read(&path).unwrap())
        else {
            continue;
        };
        // A damaged demo is analysed only up to its first gap, so the analysis
        // can list fewer maps than the file signs on to; Split Maps reads the
        // bytes, as the roster does.
        if analysis.demo_info.damage.is_none() {
            assert_eq!(
                roster.maps,
                analysis.state.signon_maps,
                "{}",
                path.display()
            );
        }
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(
            roster.maps,
            crate::demo_split::quick_maps(&bytes, 48),
            "{}",
            path.display()
        );
        demos += 1;
        if roster.maps.len() > 1 {
            multi += 1;
        }
        if let Some(id) = roster.recorder().and_then(|r| r.steam_id.clone()) {
            recorders.insert(id);
        }
    }
    println!(
        "{demos} demos, {multi} multi-map, {} recorders",
        recorders.len()
    );
    assert!(multi > 0, "no multi-map demo in {}", dir.display());
}

/// The fixture, whose reads fail with an I/O error (not the file's end)
/// from the recording key walk's seek back to the frames until the next
/// seek elsewhere: a drive gone mid-read.
struct KeyWalkFails {
    inner: Cursor<Vec<u8>>,
    failing: bool,
}

impl Read for KeyWalkFails {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.failing {
            return Err(std::io::Error::other("the drive went away"));
        }
        self.inner.read(buf)
    }
}

impl Seek for KeyWalkFails {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.failing = to == SeekFrom::Start(HEADER_BYTES as u64);
        self.inner.seek(to)
    }
}

#[test]
fn a_key_walk_that_fails_leaves_the_key_to_be_read_again() {
    let fixture = crate::test_support::ci_fixture();
    let mut failing = KeyWalkFails {
        inner: Cursor::new(fixture.clone()),
        failing: false,
    };
    let roster = scan(&mut failing, CHUNK_BYTES, &AtomicBool::new(false)).unwrap();
    assert!(!roster.recording_read, "tried again next search");
    assert_eq!(roster.recording, None);
    assert!(!roster.players.is_empty(), "the rest of the roster is kept");

    // The file ending before the key's end instead: read, for good, no key.
    let cut = &fixture[..30_000];
    let roster = scan(&mut Cursor::new(cut), CHUNK_BYTES, &AtomicBool::new(false)).unwrap();
    assert!(roster.recording_read);
    assert_eq!(roster.recording, None);
}
