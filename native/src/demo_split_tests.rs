use super::*;

fn ci_fixture() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ))
    .expect("test-fixtures/ci_fixture.dem")
}

#[test]
fn a_damaged_demo_split_points_at_the_repair() {
    let dir = std::env::temp_dir().join(format!("dodstudio-split-damaged-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let demo = dir.join("damaged.dem");
    let mut bytes = ci_fixture();
    let at = bytes.len() / 2;
    bytes[at..at + 300_000].fill(0xEE);
    std::fs::write(&demo, &bytes).unwrap();
    let err = demo_segments(&demo).unwrap_err();
    assert!(
        err.contains("damaged") && err.contains("Repair it first"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Damage inside one network frame's messages, its header intact: the
/// repair finds no hole in it, so Studio offers no Repair and leaves
/// Split on. The split's strict parse still stops at the damage; what it
/// says must not send the user to Repair.
#[test]
fn a_demo_damaged_inside_a_frame_split_does_not_point_at_the_repair() {
    let dir = std::env::temp_dir().join(format!(
        "dodstudio-split-frame-damaged-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let demo = dir.join("damaged.dem");
    let mut bytes = ci_fixture();
    let parsed = dem::open_demo_from_bytes(&bytes).unwrap();
    let spans: Vec<_> = parsed
        .directory
        .entries
        .iter()
        .flat_map(|e| &e.frames)
        .filter_map(|f| match &f.frame_data {
            FrameData::NetworkMessage(n) => n.1.source_span.clone(),
            _ => None,
        })
        .filter(|span| span.len() > 64)
        .collect();
    bytes[spans[spans.len() / 2].clone()].fill(0xEE);
    std::fs::write(&demo, &bytes).unwrap();
    assert_eq!(analysis::repair::find_first_hole(&bytes), None);
    let err = split_file_with_progress(&demo, Keep::AtLeast(60.0), &[], &mut |_| {})
        .expect_err("the strict parse stops at the damage");
    assert!(err.starts_with("could not read the demo"), "{err}");
    assert!(!err.contains("Repair"), "{err}");
    // The parser's reason, not its dump of every byte after the damage.
    assert!(err.chars().count() < 300, "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_quick_walk_gives_what_the_full_parse_gives() {
    let bytes = ci_fixture();
    let full = segments(&dem::open_demo_from_bytes(&bytes).unwrap());
    assert_eq!(quick_segments(&bytes), Some(full));
    // A file it can't walk gives no answer rather than a wrong one.
    assert_eq!(quick_segments(&bytes[..bytes.len() / 2]), None);
}

/// Every multi-map demo in `DOD_SPLIT_DEMOS` (a folder), or the PRE
/// install's `dod` folder: the quick walk must match the full parse.
#[test]
#[ignore = "needs real multi-map demos (DOD_SPLIT_DEMOS or the PRE install)"]
fn the_quick_walk_matches_the_full_parse_on_real_multi_map_demos() {
    let folder = std::env::var_os("DOD_SPLIT_DEMOS").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::path::PathBuf::from(
            r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
        )
    });
    let mut checked = 0;
    for entry in std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
    {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "dem") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        if quick_maps(&bytes, header_protocol(&bytes).unwrap_or(48)).len() < 2 {
            continue;
        }
        let Ok(demo) = dem::open_demo_from_bytes(&bytes) else {
            continue;
        };
        assert_eq!(
            quick_segments(&bytes),
            Some(segments(&demo)),
            "{}",
            path.display()
        );
        checked += 1;
    }
    assert!(checked > 0, "no multi-map demo in {}", folder.display());
    eprintln!("{checked} multi-map demos match");
}

/// HLAE's demo tools leave their watermark after the NUL of the header's
/// map name (#1541).
const HLAE_WATERMARK: &[u8] = b"anced Effects is great! I love Half-Life Advanced Effects!";

#[test]
fn the_header_map_ends_at_its_first_nul() {
    let mut field = b"dod_railroad\0".to_vec();
    field.extend(HLAE_WATERMARK);
    field.resize(260, 0);
    assert_eq!(header_map(&field), "dod_railroad");
    assert_eq!(header_map(&[0; 260]), "");
}

#[test]
fn a_demo_with_text_after_its_header_map_reads_the_map_alone() {
    let mut bytes = ci_fixture();
    let name_end = 16 + bytes[16..276].iter().position(|&b| b == 0).unwrap();
    bytes[name_end + 1..name_end + 1 + HLAE_WATERMARK.len()].copy_from_slice(HLAE_WATERMARK);
    let full = segments(&dem::open_demo_from_bytes(&bytes).unwrap());
    assert_eq!(full[0].map, "dod_anzio");
    assert_eq!(quick_segments(&bytes), Some(full));
}

#[test]
fn the_last_map_ends_with_the_last_playback_entry() {
    assert_eq!(last_playback_entry([0, 1].into_iter()), 1);
    assert_eq!(last_playback_entry([0, 1, 2].into_iter()), 1);
    assert_eq!(last_playback_entry([0, 1, 1].into_iter()), 2);
    // No playback entry at all: the last, as before.
    assert_eq!(last_playback_entry([0, 2].into_iter()), 1);
    assert_eq!(last_playback_entry(std::iter::empty()), 0);
}

/// `bytes` with the 9-byte type-2 entry HLAE's demo tools add after the
/// playback one (#1541): a demo-start frame, then a next-section frame
/// outside its length, both at time 0.
fn with_hlae_garbage_entry(mut bytes: Vec<u8>) -> Vec<u8> {
    let directory = i32::from_le_bytes(bytes[540..544].try_into().unwrap()) as usize;
    let old = bytes.split_off(directory);
    let count = i32::from_le_bytes(old[..4].try_into().unwrap());
    bytes.extend([2, 0, 0, 0, 0, 0, 0, 0, 0x4c]);
    bytes.extend([5, 0, 0, 0, 0, 1, 0, 0, 0]);
    let new_directory = bytes.len() as i32;
    bytes[540..544].copy_from_slice(&new_directory.to_le_bytes());
    bytes.extend((count + 1).to_le_bytes());
    bytes.extend(&old[4..4 + count as usize * 92]);
    let mut entry = old[4 + 92..4 + 2 * 92].to_vec();
    entry[..4].copy_from_slice(&2i32.to_le_bytes());
    entry[72..76].copy_from_slice(&255i32.to_le_bytes());
    entry[76..80].copy_from_slice(&0f32.to_le_bytes());
    entry[80..84].copy_from_slice(&2i32.to_le_bytes());
    entry[84..88].copy_from_slice(&(directory as i32).to_le_bytes());
    entry[88..92].copy_from_slice(&9i32.to_le_bytes());
    bytes.extend(entry);
    bytes
}

#[test]
fn a_garbage_entry_after_the_playback_does_not_end_the_map() {
    let bytes = ci_fixture();
    let plain = segments(&dem::open_demo_from_bytes(&bytes).unwrap());
    let hlae = with_hlae_garbage_entry(bytes);
    let full = segments(&dem::open_demo_from_bytes(&hlae).unwrap());
    assert_eq!(full, plain);
    assert!(full[0].seconds() > 60.0, "{full:?}");
    assert_eq!(quick_segments(&hlae), Some(full));
}

/// `bytes` with its playback entry's closing `NextSection` stamped 0 s, as
/// a repair made before #2368 closed a demo that was cut off before its end.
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

#[test]
fn a_closing_frame_at_0_s_does_not_end_the_last_map() {
    let bytes = ci_fixture();
    let plain = segments(&dem::open_demo_from_bytes(&bytes).unwrap());
    let old_repair = with_closing_frame_at_zero(bytes);
    let full = segments(&dem::open_demo_from_bytes(&old_repair).unwrap());
    let last = full.last().unwrap();
    assert!(last.seconds() > 60.0, "{full:?}");
    // The frame before the closing one, a moment earlier than the engine's.
    assert!(
        (0.0..0.1).contains(&(plain.last().unwrap().end_seconds - last.end_seconds)),
        "{plain:?} {full:?}"
    );
    assert_eq!(quick_segments(&old_repair), Some(full));
}

#[test]
fn a_map_ends_at_its_closing_frame_unless_that_is_stamped_earlier() {
    // The engine's: a moment after the last frame.
    assert_eq!(map_end(300.5, true, Some(300.25), 0.0), 300.5);
    // A repair's from before #2368, for a single map and for a later one.
    assert_eq!(map_end(0.0, true, Some(212.5), 0.0), 212.5);
    assert_eq!(map_end(0.0, true, Some(546.0), 390.0), 546.0);
    // A map that ends before the next one's signon, not on a closing frame.
    assert_eq!(map_end(100.0, false, Some(120.0), 0.0), 100.0);
    assert_eq!(map_end(0.0, true, None, 0.0), 0.0);
}

#[test]
fn a_right_closing_frame_is_kept_when_the_frame_before_is_stamped_far_ahead() {
    // A frame header the damage reached, stamped far ahead of the rest.
    assert_eq!(map_end(300.5, true, Some(50_000.0), 0.0), 300.5);
    assert_eq!(map_end(546.0, true, Some(50_000.0), 390.0), 546.0);
}

/// Where each frame of the entry whose frames start at `at` begins, up to
/// and including its closing `NextSection`, walked by the frames' headers
/// as [`quick_segments`] walks them.
fn frame_starts(bytes: &[u8], mut at: usize) -> Vec<usize> {
    let i32_at = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let mut starts = Vec::new();
    loop {
        starts.push(at);
        let kind = bytes[at];
        let body = at + 9;
        at = match kind {
            0 | 1 => body + 468 + i32_at(body + 464),
            2 | 5 => body,
            3 => body + 64,
            4 => body + 32,
            6 => body + 84,
            7 => body + 8,
            8 => body + 8 + i32_at(body + 4) + 16,
            9 => body + 4 + i32_at(body),
            _ => panic!("frame type {kind} at {at}"),
        };
        if kind == 5 {
            return starts;
        }
    }
}

/// `bytes` with the frame before its playback entry's closing
/// `NextSection` stamped `time`, the closing frame left as the engine wrote
/// it.
fn with_frame_before_closing_at(mut bytes: Vec<u8>, time: f32) -> Vec<u8> {
    let i32_at = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let playback = i32_at(540) + 4 + 92;
    let starts = frame_starts(&bytes, i32_at(playback + 84));
    let [.., before, closing] = starts[..] else {
        panic!("{} playback frames", starts.len());
    };
    assert_eq!(
        bytes[closing], 5,
        "the playback entry ends with a NextSection"
    );
    bytes[before + 1..before + 5].copy_from_slice(&time.to_le_bytes());
    bytes
}

/// A time bit-flip alone doesn't stop the walk, so such a demo isn't called
/// damaged and goes straight to Split: its right closing frame still ends
/// the last map.
#[test]
fn a_frame_before_the_closing_one_stamped_far_ahead_does_not_end_the_last_map() {
    let bytes = ci_fixture();
    let plain = segments(&dem::open_demo_from_bytes(&bytes).unwrap());
    let flipped = with_frame_before_closing_at(bytes, 50_000.0);
    let full = segments(&dem::open_demo_from_bytes(&flipped).unwrap());
    assert_eq!(
        full.last().unwrap().end_seconds,
        plain.last().unwrap().end_seconds,
        "{plain:?} {full:?}"
    );
    assert!(full.last().unwrap().end_seconds < 1000.0, "{full:?}");
    assert_eq!(quick_segments(&flipped), Some(full));
}

/// The directory's track times, summed, read from the file's bytes.
fn directory_seconds(bytes: &[u8]) -> Option<f32> {
    let i32_at = |at: usize| Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let directory = usize::try_from(i32_at(540)?).ok()?;
    let count = usize::try_from(i32_at(directory)?).ok()?;
    (0..count.min(1024))
        .map(|e| {
            let at = directory + 4 + e * 92 + 76;
            Some(f32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
        })
        .sum()
}

/// Every demo HLAE's demo tools rewrote (text after the header's map name,
/// every track time 0) in `DOD_HLAE_DEMOS` (a folder), or the PRE install's
/// `dod` folder, of which there must be one: its
/// map reads without the watermark, and its length comes from the frames
/// though the directory says 0 (#1541).
#[test]
#[ignore = "needs demos HLAE's demo tools rewrote (DOD_HLAE_DEMOS or the PRE install)"]
fn demos_hlae_rewrote_read_their_map_and_length() {
    let folder = std::env::var_os("DOD_HLAE_DEMOS").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::path::PathBuf::from(
            r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
        )
    });
    let mut checked = 0;
    for entry in std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
    {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "dem") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let Some(field) = bytes.get(16..276) else {
            continue;
        };
        let name_end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        // Both marks of the rewrite: text after the map name, and a
        // directory whose track times are all 0, so the frame-length path
        // is what gets tested (a demo with only the first has real times).
        if field[name_end..].iter().all(|&b| b == 0) || directory_seconds(&bytes) != Some(0.0) {
            continue;
        }
        let segs = quick_segments(&bytes).expect("the quick walk reads it");
        assert!(
            segs.iter().all(|s| !s.map.contains('\0')),
            "{}: {segs:?}",
            path.display()
        );
        let demo = dem::open_demo_from_bytes(&bytes).unwrap();
        assert_eq!(segments(&demo), segs, "{}", path.display());
        let info = analysis::DemoInfo::from(&demo);
        assert!(info.playback_time > 0.0, "{}", path.display());
        let last = segs.last().unwrap();
        assert!(
            (last.end_seconds - info.playback_time).abs() < 0.01,
            "{}: {segs:?}",
            path.display()
        );
        eprintln!(
            "{}: {} for {:.2} s",
            path.display(),
            segs[0].map,
            info.playback_time
        );
        checked += 1;
    }
    assert!(checked > 0, "no demo HLAE rewrote in {}", folder.display());
    eprintln!("{checked} demos HLAE rewrote read their map and length");
}

fn server_info_bytes(map: &str) -> Vec<u8> {
    let mut b = vec![SVC_SERVERINFO];
    b.extend_from_slice(&48i32.to_le_bytes());
    b.extend_from_slice(&3i32.to_le_bytes());
    b.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    b.extend_from_slice(&[0xaa; 16]);
    b.extend_from_slice(&[32, 4, 1]);
    b.extend_from_slice(b"dod\0My Server\0");
    b.extend_from_slice(format!("maps/{map}.bsp\0").as_bytes());
    b
}

#[test]
fn finds_each_signon_in_raw_bytes() {
    let mut bytes = vec![0u8; 100];
    bytes.extend(server_info_bytes("dod_anzio"));
    bytes.extend([11, 48, 0, 0, 0, 1, 2, 3]); // a stray match
    bytes.extend(vec![7u8; 500]);
    bytes.extend(server_info_bytes("dod_flash"));
    assert_eq!(quick_maps(&bytes, 48), vec!["dod_anzio", "dod_flash"]);
    assert!(quick_maps(&bytes, 47).is_empty());
}

#[test]
fn map_names_lose_the_folder_and_extension() {
    assert_eq!(map_stem("maps/dod_anzio.bsp"), "dod_anzio");
    assert_eq!(map_stem("dod_anzio"), "dod_anzio");
}

#[test]
fn every_piece_gets_its_place_in_the_name() {
    let seg = |i: usize, map: &str| MapSegment {
        index: i,
        map: map.into(),
        map_checksum: 0,
        start_seconds: 0.0,
        end_seconds: 0.0,
        frames: 0,
    };
    let two = [seg(0, "dod_anzio"), seg(1, "dod_flash")];
    assert_eq!(split_name("m", &two, &two[0]), "m_split1_anzio");
    assert_eq!(split_name("m", &two, &two[1]), "m_split2_flash");
    // A map without the dod_ prefix keeps its name.
    let other = [seg(0, "ktp_lobby")];
    assert_eq!(split_name("m", &other, &other[0]), "m_split1_ktp_lobby");
    assert_eq!(
        old_split_name_at("m", &["dod_anzio", "dod_flash"], 1),
        "m_dod_flash"
    );
    let same = [seg(0, "dod_anzio"), seg(1, "dod_anzio")];
    assert_eq!(split_name("m", &same, &same[1]), "m_split2_anzio");
    assert_eq!(
        old_split_name_at("m", &["dod_anzio", "dod_anzio"], 1),
        "m_dod_anzio_2"
    );
}

#[test]
fn a_split_keeps_the_maps_of_a_minute_or_more() {
    let seg = |i: usize, start: f32, end: f32| MapSegment {
        index: i,
        map: "dod_lennon2".into(),
        map_checksum: 0,
        start_seconds: start,
        end_seconds: end,
        frames: 0,
    };
    // wsod25_grp3_h1_dyelife: 21:28 of lennon2, then 14 s of the next half.
    assert_eq!(
        keep_at_least(&[seg(0, -2.0, 1288.0), seg(1, 1288.0, 1302.0)], 60.0),
        [0]
    );
    assert_eq!(
        keep_at_least(
            &[
                seg(0, 0.0, 1200.0),
                seg(1, 1200.0, 2400.0),
                seg(2, 2400.0, 2410.0)
            ],
            60.0
        ),
        [0, 1]
    );
    // All short: keep them all rather than write nothing.
    assert_eq!(
        keep_at_least(&[seg(0, 0.0, 20.0), seg(1, 20.0, 30.0)], 60.0),
        [0, 1]
    );
}

#[test]
fn the_header_protocol_is_read_without_parsing() {
    let mut h = b"HLDEMO\0\0".to_vec();
    h.extend(5i32.to_le_bytes());
    h.extend(48i32.to_le_bytes());
    assert_eq!(header_protocol(&h), Some(48));
    assert_eq!(header_protocol(b"nope"), None);
}

#[test]
fn a_cancelled_split_writes_nothing_and_says_so() {
    let dir = std::env::temp_dir().join(format!("demo_split_cancel_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let demo = dir.join("m.dem");
    std::fs::write(&demo, ci_fixture()).unwrap();
    let done =
        split_file_cancellable(&demo, Keep::These(&[0]), &[], &mut |_| {}, &|| true).unwrap();
    assert!(done.cancelled);
    assert!(done.written.is_empty());
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(left.len(), 1, "only the original");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The CI fixture recorded as a demo of two maps: its whole playback, then
/// its signon again, as a level change re-sends it, and the first `second`
/// seconds of its playback as the next map, on the clock after the first's.
/// With `closing_at_zero` the playback entry closes on a frame stamped 0 s,
/// as a repair of a cut-off demo wrote it before #2368; otherwise on the
/// last frame's clock, as the game closes one.
fn two_map_demo(second: f32, closing_at_zero: bool) -> Vec<u8> {
    let bytes = ci_fixture();
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    let is_body =
        |f: &Frame| !matches!(f.frame_data, FrameData::NextSection | FrameData::DemoStart);
    let signon: Vec<Frame> = demo.directory.entries[0]
        .frames
        .iter()
        .filter(|f| is_body(f))
        .cloned()
        .collect();
    let playback = &demo.directory.entries[1].frames;
    let mut frames: Vec<Frame> = playback
        .iter()
        .filter(|f| !matches!(f.frame_data, FrameData::NextSection))
        .cloned()
        .collect();
    let body: Vec<Frame> = playback.iter().filter(|f| is_body(f)).cloned().collect();
    let (t0, n0) = (body[0].time, body[0].frame);
    let (t_end, n_end) = frames.last().map(|f| (f.time, f.frame)).unwrap();
    frames.extend(signon.into_iter().map(|mut f| {
        f.time = t_end;
        f.frame = n_end;
        f
    }));
    frames.extend(
        body.into_iter()
            .filter(|f| f.time - t0 <= second)
            .map(|mut f| {
                f.time = t_end + (f.time - t0);
                f.frame = n_end + (f.frame - n0);
                f
            }),
    );
    let (t_last, n_last) = frames.last().map(|f| (f.time, f.frame)).unwrap();
    frames.push(if closing_at_zero {
        next_section(0.0, 0)
    } else {
        next_section(t_last, n_last)
    });
    let e = &mut demo.directory.entries[1];
    e.frame_count = frames.len() as i32;
    e.track_time = t_last;
    e.frames = frames;
    demo.write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .unwrap()
        .unwrap()
}

/// `bytes` as `two.dem` in a scratch folder of its own, for a split to
/// write next to: (the folder, the demo).
fn demo_in_own_folder(
    name: &str,
    bytes: &[u8],
) -> (crate::test_support::Scratch, std::path::PathBuf) {
    let dir = crate::test_support::Scratch::new(name);
    let demo = dir.path().join("two.dem");
    std::fs::write(&demo, bytes).unwrap();
    (dir, demo)
}

#[test]
fn a_two_map_demo_splits_into_both_maps() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_both", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&demo).unwrap();
    assert_eq!(segs.len(), 2, "{segs:?}");
    assert!(segs.iter().all(|s| s.seconds() >= 60.0), "{segs:?}");
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1]);
    assert!(done.left_out.is_empty(), "{:?}", done.left_out);
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 3, "the demo and a piece for each map");
}

/// A map a split leaves out as too short is named in what it returns, with
/// its length, so the message that ends the split can say so (#2368).
#[test]
fn a_split_names_the_map_it_left_out_as_too_short() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_short", &two_map_demo(10.0, false));
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    assert!(!done.cancelled);
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0]);
    let [left] = &done.left_out[..] else {
        panic!("{:?}", done.left_out);
    };
    assert_eq!(left.index, 1);
    assert_eq!(left.map, done.written[0].map, "the fixture's map again");
    assert!((9.0..=10.0).contains(&left.seconds), "{left:?}");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 2, "the demo and its first map's piece");
}

