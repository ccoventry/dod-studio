use super::*;
use crate::stair_smoothing::Player;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../test-fixtures/ci_fixture.dem"
);

fn fixture() -> std::fs::File {
    std::fs::File::open(FIXTURE).unwrap()
}

/// The ground crouches the reader lists for entity 1 over these
/// snapshots: (`svc_time`, origin z, small hull), one packet each.
fn downs_of(snapshots: &[(f32, f32, bool)]) -> Vec<f32> {
    let mut reader = Reader::new();
    for &(time, z, small_hull) in snapshots {
        reader.svc = Some(time);
        let slot = &mut reader.slots[0];
        slot.present = true;
        slot.z = z;
        slot.small_hull = small_hull;
        reader.snapshot();
    }
    reader.downs.swap_remove(0)
}

#[test]
fn the_reader_lists_a_ground_crouch() {
    let ground = [
        (1.0, 100.0, false),
        (1.033, 100.0, false),
        (1.066, 82.0, true),
        (1.1, 82.0, true),
    ];
    assert_eq!(downs_of(&ground), vec![1.066]);
}

#[test]
fn the_reader_lists_no_crouch_in_the_air() {
    // Rising in a jump, the hull flips with no step.
    let air = [
        (1.0, 100.0, false),
        (1.033, 110.0, false),
        (1.066, 119.0, true),
    ];
    assert!(downs_of(&air).is_empty());
}

#[test]
fn the_reader_lists_no_crouch_for_a_duck_tap() {
    // `wsod25_ply2_m1_h1_hltv`, icyHOT seanality at 26:42:68 (#1900):
    // the tap's pop, then the duck in the air one snapshot later. Listed,
    // it eased the in-eye camera down while he still stood. The times are
    // the demo file's; the bar's clock (`svc_time`) is 30.01 s later, and
    // only the differences matter here.
    let duck_tap = [
        (1572.6096, -411.97, false),
        (1572.6411, -411.97, false),
        (1572.6721, -394.31, false),
        (1572.7045, -395.44, true),
        (1572.7382, -398.03, true),
    ];
    assert!(downs_of(&duck_tap).is_empty());
}

#[test]
fn the_next_crouch_is_looked_up_inside_the_window() {
    let mut t = Timeline {
        crouch_downs: vec![Vec::new(); PLAYERS],
        ..Default::default()
    };
    t.crouch_downs[2] = vec![10.0, 20.0, 30.0];
    assert_eq!(t.next_crouch_down(3, 9.0, 10.5), Some(10.0));
    assert_eq!(t.next_crouch_down(3, 10.0, 10.5), None);
    assert_eq!(t.next_crouch_down(3, 15.0, 25.0), Some(20.0));
    assert_eq!(t.next_crouch_down(4, 9.0, 10.5), None);
    assert_eq!(t.next_crouch_down(0, 9.0, 10.5), None);
    assert_eq!(t.next_crouch_down(99, 9.0, 10.5), None);
}

#[test]
fn the_next_pitch_resume_is_looked_up_inside_the_window() {
    let mut t = Timeline {
        pitch_resumes: vec![Vec::new(); PLAYERS],
        ..Default::default()
    };
    t.pitch_resumes[2] = vec![(10.0, 357.0), (20.0, 2.5)];
    assert_eq!(t.next_pitch_resume(3, 9.0, 12.0), Some((10.0, 357.0)));
    assert_eq!(t.next_pitch_resume(3, 10.0, 12.0), None);
    assert_eq!(t.next_pitch_resume(3, 11.0, 25.0), Some((20.0, 2.5)));
    assert_eq!(t.next_pitch_resume(4, 9.0, 12.0), None);
    assert_eq!(t.next_pitch_resume(0, 9.0, 12.0), None);
}

/// One snapshot of a slot: in the small hull or not, at what pitch,
/// a unit further across the ground than the last.
fn note(slot: &mut Slot, time: f32, small_hull: bool, pitch: f32) -> Option<(f32, f32)> {
    slot.across[0] += 1.0;
    slot.small_hull = small_hull;
    slot.pitch = pitch;
    slot.note_pitch(time)
}

