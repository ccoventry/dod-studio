use super::*;
use crate::test_support::Scratch;

/// The real layout: `<capture>/<session>/chain_JJ_bN/take0000/`. Returns the
/// block folder (where the file goes) and the nested take folder HLAE makes
/// -- and the guard, which the caller must hold: dropping it here would
/// delete the tree before the test had looked at it.
fn block_with_take(name: &str, session: &str, block: &str) -> (Scratch, PathBuf, PathBuf) {
    let root = Scratch::new(format_args!("take_meta_{name}"));
    let block_folder = root.join(session).join(block);
    let take = block_folder.join("take0000");
    std::fs::create_dir_all(&take).expect("take dirs");
    (root, block_folder, take)
}

#[test]
fn a_take_is_found_from_either_folder_render_studio_hands_out() {
    let (_root, block, take) =
        block_with_take("finds", "session_20260827_120000", "dodstudio_chain_01_b0");
    write(&block, &SessionMeta::new("session_20260827_120000", 120)).expect("write");

    // The scanner admits a take at the block folder or at the nested
    // `take0000` inside it, depending on how it was found, so both resolve.
    assert_eq!(read_for_take(&block).map(|m| m.capture_fps), Some(120));
    assert_eq!(read_for_take(&take).map(|m| m.capture_fps), Some(120));
}

#[test]
fn two_batches_at_different_rates_do_not_contaminate_each_other() {
    // The question this design has to answer: capture some highlights at
    // 120, then more at 300. Each batch gets its own session folder and each
    // take carries its own file, so neither can speak for the other.
    let root = Scratch::new("take_meta_two_batches");
    let slow = root
        .join("session_20260827_120000")
        .join("dodstudio_chain_01_b0");
    let fast = root
        .join("session_20260827_130000")
        .join("dodstudio_chain_01_b0");
    std::fs::create_dir_all(&slow).expect("dirs");
    std::fs::create_dir_all(&fast).expect("dirs");
    write(&slow, &SessionMeta::new("session_20260827_120000", 120)).expect("write");
    write(&fast, &SessionMeta::new("session_20260827_130000", 300)).expect("write");

    assert_eq!(read_for_take(&slow).map(|m| m.capture_fps), Some(120));
    assert_eq!(read_for_take(&fast).map(|m| m.capture_fps), Some(300));
    assert_eq!(fps_mismatch_warning(&slow, 120), None);
    assert!(fps_mismatch_warning(&fast, 120).is_some());
}

#[test]
fn a_take_moved_into_another_session_keeps_its_own_settings() {
    // The reason the file is per take rather than per session. Somebody
    // consolidating takes by hand would otherwise silently relabel them with
    // whatever folder they were dropped into — the exact bug this feature
    // exists to catch, one level up.
    let root = Scratch::new("take_meta_moved");
    let origin = root.join("session_A").join("dodstudio_chain_01_b0");
    let elsewhere = root.join("session_B");
    std::fs::create_dir_all(&origin).expect("dirs");
    std::fs::create_dir_all(&elsewhere).expect("dirs");
    write(&origin, &SessionMeta::new("session_A", 120)).expect("write");
    // A neighbour in the destination that says something different.
    let neighbour = elsewhere.join("dodstudio_chain_02_b0");
    std::fs::create_dir_all(&neighbour).expect("dirs");
    write(&neighbour, &SessionMeta::new("session_B", 300)).expect("write");

    let moved = elsewhere.join("dodstudio_chain_01_b0");
    std::fs::rename(&origin, &moved).expect("move the take");

    assert_eq!(
        read_for_take(&moved).map(|m| m.capture_fps),
        Some(120),
        "the take was relabelled by the folder it was moved into"
    );
}

#[test]
fn a_take_with_no_metadata_is_not_a_problem() {
    // Every take captured before this existed, and any folder assembled by
    // hand. Silence is the correct answer, not a warning.
    let (_root, _block, take) = block_with_take("absent", "session_x", "dodstudio_chain_01_b0");
    assert_eq!(read_for_take(&take), None);
    assert_eq!(fps_mismatch_warning(&take, 300), None);
}

#[test]
fn an_unreadable_or_future_format_is_ignored_rather_than_guessed() {
    let (_root, block, take) = block_with_take("garbage", "session_x", "dodstudio_chain_01_b0");
    std::fs::write(block.join(TAKE_FILE), b"{not json").expect("write");
    assert_eq!(read_for_take(&take), None);

    let ahead = format!(
        r#"{{"format":{},"session_id":"s","capture_fps":120}}"#,
        FORMAT + 1
    );
    std::fs::write(block.join(TAKE_FILE), ahead).expect("write");
    assert_eq!(read_for_take(&take), None, "a newer format was read anyway");
    // Nor is it overwritten by a render's history.
    let attempt = attempt_at(1, "all");
    assert!(record_render_start(&take, &attempt).is_err());
    assert!(
        std::fs::read_to_string(block.join(TAKE_FILE))
            .unwrap()
            .contains(&format!("\"format\":{}", FORMAT + 1))
    );
}