/// A cut-off demo of two maps, closed on a frame stamped 0 s as a repair
/// made it: its second map, minutes long, read as 0 s and only the first
/// was written. Both are (#2368).
#[test]
fn a_cut_off_two_map_demo_closed_at_0_s_splits_into_both_maps() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_cut", &two_map_demo(f32::MAX, true));
    let segs = demo_segments(&demo).unwrap();
    assert_eq!(segs.len(), 2, "{segs:?}");
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1], "{done:?}");
    assert!(done.left_out.is_empty(), "{:?}", done.left_out);
    // The piece closes on its own last frame, so it reads its real length.
    assert!(done.written[1].seconds > 60.0, "{:?}", done.written[1]);
    let pieces = std::fs::read_dir(dir.path()).unwrap().count() - 1;
    assert_eq!(pieces, 2);
}

/// A cut-off demo whose last map is only its signon, cut before its first
/// full snapshot (the recording stopped as the next map loaded), closed on
/// a frame stamped 0 s as a repair made it before #2368. That map has
/// nothing to cut out: it is left out and named, and the split goes on.
#[test]
fn a_cut_off_demo_whose_last_map_is_only_a_signon_still_splits() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_signon", &two_map_demo(-1.0, true));
    let segs = demo_segments(&demo).unwrap();
    assert_eq!(segs.len(), 2, "{segs:?}");
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0], "{done:?}");
    let left: Vec<usize> = done.left_out.iter().map(|l| l.index).collect();
    assert_eq!(left, [1], "{done:?}");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 2, "the demo and its first map's piece");
}