#[test]
fn a_run_sent_at_pitch_0_ends_when_he_stops_moving() {
    let mut slot = Slot::default();
    assert_eq!(note(&mut slot, 1.0, true, 357.0), None);
    assert_eq!(note(&mut slot, 1.1, true, 0.0), None);
    // Lying still at 0 is a level look: the run ends there, at 0.
    slot.small_hull = true;
    slot.pitch = 0.0;
    assert_eq!(slot.note_pitch(1.2), Some((1.2, 0.0)));
    // Still at 0 is no run of its own.
    assert_eq!(slot.note_pitch(1.3), None);
    assert_eq!(note(&mut slot, 1.4, true, 2.0), None);
}

#[test]
fn a_run_sent_at_pitch_0_in_the_small_hull_ends_with_his_pitch() {
    let mut slot = Slot::default();
    assert_eq!(note(&mut slot, 1.0, true, 357.0), None);
    assert_eq!(note(&mut slot, 1.1, true, 0.0), None);
    assert_eq!(note(&mut slot, 1.2, true, 0.0), None);
    assert_eq!(note(&mut slot, 1.3, true, 2.5), Some((1.3, 2.5)));
    // Standing at a level pitch is no run: nothing to end.
    assert_eq!(note(&mut slot, 1.4, false, 0.0), None);
    assert_eq!(note(&mut slot, 1.5, false, 1.0), None);
    // Leaving the small hull ends one, at the pitch he stands up with.
    assert_eq!(note(&mut slot, 1.6, true, 0.0), None);
    assert_eq!(note(&mut slot, 1.7, false, 0.0), Some((1.7, 0.0)));
}

#[test]
fn the_summary_counts_crouched_and_prone_ends_alike() {
    let mut t = Timeline {
        pitch_resumes: vec![Vec::new(); PLAYERS],
        ..Default::default()
    };
    // One crouched player whose pitch crossed exactly level, one prone
    // player's crawl: the file can't tell them apart.
    t.pitch_resumes[0] = vec![(10.0, 1.5)];
    t.pitch_resumes[1] = vec![(12.0, 357.0)];
    let summary = t.summary();
    assert!(
        summary.contains("2 small-hull pitch-0 run ends"),
        "{summary}"
    );
    t.pitch_resumes[1].clear();
    let summary = t.summary();
    assert!(
        summary.contains("1 small-hull pitch-0 run end and"),
        "{summary}"
    );
}

#[test]
fn body_changes_are_looked_up_inside_the_window() {
    let mut t = Timeline {
        body_changes: vec![Vec::new(); PLAYERS],
        ..Default::default()
    };
    t.body_changes[0] = vec![(1.0, 5), (1.05, 6), (1.2, 7)];
    assert_eq!(t.body_changes(1, 0.99, 1.1), &[(1.0, 5), (1.05, 6)]);
    assert_eq!(t.body_changes(1, 1.0, 1.1), &[(1.05, 6)]);
    assert!(t.body_changes(1, 1.2, 9.0).is_empty());
    assert!(t.body_changes(2, 0.0, 9.0).is_empty());
    assert!(t.body_changes(0, 0.0, 9.0).is_empty());
}

#[test]
fn the_fixture_reads_as_its_recorders_own_demo() {
    // A POV recording; its `svc_serverinfo` puts the recorder in slot 2.
    let t = read(fixture(), &|| false).unwrap();
    assert_eq!(t.recording, Some(Recording::Pov { recorder: 3 }));
}

#[test]
fn a_spectator_only_message_makes_it_a_spectators_recording() {
    let director = |command: u8| {
        EngineMessage::SvcDirector(dem::types::SvcDirector {
            length: 1,
            command,
            message: Vec::new(),
        })
    };
    // Studio's own bookmark and console command in a copy don't count.
    let mut reader = Reader::new();
    assert!(reader.message(&director(DRC_CMD_MESSAGE)));
    assert!(reader.message(&director(DRC_CMD_STUFFTEXT)));
    assert!(!reader.spectator_message);
    // A camera command does, and so does `svc_hltv`.
    assert!(reader.message(&director(0x04)));
    assert!(reader.spectator_message);
    let mut reader = Reader::new();
    assert!(reader.message(&EngineMessage::SvcHltv(dem::types::SvcHltv { mode: 1 })));
    assert!(reader.spectator_message);
}