fn attempt_at(started_unix_ms: u64, stream: &str) -> RenderAttempt {
    RenderAttempt {
        started_unix_ms,
        stream: stream.to_string(),
        codec: "prores".to_string(),
        custom_codec_args: String::new(),
        fps: 300,
        outcome: RenderOutcome::Started,
        output_path: String::new(),
        output_size_bytes: None,
        stops_short: None,
        error: None,
        take: None,
        take_recorded_unix_ms: None,
    }
}

/// #438: an attempt reads as started until it ends, both streams of
/// a take keep their own entries, and capture settings survive.
#[test]
fn render_history_records_each_attempt_and_its_outcome() {
    let (_root, block, take) = block_with_take("history", "session_x", "dodstudio_chain_01_b0");
    write(&block, &SessionMeta::new("session_x", 120)).expect("write");

    record_render_start(&take, &attempt_at(10, "all")).expect("start all");
    record_render_start(&take, &attempt_at(10, "hudcolor")).expect("start hud");
    assert_eq!(read_history(&take)[0].outcome, RenderOutcome::Started);

    let ended = RenderAttempt {
        outcome: RenderOutcome::Finished,
        output_path: "D:/out/a.mov".to_string(),
        output_size_bytes: Some(42),
        stops_short: Some(StopsShort {
            frames: 70,
            of: 120,
        }),
        ..attempt_at(10, "all")
    };
    record_render_end(&take, &ended).expect("end all");
    let failed = RenderAttempt {
        outcome: RenderOutcome::Failed,
        error: Some("ffmpeg exited 1".to_string()),
        ..attempt_at(10, "hudcolor")
    };
    record_render_end(&take, &failed).expect("end hud");

    // Saved under the take's name (#2316).
    let saved = [ended, failed].map(|a| RenderAttempt {
        take: Some("take0000".to_string()),
        ..a
    });
    assert_eq!(read_history(&take), saved);
    let meta = read_for_take(&take).expect("meta");
    assert_eq!((meta.capture_fps, meta.format), (120, FORMAT));
}

/// The page's copy of an attempt knows neither its take's name (#2316) nor
/// when the take was recorded (#2365): both are filled in as the start is
/// saved, and the end keeps them.
#[test]
fn a_renders_end_keeps_the_take_and_the_time_saved_with_its_start() {
    let (_root, _folder, takes) = takes_side_by_side("end_keeps");
    std::fs::write(takes[1].join("sound.wav"), b"RIFF").expect("wav");
    record_render_start(&takes[1], &attempt_at(10, "all")).expect("start");
    finish(&takes[1], 10, "D:/out/a.mov");

    let [saved] = &read_history(&takes[1])[..] else {
        panic!("one attempt")
    };
    assert_eq!(saved.outcome, RenderOutcome::Finished);
    assert_eq!(saved.take.as_deref(), Some("take0001"));
    assert!(saved.take_recorded_unix_ms.is_some());
}

/// Takes HLAE recorded side by side in one folder (#2316): `take0000`
/// to `take0002` under `movies`, sharing the file there. Returns the
/// folder and the takes; the guard must be held.
fn takes_side_by_side(name: &str) -> (Scratch, PathBuf, Vec<PathBuf>) {
    let root = Scratch::new(format_args!("take_meta_side_{name}"));
    let folder = root.join("movies");
    let takes: Vec<PathBuf> = (0..3).map(|i| folder.join(format!("take000{i}"))).collect();
    for take in &takes {
        std::fs::create_dir_all(take).expect("take dirs");
    }
    (root, folder, takes)
}

fn finish(take: &Path, started: u64, output: &str) {
    record_render_end(
        take,
        &RenderAttempt {
            outcome: RenderOutcome::Finished,
            output_path: output.to_string(),
            output_size_bytes: Some(7),
            error: None,
            ..attempt_at(started, "all")
        },
    )
    .expect("end");
}

/// #2316: one take of several in a folder rendered, the others never:
/// only that one's history shows the render.
#[test]
fn takes_side_by_side_each_read_only_their_own_renders() {
    let (_root, folder, takes) = takes_side_by_side("own");
    record_render_start(&takes[1], &attempt_at(10, "all")).expect("start");
    finish(&takes[1], 10, "D:/out/movies_take0001_all_ab12.mp4");

    assert!(
        read_history(&takes[0]).is_empty(),
        "take0000 never rendered"
    );
    assert!(
        read_history(&takes[2]).is_empty(),
        "take0002 never rendered"
    );
    let own = read_history(&takes[1]);
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].outcome, RenderOutcome::Finished);
    assert_eq!(own[0].take.as_deref(), Some("take0001"));
    assert!(folder.join(TAKE_FILE).is_file(), "the file is still shared");
}