/// The first map's piece of `demo`, written by a split of that map alone,
/// as an older build's split left it: (its path, its bytes).
fn first_map_piece(demo: &std::path::Path) -> (std::path::PathBuf, Vec<u8>) {
    let done =
        split_file_cancellable(demo, Keep::These(&[0]), &[], &mut |_| {}, &|| false).unwrap();
    let path = std::path::PathBuf::from(&done.written[0].path);
    let bytes = std::fs::read(&path).unwrap();
    (path, bytes)
}

/// A demo an older build split into its first map only (a repaired copy
/// whose last map read 0 s, #2368): Split now writes only the map whose
/// piece is missing, and names the one already there, so the folder never
/// gets `name (2).dem`, a second copy of the first map.
#[test]
fn a_split_writes_only_the_maps_whose_piece_is_missing() {
    let (dir, demo) =
        demo_in_own_folder("split_two_maps_one_there", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&demo).unwrap();
    let first = dir
        .path()
        .join(format!("{}.dem", split_name("two", &segs, &segs[0])));
    let (piece, piece_bytes) = first_map_piece(&demo);
    assert_eq!(piece, first);
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [1], "{done:?}");
    let [there] = &done.already[..] else {
        panic!("{:?}", done.already);
    };
    assert_eq!(there.index, 0);
    assert_eq!(std::path::Path::new(&there.path), first);
    assert!(done.left_out.is_empty(), "{:?}", done.left_out);
    assert_eq!(
        std::fs::read(&first).unwrap(),
        piece_bytes,
        "left as it was"
    );
    let files: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(!files.iter().any(|f| f.contains("(2)")), "{files:?}");
}