#[test]
fn the_first_server_info_names_the_recorder() {
    let info = |player_index: u8| {
        EngineMessage::SvcServerInfo(dem::types::SvcServerInfo {
            protocol: 48,
            spawn_count: 1,
            map_checksum: 0,
            client_dll_hash: dem::types::ByteString(Vec::new()),
            max_players: 13,
            player_index,
            is_deathmatch: 0,
            game_dir: Vec::new(),
            hostname: Vec::new(),
            map_file_name: Vec::new(),
            map_cycle: Vec::new(),
            unknown: 0,
            legacy_trailer: None,
        })
    };
    let mut reader = Reader::new();
    assert!(reader.message(&info(2)));
    assert!(reader.message(&info(5)));
    assert_eq!(reader.server_slot, Some((2, 13)));
}

#[test]
fn who_made_a_recording_comes_from_its_server_info() {
    assert_eq!(
        recording(Some((2, 13)), false),
        Some(Recording::Pov { recorder: 3 })
    );
    assert_eq!(recording(Some((0, 13)), true), Some(Recording::Spectator));
    // No server info read, or a slot that can't be a player's.
    assert_eq!(recording(None, false), None);
    assert_eq!(recording(None, true), None);
    assert_eq!(recording(Some((13, 13)), false), None);
    assert_eq!(recording(Some((40, 64)), false), None);
}

#[test]
fn a_real_demo_gives_a_timeline() {
    let t = read(fixture(), &|| false).unwrap();
    assert!(t.frames > 1000, "{}", t.summary());
    assert!(t.span.1 - t.span.0 > 200.0, "{}", t.summary());
    for v in &t.crouch_downs {
        assert!(v.windows(2).all(|w| w[0] < w[1]));
    }
    assert!(
        t.body_changes.iter().any(|v| v.len() > 50),
        "{}",
        t.summary()
    );
    for v in &t.body_changes {
        assert!(v.windows(2).all(|w| w[0].0 < w[1].0));
    }
}

/// Every network frame's recorded view in the fixture, per directory
/// entry, in file order: a walk of its own, so a slip in the reader
/// shows against it.
fn recorded_views_by_entry() -> Vec<Vec<Sample>> {
    let mut file = fixture();
    let directory = crate::demo_file::read_directory(&mut file).unwrap();
    let mut frames = Frames::new(file);
    let aux = Aux::new2();
    let mut entries = Vec::new();
    for (offset, _) in crate::demo_file::segments(&directory) {
        frames.seek(offset).unwrap();
        let mut views = Vec::new();
        while let Some(frame) = frames.next_frame(&aux) {
            match frame.frame_data {
                FrameData::NextSection => break,
                FrameData::NetworkMessage(message) => {
                    views.push(recorded_view(&message.1.info.refparams));
                }
                _ => {}
            }
        }
        entries.push(views);
    }
    entries
}

/// The fixture as the reader keeps it: its timeline and the recorded
/// frames as (time, body, offset drawn), in file order.
fn kept_frames() -> (Timeline, Vec<(f32, [f32; 3], f32)>) {
    let t = read(fixture(), &|| false).unwrap();
    let kept = t.recorder.drawn().collect();
    (t, kept)
}

#[test]
fn the_reader_keeps_every_recorded_view_in_file_order() {
    let (t, kept) = kept_frames();
    let entries = recorded_views_by_entry();
    // Every network frame from the recorder's first living one, the ones
    // with no parsed messages too, in file order.
    let views: Vec<&Sample> = entries
        .iter()
        .flatten()
        .skip_while(|v| !v.own_eye)
        .collect();
    assert_eq!(kept.len(), views.len(), "{}", t.summary());
    for ((time, body, _), view) in kept.iter().zip(&views) {
        assert_eq!((*time, *body), (view.time, view.body));
    }
    assert!(t.recorder.bytes() > 0);
}