/// #2316: two takes beside each other started in the same millisecond
/// each end their own attempt.
#[test]
fn takes_side_by_side_started_together_end_their_own_attempts() {
    let (_root, _folder, takes) = takes_side_by_side("together");
    record_render_start(&takes[0], &attempt_at(10, "all")).expect("start 0");
    record_render_start(&takes[1], &attempt_at(10, "all")).expect("start 1");
    record_render_end(
        &takes[1],
        &RenderAttempt {
            outcome: RenderOutcome::Cancelled,
            output_path: String::new(),
            output_size_bytes: None,
            error: None,
            ..attempt_at(10, "all")
        },
    )
    .expect("end 1");
    finish(&takes[0], 10, "D:/out/movies_take0000_all_ab12.mp4");

    assert_eq!(read_history(&takes[0])[0].outcome, RenderOutcome::Finished);
    assert_eq!(read_history(&takes[1])[0].outcome, RenderOutcome::Cancelled);
}

/// Saved before #2316, with no take's name, under a clip name: in a
/// folder holding only one take, its rows still show every attempt, as
/// before, but cleanup counts none of them, as the take beside it that
/// rendered it may since have been deleted or moved.
#[test]
fn an_unnamed_attempt_beside_one_take_shows_but_is_not_counted() {
    let (_root, block, take) = block_with_take("unnamed_one", "session_x", "chain_01_b0");
    let mut meta = SessionMeta::new("session_x", 120);
    meta.renders = vec![RenderAttempt {
        outcome: RenderOutcome::Finished,
        output_path: "D:/out/m00cat 3k.mov".to_string(),
        ..attempt_at(10, "all")
    }];
    write(&block, &meta).expect("write");
    let rows = read_history(&take);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, RenderOutcome::Finished);
    assert_eq!(read_history(&block).len(), 1);
    let history = read_take_history(&take);
    assert!(history.counted.is_empty(), "only the take there today");
    assert_eq!(history.uncertain, rows);
    let own_file = read_take_history(&block);
    assert_eq!(own_file.counted.len(), 1, "the file is the block's own");
    assert!(own_file.uncertain.is_empty());
}

/// Saved before #2316 into a folder shared by several takes: an attempt
/// goes to the take its video is named after, and one whose video names
/// no take goes to none, so no take reads as another's render.
#[test]
fn an_unnamed_attempt_beside_other_takes_goes_by_its_videos_name() {
    let (_root, folder, takes) = takes_side_by_side("unnamed_shared");
    let mut meta = SessionMeta::new(String::new(), 0);
    meta.renders = vec![
        RenderAttempt {
            outcome: RenderOutcome::Finished,
            output_path: "D:\\out\\movies_take0001_all_ab12.mp4".to_string(),
            ..attempt_at(10, "all")
        },
        RenderAttempt {
            outcome: RenderOutcome::Cancelled,
            ..attempt_at(20, "all")
        },
    ];
    write(&folder, &meta).expect("write");

    let own = read_history(&takes[1]);
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].started_unix_ms, 10);
    assert!(read_history(&takes[0]).is_empty());
    assert!(read_history(&takes[2]).is_empty());
}

/// Saved before #2316 for take0001, which then left the folder (deleted
/// by cleanup or the user, or moved): its render is still never another
/// take's, though the folder now holds no take that could be confused.
#[test]
fn an_unnamed_render_stays_its_takes_once_that_take_is_gone() {
    let (_root, folder, takes) = takes_side_by_side("unnamed_gone");
    let mut meta = SessionMeta::new(String::new(), 0);
    meta.renders = vec![RenderAttempt {
        outcome: RenderOutcome::Finished,
        output_path: "D:/out/movies_take0001_all_ab12.mp4".to_string(),
        ..attempt_at(10, "all")
    }];
    write(&folder, &meta).expect("write");
    std::fs::remove_dir_all(&takes[1]).expect("take0001 goes");
    std::fs::remove_dir_all(&takes[2]).expect("take0002 goes");

    assert!(
        read_history(&takes[0]).is_empty(),
        "take0000 never rendered"
    );
    let history = read_take_history(&takes[0]);
    assert!(history.uncertain.is_empty(), "named for take0001");
}

/// A build before #2316 rewriting the file drops every take's name; each
/// render then goes by its video's name, and stays its take's after the
/// takes beside it go.
#[test]
fn renders_whose_names_an_older_build_dropped_keep_their_takes() {
    let (_root, folder, takes) = takes_side_by_side("names_dropped");
    record_render_start(&takes[1], &attempt_at(10, "all")).expect("start");
    finish(&takes[1], 10, "D:/out/movies_take0001_all_ab12.mp4");
    let mut meta = read_for_take(&folder).expect("meta");
    for render in &mut meta.renders {
        render.take = None;
    }
    let json = serde_json::to_string(&meta).expect("json");
    assert!(!json.contains("\"take\""), "an older build's file: {json}");
    write(&folder, &meta).expect("rewrite");

    assert_eq!(read_history(&takes[1]).len(), 1);
    assert!(read_history(&takes[0]).is_empty());
    std::fs::remove_dir_all(&takes[1]).expect("take0001 goes");
    std::fs::remove_dir_all(&takes[2]).expect("take0002 goes");
    assert!(read_history(&takes[0]).is_empty());
}