/// A file under the first map's name that is only the first half of its
/// piece (a split that failed while writing it) isn't taken as the piece:
/// both maps are written (#2368).
#[test]
fn a_piece_that_does_not_read_as_its_map_is_written_again() {
    let (_dir, demo) =
        demo_in_own_folder("split_two_maps_half_there", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() / 2]).unwrap();
    let done = split_recycling(&demo, &delete);
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1], "{done:?}");
    assert!(done.already.is_empty(), "{:?}", done.already);
    // It took the cut-short file's name, so the next split finds it whole
    // rather than writing a `(2)`, then a `(3)`.
    let broken = CutShort {
        path: piece.to_string_lossy().to_string(),
        kept: None,
    };
    assert_eq!(done.cut_short, [broken]);
    assert_eq!(std::path::Path::new(&done.written[0].path), piece);
    assert_eq!(std::fs::read(&piece).unwrap(), bytes);
    let again = split_recycling(&demo, &never);
    let already: Vec<usize> = again.already.iter().map(|w| w.index).collect();
    assert_eq!(already, [0, 1], "{again:?}");
    assert!(again.written.is_empty() && again.cut_short.is_empty());
    assert_eq!(files_beside(&demo).len(), 3, "the demo and two pieces");
}

/// [`Keep::AtLeast`] a minute, with `recycle` for the Recycle Bin.
fn split_recycling(
    demo: &std::path::Path,
    recycle: &dyn Fn(&std::path::Path) -> Result<(), String>,
) -> SplitDone {
    split_file_recycling(
        demo,
        Keep::AtLeast(60.0),
        &[],
        &mut |_| {},
        &|| false,
        recycle,
    )
    .unwrap()
}