#[test]
fn the_readers_first_living_view_draws_its_own_recorded_eye() {
    let (_, kept) = kept_frames();
    let entries = recorded_views_by_entry();
    // Each entry's first living view is drawn at its own recorded eye
    // (the fixture's LOADING entry has none, so only the playback one's
    // is checked here; `a_second_entry_starts_from_its_own_recorded_eye`
    // checks one after another).
    let (mut index, mut started, mut entry_starts) = (0, false, 0);
    for entry in &entries {
        let mut first = true;
        for view in entry {
            started |= view.own_eye;
            if !started {
                continue;
            }
            if first && view.own_eye {
                let own = crate::stair_smoothing::read(view).oldz - view.body[2];
                assert_eq!(kept[index].2, own, "entry {entry_starts} at {}", view.time);
                first = false;
                entry_starts += 1;
            }
            index += 1;
        }
    }
    assert_eq!(entry_starts, 1);
}

#[test]
fn a_stair_frame_of_the_fixture_is_found_and_blended() {
    let (t, kept) = kept_frames();
    // Looked up at its own time, body and eye, a frame inside a stair glide
    // gives its own offset; half way from the frame before, the blend.
    let (i, (time, body, stair)) = kept
        .iter()
        .enumerate()
        .skip(1)
        .find(|(i, (_, body, stair))| *stair < -1.0 && (body[2] - kept[i - 1].1[2]).abs() > 1.0)
        .expect("a stair step in the fixture");
    let eyes: Vec<[f32; 3]> = recorded_views_by_entry()
        .iter()
        .flatten()
        .skip_while(|v| !v.own_eye)
        .map(|v| v.eye)
        .collect();
    let at = |body, eye| {
        let found = t.recorder.at(*time, body, eye, Player::Viewdemo);
        let found = found.expect("on the recorded path");
        assert!(found.by_eye, "the eye read with the body");
        found.stair
    };
    let found = at(*body, eyes[i]);
    assert!((found - stair).abs() < 1e-3, "{found} {stair}");
    let (_, before, before_stair) = kept[i - 1];
    let half = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|k| f32::midpoint(a[k], b[k]));
    let blended = at(half(before, *body), half(eyes[i - 1], eyes[i]));
    let want = f32::midpoint(before_stair, *stair);
    assert!((blended - want).abs() < 1e-3, "{blended} {want}");
}

#[test]
fn a_second_entry_starts_from_its_own_recorded_eye() {
    // The fixture's playback entry read twice over, as two entries: the
    // second's first living view must be read off its own recorded eye,
    // not carried on from where the first ended (#1764).
    let mut file = fixture();
    let directory = crate::demo_file::read_directory(&mut file).unwrap();
    let entries: Vec<u64> = crate::demo_file::segments(&directory)
        .map(|(offset, _)| offset)
        .collect();
    let mut frames = Frames::new(file);
    let mut reader = Reader::new();
    // The LOADING entry first: it holds what the parser needs for the
    // rest (and no living view).
    for offset in [entries[0], entries[1], entries[1]] {
        frames.seek(offset).unwrap();
        // The clock starting over would end the read: a new map.
        reader.svc = None;
        // The last entry ends where the file does: `Stopped`.
        assert!(!matches!(
            reader.segment(&mut frames, &|| false),
            Segment::Superseded
        ));
    }
    let views = recorded_views_by_entry().swap_remove(1);
    let first_living = views.iter().position(|v| v.own_eye).unwrap();
    let kept: Vec<f32> = reader.recorder.drawn().map(|(_, _, s)| s).collect();
    // The first pass from its first living view, the second all of it.
    assert_eq!(kept.len(), 2 * views.len() - first_living);
    let view = &views[first_living];
    let own = crate::stair_smoothing::read(view).oldz - view.body[2];
    assert_eq!(kept[views.len()], own);
    // Carried on, it would draw something else: the case is a real one.
    let mut carried = RecordedFrames::default();
    for v in views[first_living..].iter().chain(&views[..=first_living]) {
        carried.push(v);
    }
    let carried = carried.drawn().last().unwrap().2;
    assert!((carried - own).abs() > 1.0, "{carried} {own}");
}

#[test]
fn a_small_window_reads_the_same_timeline() {
    // The fixture is 10 MB: a 160 KB window refills it ~130 times, with
    // frames split across every refill.
    let whole = read(fixture(), &|| false).unwrap();
    let mut file = fixture();
    let sections = crate::demo_file::sections(&mut file).unwrap();
    let frames = Frames::with_window(file, 160 << 10, 80 << 10);
    let small = read_frames(&sections, frames, &|| false).unwrap();
    assert_eq!(small, whole);
}