/// A recording made by hand into a folder itself named like a take:
/// HLAE makes `take0000/take0000` and `take0000/take0001`, and take0001's
/// video is `take0000_take0001_...`. Only take0001 reads it.
#[test]
fn a_record_folder_named_like_a_take_names_no_take() {
    let root = Scratch::new("take_meta_side_folder_like_a_take");
    let folder = root.join("take0000");
    let takes: Vec<PathBuf> = (0..2).map(|i| folder.join(format!("take000{i}"))).collect();
    for take in &takes {
        std::fs::create_dir_all(take).expect("take dirs");
    }
    let mut meta = SessionMeta::new(String::new(), 0);
    meta.renders = vec![RenderAttempt {
        outcome: RenderOutcome::Finished,
        output_path: "D:/out/take0000_take0001_all_ab12.mp4".to_string(),
        ..attempt_at(10, "all")
    }];
    write(&folder, &meta).expect("write");

    assert!(
        read_history(&takes[0]).is_empty(),
        "take0000 never rendered"
    );
    assert_eq!(read_history(&takes[1]).len(), 1);
}

/// Windows hands one folder out with either slash and any case: an
/// attempt started under one spelling of its take ends under another, and
/// the take beside it, started in the same millisecond, is untouched.
#[test]
fn an_attempt_ends_whatever_case_or_slash_its_take_was_saved_with() {
    let root = Scratch::new("take_meta_side_spelling");
    let folder = root.join("movies");
    let takes: Vec<PathBuf> = (0..2)
        .map(|i| folder.join("sub").join(format!("take000{i}")))
        .collect();
    for take in &takes {
        std::fs::create_dir_all(take).expect("take dirs");
    }
    let mut meta = SessionMeta::new(String::new(), 0);
    meta.renders = vec![
        RenderAttempt {
            take: Some("SUB\\Take0001".to_string()),
            ..attempt_at(10, "all")
        },
        RenderAttempt {
            take: Some("sub/take0000".to_string()),
            ..attempt_at(10, "all")
        },
    ];
    write(&folder, &meta).expect("write");

    finish(&takes[1], 10, "D:/out/sub_take0001_all_ab12.mp4");

    let own = read_history(&takes[1]);
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].outcome, RenderOutcome::Finished);
    let beside = read_history(&takes[0]);
    assert_eq!(beside.len(), 1);
    assert_eq!(beside[0].outcome, RenderOutcome::Started);
}

/// The folder holding the file reads all of it: a batch's check for a
/// take rendered while it ran (#861) asks the block folder.
#[test]
fn the_folder_holding_the_file_reads_every_attempt() {
    let (_root, folder, takes) = takes_side_by_side("holder");
    record_render_start(&takes[0], &attempt_at(10, "all")).expect("start 0");
    record_render_start(&takes[1], &attempt_at(20, "all")).expect("start 1");
    assert_eq!(read_history(&folder).len(), 2);
}

/// A video names a take only as Studio's default name does,
/// `<parent>_<take>_...`, `parent` being the folder holding the take; a
/// take's number anywhere else is no take's, and the folder holding the
/// take, named like one, never counts.
#[test]
fn a_video_names_a_take_only_by_studios_default_name() {
    let take = |t: &str| VideoNames::Take(t.to_string());
    let named = |path: &str| video_names(path, "movies", "take0001", Vec::new);
    assert_eq!(named("D:/o/movies_take0001_all_ab.mp4"), take("take0001"));
    assert_eq!(named("D:/o/MOVIES_TAKE0001_all_ab.mp4"), take("take0001"));
    assert_eq!(
        named("D:\\o\\movies_take0001_hud_ab (1).mp4"),
        take("take0001")
    );
    assert_eq!(named("D:/o/movies_take00010_all_ab.mp4"), take("take00010"));
    assert_eq!(named("D:/o/movies_take0000_all_ab.mp4"), take("take0000"));
    assert_eq!(named("D:/o/movies_takeover_all_ab.mp4"), VideoNames::NoTake);
    assert_eq!(named("D:/take0001/m00cat 3k.mp4"), VideoNames::NoTake);
    assert_eq!(named(""), VideoNames::NoTake);
    // A take's number anywhere else: a hand copy, a clip name, or Studio's
    // default name for a take in another folder.
    assert_eq!(named("D:/o/MOVIES-TAKE0001-sound.mov"), VideoNames::Unsure);
    assert_eq!(
        named("D:/o/movies_take0001 - Copy_all_ab.mp4"),
        VideoNames::Unsure
    );
    assert_eq!(named("D:/o/clips_take0001_all_ab.mp4"), VideoNames::Unsure);
    assert_eq!(named("D:/o/m00cat take0001.mp4"), VideoNames::Unsure);
    // A take folder named by hand, and a copy beside the take it copies.
    assert_eq!(
        video_names(
            "D:/o/movies_take0001 - Copy_all_ab.mp4",
            "movies",
            "take0001 - Copy",
            Vec::new
        ),
        take("take0001 - copy")
    );
    assert_eq!(
        video_names(
            "D:/o/movies_take0001_all_ab.mp4",
            "movies",
            "take0001 - Copy",
            Vec::new
        ),
        take("take0001")
    );
    // The folder holding the take, named like one.
    let in_take0000 = |path: &str| video_names(path, "take0000", "take0001", Vec::new);
    assert_eq!(
        in_take0000("D:/o/take0000_take0001_all_ab.mp4"),
        take("take0001")
    );
    assert_eq!(
        video_names(
            "D:/o/TAKE0000_take0000_all_ab.mp4",
            "take0000",
            "take0000",
            Vec::new
        ),
        take("take0000")
    );
    assert_eq!(in_take0000("D:/o/clip take0000.mp4"), VideoNames::NoTake);
}