/// A Recycle Bin that takes the file.
fn delete(path: &std::path::Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| e.to_string())
}

/// A Recycle Bin nothing should be sent to.
fn never(path: &std::path::Path) -> Result<(), String> {
    panic!("sent to the Recycle Bin: {}", path.display())
}

/// The names in `demo`'s folder, itself included, in order.
fn files_beside(demo: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(demo.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

/// A cut-short file the Recycle Bin refuses stays, with why, and its map is
/// written beside it (#2368).
#[test]
fn a_cut_short_piece_the_recycle_bin_refuses_stays_and_says_why() {
    let (_dir, demo) = demo_in_own_folder("split_two_maps_no_bin", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() / 2]).unwrap();
    let done = split_recycling(&demo, &|_| Err("in use".to_string()));
    assert_eq!(done.cut_short[0].kept.as_deref(), Some("in use"));
    assert!(done.written[0].path.ends_with(" (2).dem"), "{done:?}");
    assert_eq!(
        std::fs::metadata(&piece).unwrap().len(),
        bytes.len() as u64 / 2
    );
}

/// A demo whose last map's piece an older build left cut short is not split,
/// so Split is offered; the split that writes it again settles it, also when
/// the Recycle Bin refuses the cut-short file (part of #2273).
#[test]
fn a_demo_whose_last_piece_is_cut_short_is_split_only_once_it_is_whole() {
    let (_dir, demo) = demo_in_own_folder("split_two_maps_status", &two_map_demo(f32::MAX, false));
    let maps: Vec<String> = demo_segments(&demo)
        .unwrap()
        .into_iter()
        .map(|s| s.map)
        .collect();
    let status = || crate::demo_split_status::split_status(&demo, &maps, 60.0).unwrap();
    let last = std::path::PathBuf::from(&split_recycling(&demo, &never).written[1].path);
    assert!(status().split);
    let bytes = std::fs::read(&last).unwrap();
    for len in [bytes.len() / 2, bytes.len() - 1] {
        std::fs::write(&last, &bytes[..len]).unwrap();
        let cut = status();
        assert!(!cut.split, "{len}: {cut:?}");
        assert_eq!(cut.files.len(), 1, "{len}: {cut:?}");
    }
    split_recycling(&demo, &|_| Err("in use".to_string()));
    let beside = status();
    assert!(beside.split, "{beside:?}");
    assert!(beside.files[1].ends_with(" (2).dem"), "{beside:?}");
    // And the split takes that piece as it is, rather than writing a `(3)`.
    let again = split_recycling(&demo, &never);
    let already: Vec<usize> = again.already.iter().map(|w| w.index).collect();
    assert_eq!(already, [0, 1], "{again:?}");
    assert!(again.already[1].path.ends_with(" (2).dem"), "{again:?}");
    assert!(again.written.is_empty(), "{again:?}");
}

/// A piece's last bytes are its last directory entry's length, which reading
/// its map doesn't need: one cut there is cut short all the same (#2368).
#[test]
fn a_piece_cut_in_its_last_bytes_is_written_again() {
    let (_dir, demo) =
        demo_in_own_folder("split_two_maps_last_byte", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() - 1]).unwrap();
    let done = split_recycling(&demo, &delete);
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1], "{done:?}");
    assert_eq!(done.cut_short.len(), 1);
}