#[test]
fn a_read_stops_once_superseded() {
    let asked = std::cell::Cell::new(0);
    let superseded = || {
        asked.set(asked.get() + 1);
        asked.get() > 100
    };
    assert_eq!(read(fixture(), &superseded), Err(ReadError::Superseded));
    assert_eq!(asked.get(), 101);
}

#[test]
fn a_file_that_isnt_a_demo_says_so() {
    let not_a_demo = std::io::Cursor::new(vec![0u8; 4096]);
    assert_eq!(read(not_a_demo, &|| false), Err(ReadError::NotADemo));
}

#[test]
fn a_demo_cut_off_before_its_directory_reads_up_to_the_cut() {
    let whole = read(fixture(), &|| false).unwrap();
    let all: Vec<_> = whole.recorder.drawn().collect();
    let mut file = std::fs::read(FIXTURE).unwrap();
    let cut = file.len() * 3 / 5;
    let mut filled_up = file.clone();
    filled_up[cut..].fill(0);
    file.truncate(cut);
    // Cut off afterwards, its header still names a directory past the end;
    // never finished, it names none.
    let mut never_finished = file.clone();
    never_finished[540..544].fill(0);
    for file in [file, never_finished] {
        let t = read(std::io::Cursor::new(file), &|| false).unwrap();
        assert_eq!(t.recording, whole.recording);
        assert!(
            t.frames > whole.frames / 3 && t.frames < whole.frames,
            "{}",
            t.summary()
        );
        // The recorder's frames are the whole demo's, up to the cut.
        let kept: Vec<_> = t.recorder.drawn().collect();
        assert!(
            kept.len() > all.len() / 3,
            "{} of {}",
            kept.len(),
            all.len()
        );
        assert!(kept[..] == all[..kept.len()]);
    }
    // A copy that stopped there, with zeros up to its whole size: at most the
    // frame the cut fell in on top, never the zeros.
    let plain = read(std::io::Cursor::new(&filled_up[..cut]), &|| false).unwrap();
    let t = read(std::io::Cursor::new(&filled_up), &|| false).unwrap();
    assert!(t.frames <= plain.frames + 1, "{}", t.summary());
    assert!(
        t.recorder.len() <= plain.recorder.len() + 1,
        "{}",
        t.summary()
    );
}

/// Some demos have two `NextSection` frames in a row between the loading part
/// and playback (#2273). Their directory points past both; without one they
/// are read straight on, as `viewdemo` does with `demo_directory_reset`.
#[test]
fn a_cut_off_demo_with_two_section_marks_in_a_row_reads_up_to_the_cut() {
    const MARK: usize = 9;
    let mut file = fixture();
    let directory = crate::demo_file::read_directory(&mut file).unwrap();
    let playback = crate::demo_file::segments(&directory).nth(1).unwrap().0 as usize;
    let mut one = std::fs::read(FIXTURE).unwrap();
    one.truncate(one.len() * 3 / 5);
    let mark = one[playback - MARK..playback].to_vec();
    assert_eq!(mark[0], 5, "a NextSection frame ends the loading part");
    let mut two = one.clone();
    two.splice(playback..playback, mark);
    let one = read(std::io::Cursor::new(one), &|| false).unwrap();
    let two = read(std::io::Cursor::new(two), &|| false).unwrap();
    assert!(one.frames > 100, "{}", one.summary());
    assert!(two == one, "{}, not {}", two.summary(), one.summary());
}

/// The fixture with its frames from `cut` on replaced by `tail`, and its
/// directory kept (moved to the new end), so the read gets past the
/// directory and into the damaged frames.
fn with_frames_cut(cut: usize, tail: &[u8]) -> Vec<u8> {
    const DIRECTORY_AT: usize = 540;
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ))
    .unwrap();
    let directory =
        u32::from_le_bytes(bytes[DIRECTORY_AT..DIRECTORY_AT + 4].try_into().unwrap()) as usize;
    let mut out = bytes[..cut.min(directory)].to_vec();
    out.extend_from_slice(tail);
    let moved = out.len() as u32;
    out.extend_from_slice(&bytes[directory..]);
    out[DIRECTORY_AT..DIRECTORY_AT + 4].copy_from_slice(&moved.to_le_bytes());
    out
}