/// #2316 review: past the take's name, Studio's default name puts the
/// stream, after the name of the wav Studio renders the take with when that
/// isn't `sound.wav` (`scanner::chosen_wav`); anything else may be a take
/// whose name starts with this one's (`take0000_old` beside `take0000`), so
/// it is no take's.
#[test]
fn a_default_name_names_a_take_only_with_its_stream_or_its_wav_next() {
    let take = |t: &str| VideoNames::Take(t.to_string());
    let wavs = || vec!["sound.wav".to_string(), "Voice_Over.WAV".to_string()];
    let named = |path: &str| video_names(path, "movies", "take0000", wavs);
    assert_eq!(named("D:/o/movies_take0000_all_ab12.mp4"), take("take0000"));
    assert_eq!(
        named("D:/o/movies_take0000_hud_ab12_2.mov"),
        take("take0000")
    );
    // A take beside it whose name starts with this one's, or a wav not in
    // the take.
    assert_eq!(
        named("D:/o/movies_take0000_old_all_ab12.mp4"),
        VideoNames::Unsure
    );
    assert_eq!(
        named("D:/o/movies_take0000_sound_all_ab12.mp4"),
        VideoNames::Unsure
    );
    assert_eq!(
        named("D:/o/movies_take0000_voice_all_ab12.mp4"),
        VideoNames::Unsure
    );
    // The take whose name starts with the other's reads its own render, and
    // the other's as the other's.
    let old = |path: &str| video_names(path, "movies", "take0000_old", wavs);
    assert_eq!(
        old("D:/o/movies_take0000_old_all_ab12.mp4"),
        take("take0000_old")
    );
    assert_eq!(old("D:/o/movies_take0000_all_ab12.mp4"), take("take0000"));
    // The wavs are read only when the name needs them.
    let unread = || -> Vec<String> { panic!("wavs read for a stream right after the take") };
    assert_eq!(
        video_names(
            "D:/o/movies_take0000_all_ab12.mp4",
            "movies",
            "take0000",
            unread
        ),
        take("take0000")
    );
}

/// #2316 review: a default name names a take with only the wav Studio
/// renders it with (`scanner::chosen_wav`): `sound.wav` when the take has
/// one, else its first wav by name, never another wav in it, so a take
/// holding an `old.wav` never reads the render of a `take0000_old` beside it.
#[test]
fn a_default_name_names_a_take_only_with_the_wav_it_is_rendered_with() {
    let take = |t: &str| VideoNames::Take(t.to_string());
    let with_sound = || vec!["old.wav".to_string(), "sound.wav".to_string()];
    let named = |path: &str| video_names(path, "movies", "take0000", with_sound);
    assert_eq!(named("D:/o/movies_take0000_all_ab12.mp4"), take("take0000"));
    assert_eq!(
        named("D:/o/movies_take0000_old_all_ab12.mp4"),
        VideoNames::Unsure
    );
    let without_sound = || vec!["Voice_Over.WAV".to_string(), "zz.wav".to_string()];
    let named = |path: &str| video_names(path, "movies", "take0000", without_sound);
    assert_eq!(
        named("D:/o/movies_take0000_voice_over_all_ab12.mp4"),
        take("take0000")
    );
    assert_eq!(
        named("D:/o/movies_take0000_zz_hud_ab12.mov"),
        VideoNames::Unsure
    );
}

/// #2316 review: `parent_twice` for a take right in its record counts only
/// a folder named like the record that holds a folder of the take's name,
/// and never the take's own folder.
#[test]
fn only_a_namesake_folder_holding_the_take_name_counts_twice() {
    let root = Scratch::new("take_meta_parent_twice");
    let record = root.join("movies");
    let parts = |take: &str| vec![take.to_string()];
    std::fs::create_dir_all(record.join("take0000")).expect("take");
    std::fs::create_dir_all(record.join("movies")).expect("plain folder");
    assert!(!parent_twice(&record, &parts("take0000"), "movies"));
    std::fs::create_dir_all(record.join("movies").join("take0000")).expect("namesake take");
    assert!(parent_twice(&record, &parts("take0000"), "movies"));

    // A take named like its record, holding a stream folder of that name.
    let all = root.join("all");
    std::fs::create_dir_all(all.join("all").join("all")).expect("take and stream");
    assert!(!parent_twice(&all, &parts("all"), "all"));
}