/// A whole demo of something else under a piece's name isn't Studio's to
/// throw away: it stays, and the map is written beside it (#2368).
#[test]
fn another_whole_demo_under_a_pieces_name_is_left_alone() {
    let (_dir, demo) = demo_in_own_folder("split_two_maps_other", &two_map_demo(f32::MAX, false));
    let (piece, _) = first_map_piece(&demo);
    let other = std::fs::read(&demo).unwrap();
    std::fs::write(&piece, &other).unwrap();
    let done = split_recycling(&demo, &never);
    assert!(done.cut_short.is_empty(), "{:?}", done.cut_short);
    assert!(done.written[0].path.ends_with(" (2).dem"), "{done:?}");
    assert_eq!(std::fs::read(&piece).unwrap(), other);
}

/// A piece another program holds can't be read, which doesn't make it cut
/// short: it stays, and the map is written beside it (#2368).
#[cfg(windows)]
#[test]
fn a_piece_that_cannot_be_read_now_is_left_alone() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_dir, demo) = demo_in_own_folder("split_two_maps_held", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&piece)
        .unwrap();
    let done = split_recycling(&demo, &never);
    drop(held);
    assert!(done.cut_short.is_empty(), "{:?}", done.cut_short);
    assert!(done.written[0].path.ends_with(" (2).dem"), "{done:?}");
    assert_eq!(std::fs::read(&piece).unwrap(), bytes);
}