/// xorshift64*, so a failing case reproduces.
fn rng(seed: u64) -> impl FnMut() -> u64 {
    let mut x = seed;
    move || {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
}

/// A damaged or cut-off demo must end the read, never panic: the hook's
/// release build aborts on a panic, and this runs inside hl.exe.
#[test]
fn a_truncated_or_damaged_demo_ends_the_read_without_panicking() {
    let mut next = rng(0x1154);
    let len = std::fs::metadata(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/ci_fixture.dem"
    ))
    .unwrap()
    .len() as usize;
    // Small counts so CI stays quick; 240 cases of the same kinds (seed
    // 0x1154_7777) passed when this was written.
    // Cut off at points through the file, the directory kept.
    for k in 1..=4 {
        let file = with_frames_cut(544 + len * k / 5, &[]);
        let _ = read(std::io::Cursor::new(file), &|| false);
    }
    // Garbage in place of the frames from a point on.
    for _ in 0..4 {
        let cut = 544 + (next() as usize % len);
        let garbage: Vec<u8> = (0..64 << 10).map(|_| next() as u8).collect();
        let file = with_frames_cut(cut, &garbage);
        let _ = read(std::io::Cursor::new(file), &|| false);
    }
    // A few bytes flipped in the frames, the rest as recorded.
    for _ in 0..6 {
        let mut file = with_frames_cut(usize::MAX, &[]);
        let frames_end = file.len() - 4 - 92 * 2;
        for _ in 0..8 {
            let at = 544 + next() as usize % (frames_end - 544);
            file[at] ^= (next() as u8) | 1;
        }
        let _ = read(std::io::Cursor::new(file), &|| false);
    }
    // An HLDEMO header over nothing but garbage.
    let mut garbage: Vec<u8> = (0..1 << 20).map(|_| next() as u8).collect();
    garbage[..8].copy_from_slice(b"HLDEMO\0\0");
    let _ = read(std::io::Cursor::new(garbage), &|| false);
}

/// The survey demo, when it's there: `DOD_LOOKAHEAD_DEMO` or the PRE
/// install's `wsod25_grp2_h1_hltv.dem`.
#[test]
#[ignore = "needs the survey HLTV demo: DOD_LOOKAHEAD_DEMO or the PRE install's wsod25_grp2_h1_hltv.dem"]
fn the_survey_hltv_demo_gives_its_crouches() {
    let path = std::env::var("DOD_LOOKAHEAD_DEMO").unwrap_or_else(|_| {
        r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod\wsod25_grp2_h1_hltv.dem".to_string()
    });
    let file = std::fs::File::open(&path).expect("no survey demo: set DOD_LOOKAHEAD_DEMO");
    let start = std::time::Instant::now();
    let t = read(file, &|| false).unwrap();
    eprintln!("{} in {:?}", t.summary(), start.elapsed());
    assert!(t.crouch_downs.iter().map(Vec::len).sum::<usize>() > 100);
    // dicE element's crawl ending at `svc_time` 500.42 ends in a snapshot
    // sending his real body pitch, 2.57: looking 7.7 degrees up (#1892).
    let resume = t
        .next_pitch_resume(3, 500.0, 502.0)
        .unwrap_or_else(|| panic!("no resume: {}", t.summary()));
    assert!((resume.0 - 500.42).abs() < 0.01, "{resume:?}");
    assert!((resume.1 - 2.57).abs() < 0.01, "{resume:?}");
    assert_eq!(t.recorder.len(), 0, "{}", t.summary());
    assert_eq!(t.recording, Some(Recording::Spectator));
}