/// #2316: a take two folders below the record, in a folder of its own
/// (`movies/clips/take0000`, recorded by hand), beside a take of the same
/// name next to the record (`movies/take0000`): a render saved without a
/// take's name and named for `movies/take0000` is that take's, never the
/// other's.
#[test]
fn a_take_two_folders_down_never_reads_a_same_named_takes_render() {
    let root = Scratch::new("take_meta_two_down");
    let folder = root.join("movies");
    let near = folder.join("take0000");
    let far = folder.join("clips").join("take0000");
    for take in [&near, &far] {
        std::fs::create_dir_all(take).expect("take dirs");
    }
    let mut meta = SessionMeta::new(String::new(), 0);
    meta.renders = vec![RenderAttempt {
        outcome: RenderOutcome::Finished,
        output_path: "D:/out/movies_take0000_all_ab12.mp4".to_string(),
        ..attempt_at(10, "all")
    }];
    write(&folder, &meta).expect("write");

    assert_eq!(read_take_history(&near).counted.len(), 1);
    assert!(read_history(&far).is_empty(), "never rendered");
    let far_history = read_take_history(&far);
    assert!(far_history.counted.is_empty());
    assert_eq!(far_history.uncertain.len(), 1, "may be its own");
}

/// #2316: takes side by side one folder below the record
/// (`movies/clips/take0000`, `movies/clips/take0001`) share the record
/// as much as takes right beside it: a render saved without a take's name
/// under a clip name is neither's.
#[test]
fn takes_side_by_side_below_the_records_folder_share_it_too() {
    let root = Scratch::new("take_meta_side_below");
    let folder = root.join("movies");
    let takes: Vec<PathBuf> = (0..2)
        .map(|i| folder.join("clips").join(format!("take000{i}")))
        .collect();
    for take in &takes {
        std::fs::create_dir_all(take).expect("take dirs");
    }
    let mut meta = SessionMeta::new(String::new(), 0);
    meta.renders = vec![RenderAttempt {
        outcome: RenderOutcome::Finished,
        output_path: "D:/out/m00cat 3k.mp4".to_string(),
        ..attempt_at(10, "all")
    }];
    write(&folder, &meta).expect("write");

    for take in &takes {
        assert!(read_history(take).is_empty(), "{}", take.display());
        assert_eq!(read_take_history(take).uncertain.len(), 1);
    }
}

/// #2067: a take rendered while its batch runs has its plan before its
/// render starts, keeps it through the render's history, and still has no
/// capture rate of its own.
#[test]
fn a_noted_plan_is_there_for_the_render_and_leaves_the_rate_unknown() {
    let (_root, block, take) = block_with_take("noted_plan", "session_x", "dodstudio_chain_01_b0");
    let plan = super::super::take_plan::TakePlan {
        length_secs: 10.0,
        kill_offsets_secs: vec![2.0],
        sped_up: Vec::new(),
        lead_secs: None,
        kills: Vec::new(),
    };
    note_plan(&block, Some(plan.clone()), None);
    record_render_start(&take, &attempt_at(5, "all")).expect("start");
    let meta = read_for_take(&take).expect("a record");
    assert_eq!(meta.plan, Some(plan));
    assert_eq!(meta.renders.len(), 1);
    assert_eq!(recorded_fps(&take), None);
}

/// A render that starts while the batch's end writes the file reads it
/// whole, not the half that is there, and so does a scan or a take cleanup
/// reading the take's history (#2316).
#[test]
fn a_read_waits_for_a_write_in_progress() {
    let (_root, block, take) = block_with_take("read_waits", "session_w", "dodstudio_chain_01_b0");
    let mut whole = SessionMeta::new("session_w".to_string(), 120);
    whole.renders.push(attempt_at(5, "all"));
    let json = serde_json::to_vec(&whole).unwrap();
    let (writing, half_written) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            with_file_lock(|| {
                std::fs::write(block.join(TAKE_FILE), &json[..json.len() / 2]).unwrap();
                writing.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(100));
                std::fs::write(block.join(TAKE_FILE), &json).unwrap();
            });
        });
        half_written.recv().unwrap();
        let history = scope.spawn(|| read_history(&take));
        assert_eq!(render_fps(&take, 300), (120, true));
        assert_eq!(history.join().unwrap().len(), 1);
    });
}

#[test]
fn the_batchs_end_keeps_the_renders_made_while_it_ran() {
    let (_root, block, take) =
        block_with_take("keeps_renders", "session_k", "dodstudio_chain_01_b0");
    record_render_start(&take, &attempt_at(5, "all")).expect("start");
    write_keeping_renders(&block, SessionMeta::new("session_k".to_string(), 120)).unwrap();
    let meta = read_for_take(&take).expect("a record");
    assert_eq!(meta.renders.len(), 1);
    assert_eq!(meta.capture_fps, 120);
}