/// A `.part` file is what a split left when Studio ended while it wrote the
/// piece. The next split of that map writes over it, also when the piece
/// itself takes another name (#2368).
#[test]
fn a_part_file_an_unfinished_split_left_is_removed() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_old_part", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    let name = piece.file_stem().unwrap().to_string_lossy();
    let part = crate::demo_split_pieces::part_path(dir.path(), &name);
    std::fs::write(&part, &bytes[..100]).unwrap();
    let done =
        split_file_cancellable(&demo, Keep::These(&[0]), &[], &mut |_| {}, &|| false).unwrap();
    assert!(done.written[0].path.ends_with(" (2).dem"), "{done:?}");
    assert!(!part.exists());
}

/// Splits once named a piece `<demo>_<map>.dem`, a name a player's own
/// recording can have. One that is damaged is theirs to repair, not a piece
/// an old split left: it stays, and the piece takes today's name (#2368).
#[test]
fn a_damaged_demo_with_the_name_splits_used_before_is_left_alone() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_own", &two_map_demo(f32::MAX, false));
    let maps: Vec<String> = demo_segments(&demo)
        .unwrap()
        .into_iter()
        .map(|s| s.map)
        .collect();
    let maps: Vec<&str> = maps.iter().map(String::as_str).collect();
    let own = dir
        .path()
        .join(format!("{}.dem", old_split_name_at("two", &maps, 0)));
    std::fs::write(&own, b"HLDEMO, then a crash").unwrap();
    let done = split_recycling(&demo, &never);
    assert!(done.cut_short.is_empty(), "{:?}", done.cut_short);
    assert_eq!(done.written.len(), 2);
    assert!(!done.written.iter().any(|w| w.path.contains(" (2)")));
    assert_eq!(std::fs::read(&own).unwrap(), b"HLDEMO, then a crash");
    let again = split_recycling(&demo, &never);
    assert_eq!(again.already.len(), 2, "{again:?}");
}

/// The cut-short file goes only once the new piece is on the disk: a write
/// that fails (a full disk) leaves it where it was (#2368).
#[test]
fn a_cut_short_piece_stays_when_the_new_one_cannot_be_written() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_full", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() / 2]).unwrap();
    // A folder where the temporary file would go, so writing it fails.
    let name = piece.file_stem().unwrap().to_string_lossy();
    std::fs::create_dir(crate::demo_split_pieces::part_path(dir.path(), &name)).unwrap();
    let keep = Keep::AtLeast(60.0);
    split_file_recycling(&demo, keep, &[], &mut |_| {}, &|| false, &never).unwrap_err();
    assert!(piece.is_file());
}

/// Each piece is written under a temporary name and renamed into place, so
/// a split that fails after writing one leaves the pieces it wrote, each
/// whole, and no temporary file (#2368).
#[test]
fn a_split_that_fails_after_a_map_leaves_no_part_file() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_fails", &two_map_demo(f32::MAX, false));
    let err = split_file_cancellable(&demo, Keep::These(&[0, 99]), &[], &mut |_| {}, &|| false)
        .unwrap_err();
    assert!(!err.is_empty());
    let files: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        files.len(),
        2,
        "the demo and its first map's piece: {files:?}"
    );
    assert!(!files.iter().any(|f| f.ends_with(".part")), "{files:?}");
}

/// A piece whose write fails leaves nothing under the piece's name, so no
/// later split takes it as already there (#2368).
#[test]
fn a_piece_that_could_not_be_written_leaves_nothing_under_its_name() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_no_write", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&demo).unwrap();
    let first = dir
        .path()
        .join(format!("{}.dem", split_name("two", &segs, &segs[0])));
    // A folder where the temporary file would go, so writing it fails.
    let mut part = first.as_os_str().to_owned();
    part.push(".part");
    std::fs::create_dir(&part).unwrap();
    let err =
        split_file_cancellable(&demo, Keep::These(&[0]), &[], &mut |_| {}, &|| false).unwrap_err();
    assert!(err.contains(&first.display().to_string()), "{err}");
    assert!(!first.exists());
}