/// Who made each demo of a pool, as this reader says (#1755's review,
/// step 15): every demo must get an answer. Prints one
/// `kind<TAB>file` line per demo, to set against the analyzer's
/// `is_hltv_demo` over the same pool (`analysis/examples/weapon_anim_probe`).
#[test]
#[ignore = "reads every demo of a local pool: DOD_ANALYSIS_DEMOS or the PRE install's dod folder"]
fn every_demo_of_the_pool_says_who_made_it() {
    let folder = std::env::var("DOD_ANALYSIS_DEMOS").unwrap_or_else(|_| {
        r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod".to_string()
    });
    let mut demos: Vec<_> = std::fs::read_dir(&folder)
        .expect("no demo pool: set DOD_ANALYSIS_DEMOS")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("dem"))
        })
        .collect();
    demos.sort();
    assert!(!demos.is_empty(), "no demos in {folder}");
    let (mut spectator, mut pov, mut not_demos, mut unknown) = (0, 0, 0, Vec::new());
    for path in &demos {
        let kind = match std::fs::File::open(path).map(|file| read(file, &|| false)) {
            Ok(Ok(t)) => match t.recording {
                Some(Recording::Spectator) => {
                    spectator += 1;
                    "spectator".to_string()
                }
                Some(Recording::Pov { recorder }) => {
                    pov += 1;
                    format!("pov {recorder}")
                }
                None => {
                    unknown.push(path.display().to_string());
                    "unknown".to_string()
                }
            },
            Ok(Err(_)) | Err(_) => {
                not_demos += 1;
                "not a demo".to_string()
            }
        };
        eprintln!("{kind}\t{}", path.display());
    }
    eprintln!(
        "{} files: {spectator} spectator, {pov} POV, {not_demos} not demos, {} not known",
        demos.len(),
        unknown.len()
    );
    assert!(unknown.is_empty(), "no answer for {unknown:?}");
}

/// A recorded view as the parser gives it: the recorder alive and on
/// the ground, his eye 7 under where it stands.
fn ref_params(spectator: i32, health: i32) -> dem::types::RefParams {
    dem::types::RefParams {
        view_origin: vec![1.0, 2.0, 100.0 + 22.0 - 7.0 + crate::pov_live_bob::NUDGE],
        view_angles: vec![0.0; 3],
        forward: vec![1.0, 0.0, 0.0],
        right: vec![0.0, -1.0, 0.0],
        up: vec![0.0, 0.0, 1.0],
        frame_time: 0.01,
        time: 12.5,
        intermission: 0,
        paused: 0,
        spectator,
        on_ground: 1,
        water_level: 0,
        sim_vel: vec![0.0; 3],
        sim_org: vec![1.0, 2.0, 100.0],
        view_height: vec![0.0, 0.0, 22.0],
        ideal_pitch: 0.0,
        cl_viewangles: vec![0.0; 3],
        health,
        crosshair_angle: vec![0.0; 3],
        view_size: 120.0,
        punch_angle: vec![0.0; 3],
        max_clients: 32,
        view_entity: 1,
        player_num: 0,
        max_entities: 900,
        demo_playback: 0,
        hardware: 1,
        smoothing: 0,
        ptr_cmd: 0,
        ptr_move_vars: 0,
        view_port: vec![0; 4],
        next_view: 0,
        only_client_draw: 0,
    }
}

#[test]
fn the_recorders_view_is_read_for_the_stair_smoothing() {
    let view = recorded_view(&ref_params(0, 100));
    assert_eq!(view.time, 12.5);
    assert_eq!(view.body, [1.0, 2.0, 100.0]);
    assert_eq!(view.eye, [1.0, 2.0, 115.0 + crate::pov_live_bob::NUDGE]);
    assert!((view.eye_below + 7.0).abs() < 1e-4, "{view:?}");
    assert!(view.onground && view.own_eye && !view.smoothing);
    assert!(!recorded_view(&ref_params(0, -20)).own_eye);
    assert!(!recorded_view(&ref_params(1, 100)).own_eye);
    let mut intermission = ref_params(0, 100);
    intermission.intermission = 1;
    assert!(!recorded_view(&intermission).own_eye);
    let mut in_the_air = ref_params(0, 100);
    in_the_air.on_ground = 0;
    assert!(!recorded_view(&in_the_air).onground);
    let mut smoothing = ref_params(0, 100);
    smoothing.smoothing = 1;
    assert!(recorded_view(&smoothing).smoothing);
    // A short vector gives a NaN, not a panic.
    let mut short = ref_params(0, 100);
    short.sim_org.truncate(1);
    assert!(recorded_view(&short).body[2].is_nan());
}