/// A `note_plan` that comes after the batch's end (its last clip) changes
/// nothing: not the rate, and not a plan whose kills the end took out.
#[test]
fn a_plan_noted_after_the_batchs_end_leaves_its_record_as_it_is() {
    let (_root, block, _take) = block_with_take("noted_late", "session_y", "dodstudio_chain_01_b0");
    let ended = super::super::take_plan::TakePlan {
        length_secs: 10.0,
        kill_offsets_secs: vec![2.0],
        sped_up: Vec::new(),
        lead_secs: None,
        kills: Vec::new(),
    };
    let noted = super::super::take_plan::TakePlan {
        kills: vec![super::super::take_plan::PlannedKill {
            at_secs: 2.0,
            headshot: false,
            weapon: String::new(),
        }],
        ..ended.clone()
    };
    let mut record = SessionMeta::new("session_y".to_string(), 300);
    record.plan = Some(ended.clone());
    write(&block, &record).expect("the batch's end");
    note_plan(&block, Some(noted), None);
    let meta = read_for_take(&block).expect("a record");
    assert_eq!(meta.plan, Some(ended));
    assert_eq!(meta.capture_fps, 300);
}

/// A started attempt is written as `started`, and one an older build
/// wrote as `interrupted` reads as the same thing.
#[test]
fn started_outcome_reads_the_old_interrupted_name() {
    assert_eq!(
        serde_json::to_string(&RenderOutcome::Started).unwrap(),
        "\"started\""
    );
    let old: RenderOutcome = serde_json::from_str("\"interrupted\"").unwrap();
    assert_eq!(old, RenderOutcome::Started);
}

/// #2365: a render stores the time its take was recorded as it starts.
/// An attempt an older build wrote, without it, still reads (as `None`),
/// an attempt without one is written as before, and a field this build
/// doesn't know is passed over, as an older build passes over this one.
#[test]
fn a_render_stores_its_takes_recorded_time_and_older_attempts_still_read() {
    let (_root, _block, take) =
        block_with_take("recorded_time", "session_x", "dodstudio_chain_01_b0");
    std::fs::create_dir_all(take.join("all")).expect("stream");
    let frame = take.join("all").join("00000.bmp");
    std::fs::write(&frame, b"frame").expect("frame");
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_234_000);
    filetime::set_file_mtime(&frame, filetime::FileTime::from_system_time(at)).unwrap();
    record_render_start(&take, &attempt_at(2_000_000, "all")).expect("start");
    assert_eq!(
        read_history(&take)[0].take_recorded_unix_ms,
        Some(1_234_000)
    );

    let old = r#"{"started_unix_ms":5,"stream":"all","codec":"prores","fps":120,
        "outcome":"finished","output_path":"D:/out/a.mov"}"#;
    let read: RenderAttempt = serde_json::from_str(old).expect("an older attempt");
    assert_eq!(read.take_recorded_unix_ms, None);
    let written = serde_json::to_string(&read).unwrap();
    assert!(!written.contains("take_recorded_unix_ms"), "{written}");

    let newer = r#"{"started_unix_ms":5,"stream":"all","codec":"prores","fps":120,
        "outcome":"finished","take_recorded_unix_ms":4,"from_a_newer_build":1}"#;
    let read: RenderAttempt = serde_json::from_str(newer).expect("a newer attempt");
    assert_eq!(read.take_recorded_unix_ms, Some(4));
}

/// A take captured before the file existed gets one, in its block folder,
/// and an older format-1 file keeps its capture rate.
#[test]
fn history_creates_the_file_and_reads_format_one() {
    let (_root, block, take) = block_with_take("history_new", "session_x", "dodstudio_chain_01_b0");
    record_render_start(&take, &attempt_at(5, "all")).expect("start");
    assert!(block.join(TAKE_FILE).is_file());
    assert!(!take.join(TAKE_FILE).exists());
    assert_eq!(read_history(&take).len(), 1);
    assert_eq!(
        fps_mismatch_warning(&take, 300),
        None,
        "an unknown rate scolded"
    );

    let (_root2, block2, take2) =
        block_with_take("format_one", "session_y", "dodstudio_chain_01_b0");
    std::fs::write(
        block2.join(TAKE_FILE),
        r#"{"format":1,"session_id":"session_y","capture_fps":120}"#,
    )
    .expect("write");
    assert!(read_history(&take2).is_empty());
    assert!(fps_mismatch_warning(&take2, 300).is_some());
}

#[test]
fn a_movie_take_file_is_unchanged_and_an_agr_take_says_what_it_is() {
    // The two new fields are left out entirely for a movie take, so a file
    // written today is byte-identical to one written before AGR mode.
    let movie = serde_json::to_value(SessionMeta::new("s", 120)).unwrap();
    assert_eq!(
        movie,
        serde_json::json!({"format": FORMAT, "session_id": "s", "capture_fps": 120})
    );

    let (_root, block, take) = block_with_take("agr", "session_x", "dodstudio_chain_01_b0");
    write(&block, &SessionMeta::agr("s", 300, 60)).expect("write");
    let read = read_for_take(&take).expect("an AGR take reads back");
    assert_eq!(read.capture_mode.as_deref(), Some("agr"));
    assert_eq!(read.agr_fps, Some(60));
}