/// The Split Maps tab's ticked maps are written as asked, piece or not.
#[test]
fn ticked_maps_are_written_even_when_their_piece_is_there() {
    let (dir, demo) = demo_in_own_folder(
        "split_two_maps_ticked_there",
        &two_map_demo(f32::MAX, false),
    );
    let segs = demo_segments(&demo).unwrap();
    let first = dir
        .path()
        .join(format!("{}.dem", split_name("two", &segs, &segs[0])));
    std::fs::write(&first, b"an older split's piece").unwrap();
    let done =
        split_file_cancellable(&demo, Keep::These(&[0]), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0], "{done:?}");
    assert!(done.already.is_empty(), "{:?}", done.already);
}

/// A cut-off demo closed at 0 s whose last map is a real stub of a few
/// seconds: it is left out as too short, named with its real length, not
/// written as a piece of its own (#2368).
#[test]
fn a_cut_off_demo_leaves_out_a_short_last_map_with_its_real_length() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_cut_short", &two_map_demo(10.0, true));
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0], "{done:?}");
    let [left] = &done.left_out[..] else {
        panic!("{:?}", done.left_out);
    };
    assert_eq!(left.index, 1);
    assert!((9.0..=10.0).contains(&left.seconds), "{left:?}");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 2, "the demo and its first map's piece");
}

/// The Studio's same-highlight matching (`studio/src/same_highlight.js`'s
/// `splitPieceStems`) rebuilds these names; both sides read this table, so a
/// rename on either side fails a test (#1590).
#[test]
fn split_names_match_the_table_the_studio_matches_pieces_by() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("../../test-fixtures/split_piece_names.json")).unwrap();
    let cases = table.as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let text = |key: &str| case[key].as_str().unwrap().to_string();
        let stem = text("stem");
        let maps: Vec<String> = case["maps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m.as_str().unwrap().to_string())
            .collect();
        let maps: Vec<&str> = maps.iter().map(String::as_str).collect();
        let index = case["index"].as_u64().unwrap() as usize;
        assert_eq!(split_name_at(&stem, &maps, index), text("name"));
        assert_eq!(old_split_name_at(&stem, &maps, index), text("old_name"));
    }
}

/// `ci_fixture.dem` with its directory count zeroed and every frame whole
/// (#2148).
fn with_empty_directory(mut bytes: Vec<u8>) -> Vec<u8> {
    let directory = usize::try_from(dod::le::i32_at(&bytes, 540).unwrap()).unwrap();
    bytes[directory..directory + 4].copy_from_slice(&0i32.to_le_bytes());
    bytes
}

/// The error for the demo in `bytes`: where it breaks, and to repair it.
fn asks_for_repair(bytes: &[u8]) -> String {
    let hole = analysis::repair::find_first_hole(bytes).expect("a break to repair");
    crate::messages::repair::split_needs_repair(&analysis::integrity::clock(hole.after_secs))
}

/// A copy that stopped after Windows gave the file its full size (#2059): the
/// directory is among the zeros, but the recording itself breaks where they
/// start, so the split says where and points at the repair.
#[test]
fn the_maps_of_a_copy_that_stopped_at_full_size_ask_for_a_repair() {
    let mut bytes = ci_fixture();
    let stopped = bytes.len() * 2 / 3;
    bytes[stopped..].fill(0);
    assert!(quick_segments(&bytes).is_none());
    let dir = crate::test_support::Scratch::new("split_stopped_copy_maps");
    let demo = dir.path().join("stopped.dem");
    std::fs::write(&demo, &bytes).unwrap();
    let err = quick_demo_segments(&demo).unwrap_err();
    assert_eq!(err, asks_for_repair(&bytes));
    assert_eq!(demo_segments(&demo).unwrap_err(), err);
}

/// The quick walk and the full parse it falls back to both refuse a count of
/// 0, and the error points at the repair, which writes a new directory
/// (#1983).
#[test]
fn the_maps_of_a_demo_whose_directory_lists_nothing_are_an_error() {
    let bytes = with_empty_directory(ci_fixture());
    assert!(quick_segments(&bytes).is_none());
    let dir = crate::test_support::Scratch::new("split_empty_directory_maps");
    let demo = dir.path().join("empty.dem");
    std::fs::write(&demo, &bytes).unwrap();
    let err = quick_demo_segments(&demo).unwrap_err();
    assert_eq!(err, asks_for_repair(&bytes));
    assert_eq!(demo_segments(&demo).unwrap_err(), err);
}

/// Split now on such a demo fails with the reason and writes nothing, so the
/// queue keeps the demo rather than counting an empty split as done.
#[test]
fn splitting_a_demo_whose_directory_lists_nothing_fails_and_writes_nothing() {
    let dir = crate::test_support::Scratch::new("split_empty_directory_split");
    let demo = dir.path().join("empty.dem");
    let bytes = with_empty_directory(ci_fixture());
    std::fs::write(&demo, &bytes).unwrap();
    let err = split_file_with_progress(&demo, Keep::AtLeast(60.0), &[], &mut |_| {})
        .expect_err("nothing to split");
    assert_eq!(err, asks_for_repair(&bytes));
    let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "only the demo itself");
}