#[test]
fn a_render_uses_the_takes_own_rate_and_the_setting_only_without_one() {
    let (_root, block, take) = block_with_take("render_fps", "session_x", "dodstudio_chain_01_b0");
    assert_eq!(render_fps(&take, 300), (300, false), "no file: the setting");
    write(&block, &SessionMeta::new("s", 0)).expect("write");
    assert_eq!(
        render_fps(&take, 300),
        (300, false),
        "an unknown rate: the setting"
    );
    write(&block, &SessionMeta::new("s", 120)).expect("write");
    assert_eq!(render_fps(&take, 300), (120, true));
    assert_eq!(render_fps(&block, 60), (120, true));
    assert_eq!(recorded_fps(&take), Some(120));
}

#[test]
fn a_matching_rate_says_nothing() {
    let (_root, block, take) = block_with_take("match", "session_x", "dodstudio_chain_01_b0");
    write(&block, &SessionMeta::new("s", 120)).expect("write");
    assert_eq!(fps_mismatch_warning(&take, 120), None);
}

#[test]
fn the_warning_states_the_direction_and_the_factor() {
    let (_root, block, take) = block_with_take("mismatch", "session_x", "dodstudio_chain_01_b0");
    write(&block, &SessionMeta::new("s", 120)).expect("write");

    // The bug as it actually happened: captured at 120, rendered at 300.
    let fast = fps_mismatch_warning(&take, 300).expect("a mismatch must be reported");
    assert!(fast.contains("2.50x fast"), "{}", fast);
    assert!(fast.contains("Set the render FPS to 120"), "{}", fast);

    // And the other direction, which is just as wrong and reads differently.
    let slow = fps_mismatch_warning(&take, 60).expect("a mismatch must be reported");
    assert!(slow.contains("2.00x slow"), "{}", slow);
}

#[test]
fn a_nonsense_recorded_rate_is_not_used_to_scold_the_user() {
    // A zero would divide by zero and a negative is meaningless; either way
    // there is nothing trustworthy to compare against.
    let (_root, block, take) = block_with_take("zero", "session_x", "dodstudio_chain_01_b0");
    write(&block, &SessionMeta::new("s", 0)).expect("write");
    assert_eq!(fps_mismatch_warning(&take, 300), None);
}

#[test]
fn the_walk_stops_before_it_reaches_a_capture_drive() {
    // A file this far up describes a batch, or a drive, not this take.
    let root = Scratch::new("take_meta_too_far");
    let deep = root.join("a").join("b").join("c").join("take0000");
    std::fs::create_dir_all(&deep).expect("dirs");
    write(&root, &SessionMeta::new("s", 120)).expect("write");
    assert_eq!(read_for_take(&deep), None);
}

#[test]
fn our_own_file_is_recognisable_so_it_cannot_pass_as_captured_output() {
    // `take_folder_has_content` decides a take landed by asking whether its
    // folder is non-empty. Without this, an empty block plus our file would
    // report a capture that never happened.
    assert!(is_metadata(std::ffi::OsStr::new(TAKE_FILE)));
    assert!(is_metadata(std::ffi::OsStr::new("DODSTUDIO_TAKE.JSON")));
    assert!(is_metadata(std::ffi::OsStr::new(
        crate::obs::take_state::FILE
    )));
    assert!(is_metadata(std::ffi::OsStr::new(
        crate::obs::take_state::FILE_PARTIAL
    )));
    assert!(!is_metadata(std::ffi::OsStr::new("00000.bmp")));
    assert!(!is_metadata(std::ffi::OsStr::new("sound.wav")));
}

#[test]
fn a_takes_capture_settings_survive_a_render_writing_its_history() {
    let (_root, block, take) = block_with_take("settings", "session_x", "dodstudio_chain_01_b0");
    let settings = super::super::take_settings::CaptureSettings {
        width: 1920,
        lines: vec!["mirv_fov 90".into()],
        hash: "v1-0123456789abcdef".into(),
        ..Default::default()
    };
    let meta = SessionMeta {
        settings: Some(settings.clone()),
        ..SessionMeta::new("session_x", 120)
    };
    write(&block, &meta).expect("write");
    record_render_start(&take, &attempt_at(10, "all")).expect("start");
    let read = read_for_take(&take).expect("meta");
    assert_eq!(read.settings, Some(settings));
    assert_eq!(read.format, FORMAT);
}

#[test]
fn a_take_file_without_settings_reads_as_not_recorded() {
    let (_root, block, take) = block_with_take("no_settings", "session_x", "dodstudio_chain_01_b0");
    std::fs::write(
        block.join(TAKE_FILE),
        r#"{"format":2,"session_id":"s","capture_fps":120}"#,
    )
    .unwrap();
    assert_eq!(read_for_take(&take).expect("meta").settings, None);
}
