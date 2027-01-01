use super::*;
use crate::hlcr::clip_id::stream_tag::write_stream_tag;
use crate::hlcr::take_meta::StopsShort;
use crate::test_support::Scratch;

fn attempt(stream: &str, started: u64, outcome: RenderOutcome, output: &str) -> RenderAttempt {
    RenderAttempt {
        started_unix_ms: started,
        stream: stream.to_string(),
        codec: "prores".to_string(),
        custom_codec_args: String::new(),
        fps: 120,
        outcome,
        output_path: output.to_string(),
        output_size_bytes: None,
        stops_short: None,
        may_stop_short: false,
        error: None,
        take: None,
        take_recorded_unix_ms: None,
    }
}

fn streams(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

/// Whether a render's own video is there, asked for one render alone.
fn in_place(render: &RenderAttempt) -> bool {
    own_video_in_place(render, &mut CloudCheck::new())
}

const EVERY_FILE_EXISTS: fn(&RenderAttempt) -> bool = |_| true;

#[test]
fn the_setting_maps_to_what_happens_after_finish_and_before_a_job() {
    let policy = |after: &str, only| CleanupPolicy {
        after_finish: AfterFinish::from_setting(after),
        only_when_space_needed: only,
    };
    assert_eq!(policy("keep", false).on_finish(), None);
    assert_eq!(policy("keep", true).on_finish(), None);
    assert!(!policy("keep", true).makes_room());
    assert_eq!(
        policy("recycle", false).on_finish(),
        Some(AfterFinish::Recycle)
    );
    // The Recycle Bin frees nothing until emptied, so the option is ignored.
    assert_eq!(
        policy("recycle", true).on_finish(),
        Some(AfterFinish::Recycle)
    );
    assert!(!policy("recycle", true).makes_room());
    assert_eq!(
        policy("delete", false).on_finish(),
        Some(AfterFinish::Delete)
    );
    assert!(!policy("delete", false).makes_room());
    assert_eq!(policy("delete", true).on_finish(), None);
    assert!(policy("delete", true).makes_room());
}

#[test]
fn an_unknown_setting_value_keeps_takes() {
    assert_eq!(AfterFinish::from_setting(""), AfterFinish::Keep);
    assert_eq!(AfterFinish::from_setting("shred"), AfterFinish::Keep);
    assert_eq!(AfterFinish::from_setting("Delete"), AfterFinish::Keep);
}

#[test]
fn a_take_with_a_finished_render_on_disk_is_finished() {
    let history = vec![attempt("all", 10, RenderOutcome::Finished, "E:/out/a.mov")];
    assert_eq!(
        finished_at(&history, &streams(&["all"]), EVERY_FILE_EXISTS),
        Some(10)
    );
}

#[test]
fn never_rendered_failed_cancelled_and_unfinished_takes_are_not_finished() {
    let s = streams(&["all"]);
    assert_eq!(finished_at(&[], &s, EVERY_FILE_EXISTS), None);
    assert_eq!(finished_at(&[], &[], EVERY_FILE_EXISTS), None);
    for outcome in [
        RenderOutcome::Failed,
        RenderOutcome::Cancelled,
        RenderOutcome::Started,
    ] {
        let history = vec![attempt("all", 10, outcome, "E:/out/a.mov")];
        assert_eq!(
            finished_at(&history, &s, EVERY_FILE_EXISTS),
            None,
            "{outcome:?}"
        );
    }
}

#[test]
fn the_last_attempt_decides_not_an_earlier_finished_one() {
    let s = streams(&["all"]);
    let history = vec![
        attempt("all", 10, RenderOutcome::Finished, "E:/out/a.mov"),
        attempt("all", 20, RenderOutcome::Cancelled, ""),
    ];
    assert_eq!(finished_at(&history, &s, EVERY_FILE_EXISTS), None);
    // Order in the file doesn't matter, start time does.
    let history = vec![
        attempt("all", 30, RenderOutcome::Finished, "E:/out/b.mov"),
        attempt("all", 20, RenderOutcome::Failed, ""),
    ];
    assert_eq!(finished_at(&history, &s, EVERY_FILE_EXISTS), Some(30));
}

#[test]
fn a_take_whose_clip_file_is_gone_is_not_finished() {
    let history = vec![attempt("all", 10, RenderOutcome::Finished, "E:/out/a.mov")];
    assert_eq!(finished_at(&history, &streams(&["all"]), |_| false), None);
    let no_path = vec![attempt("all", 10, RenderOutcome::Finished, "")];
    assert_eq!(
        finished_at(&no_path, &streams(&["all"]), EVERY_FILE_EXISTS),
        None
    );
}

/// An attempt that finished with a video of 70 of the take's 120 frames.
fn stops_short(stream: &str, started: u64, output: &str) -> RenderAttempt {
    RenderAttempt {
        stops_short: Some(StopsShort {
            frames: 70,
            of: 120,
        }),
        ..attempt(stream, started, RenderOutcome::Finished, output)
    }
}

/// The take is the only whole copy, until a later render of it is whole.
#[test]
fn a_take_whose_video_stops_short_is_not_finished() {
    let s = streams(&["all", "hud:hud"]);
    let mut history = vec![
        attempt("all", 5, RenderOutcome::Finished, "E:/out/a.mov"),
        attempt("hud:hud", 6, RenderOutcome::Finished, "E:/out/hud.mov"),
        stops_short("all", 10, "E:/out/a_1.mov"),
    ];
    assert_eq!(finished_at(&history, &s, EVERY_FILE_EXISTS), None);
    // It stays for that, not because its clip moved.
    assert!(!clip_moved(&history, &s, |_| false));
    history.push(attempt(
        "all",
        20,
        RenderOutcome::Finished,
        "E:/out/a_2.mov",
    ));
    assert_eq!(finished_at(&history, &s, EVERY_FILE_EXISTS), Some(20));
}

/// Neither clean-up takes it, after the clip finished or to make room, and
/// the first says why. A history written before renders were counted reads
/// as it did.
#[test]
fn a_take_whose_video_stops_short_is_never_cleaned_up() {
    let capture = Scratch::new("take_cleanup_stops_short");
    let video = capture.join("a.mov");
    std::fs::write(&video, b"video").unwrap();
    let video = video.to_string_lossy().into_owned();
    let block = capture.join("session_1").join("chain_01_b0");
    let take = block.join("take0000");
    std::fs::create_dir_all(take.join("all")).unwrap();
    std::fs::write(take.join("all").join("00000.bmp"), b"BM").unwrap();
    std::fs::write(take.join("sound.wav"), b"RIFF").unwrap();
    let started = attempt("all", 100, RenderOutcome::Started, "");
    take_meta::record_render_start(&take, &started).unwrap();
    let to_make_room = || finished_takes(&[capture.path().to_path_buf()], &HashSet::new());
    // Its end not written: kept as a render that never finished.
    assert!(to_make_room().is_empty());

    let ended = stops_short("all", 100, &video);
    take_meta::record_render_end(&take, &ended).unwrap();
    assert_eq!(
        kept_after_finish(&take, in_place),
        ended.stops_short.map(KeptAfterFinish::StopsShort)
    );
    assert!(to_make_room().is_empty());

    let file = block.join(take_meta::TAKE_FILE);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let render = json["renders"][0].as_object_mut().unwrap();
    assert!(render.remove("stops_short").is_some());
    std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
    assert_eq!(kept_after_finish(&take, in_place), None);
    assert_eq!(to_make_room().len(), 1);
}

/// An OBS take nobody can count, whose render FFmpeg printed an error for:
/// kept the same way, until a later render of it goes through clean.
#[test]
fn a_take_whose_video_may_stop_short_is_never_cleaned_up() {
    let capture = Scratch::new("take_cleanup_may_stop_short");
    let video = capture.join("a.mov");
    std::fs::write(&video, b"video").unwrap();
    let video = video.to_string_lossy().into_owned();
    let take = capture.join("session_1").join("b0").join("take0000");
    std::fs::create_dir_all(take.join("all")).unwrap();
    std::fs::write(take.join("all").join("00000.bmp"), b"BM").unwrap();
    std::fs::write(take.join("sound.wav"), b"RIFF").unwrap();
    let render = |started, may_stop_short| {
        let attempt = RenderAttempt {
            may_stop_short,
            ..attempt("all", started, RenderOutcome::Finished, &video)
        };
        take_meta::record_render_start(&take, &attempt).unwrap();
        take_meta::record_render_end(&take, &attempt).unwrap();
    };
    let to_make_room = || finished_takes(&[capture.path().to_path_buf()], &HashSet::new());

    render(100, true);
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::MayStopShort)
    );
    assert!(to_make_room().is_empty());

    render(200, false);
    assert_eq!(kept_after_finish(&take, in_place), None);
    assert_eq!(to_make_room().len(), 1);
}

/// "Delete permanently" took the take folder whole: with the finished video
/// itself when it was rendered into it, and with the files a user kept there.
#[test]
fn a_take_holding_its_own_video_or_a_users_file_is_never_cleaned_up() {
    let capture = Scratch::new("take_cleanup_other_files");
    let take = capture.join("session_1").join("b0").join("take0000");
    for folder in ["all", "dodstudio_preview/all", "hudcolor"] {
        std::fs::create_dir_all(take.join(folder)).unwrap();
    }
    // What a capture, Studio and Windows leave there.
    for file in [
        "all/00000.bmp",
        "all/00001.BMP",
        "all/Thumbs.db",
        "sound.wav",
        "desktop.ini",
        "dodstudio_obs_take.json.partial",
        "dodstudio_preview/all/frame_0.jpg",
        "dodstudio_preview/all/checks.json",
    ] {
        std::fs::write(take.join(file), b"x").unwrap();
    }
    let to_make_room = || finished_takes(&[capture.path().to_path_buf()], &HashSet::new());
    let render_to = |started, video: PathBuf| {
        std::fs::write(&video, b"video").unwrap();
        let video = video.to_string_lossy().into_owned();
        let attempt = attempt("all", started, RenderOutcome::Finished, &video);
        take_meta::record_render_start(&take, &attempt).unwrap();
        take_meta::record_render_end(&take, &attempt).unwrap();
    };
    render_to(100, capture.join("clip.mp4"));
    assert_eq!(kept_after_finish(&take, in_place), None);
    assert_eq!(to_make_room().len(), 1);

    for file in [
        "edit.veg",
        "all/note.txt",
        "all/clip.mp4",
        "voice.wav",
        "hudcolor/plan.txt",
        "mine/a/b.txt",
    ] {
        let file = take.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"mine").unwrap();
        assert_eq!(
            kept_after_finish(&take, in_place),
            Some(KeptAfterFinish::HoldsOtherFile(file.clone()))
        );
        assert!(to_make_room().is_empty(), "{file:?}");
        std::fs::remove_file(&file).unwrap();
    }

    render_to(200, take.join("clip.mp4"));
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::HoldsOtherFile(take.join("clip.mp4")))
    );
    assert!(to_make_room().is_empty());
}

#[test]
fn a_hud_pair_needs_both_halves_finished() {
    let s = streams(&["all", "hud:hudcolor"]);
    let one = vec![attempt("all", 10, RenderOutcome::Finished, "E:/out/a.mov")];
    assert_eq!(finished_at(&one, &s, EVERY_FILE_EXISTS), None);
    let both = vec![
        attempt("all", 10, RenderOutcome::Finished, "E:/out/a.mov"),
        attempt(
            "hud:hudcolor",
            12,
            RenderOutcome::Finished,
            "E:/out/a_hud.mov",
        ),
    ];
    assert_eq!(finished_at(&both, &s, EVERY_FILE_EXISTS), Some(12));
}

#[test]
fn folder_keys_ignore_case_slashes_and_a_trailing_separator() {
    assert_eq!(
        folder_key("D:/Captures/S1/b0/take0000/"),
        folder_key("d:\\captures\\s1\\b0\\take0000")
    );
}

fn drives(list: &[(&str, u64)]) -> Vec<(String, u64)> {
    list.iter().map(|(v, f)| (v.to_string(), *f)).collect()
}

fn vols(list: &[&str]) -> Vec<String> {
    list.iter().map(|v| v.to_string()).collect()
}

#[test]
fn each_drive_keeps_its_headroom_and_a_piece_needs_one_drive() {
    let mut ledger = RoomLedger::new(drives(&[("c:", 30), ("d:", 5)]), 10, vec![25]);
    // 20 usable on C:, none on D: (5 is below its headroom).
    assert_eq!(
        ledger.shortfall(),
        Some(Shortfall {
            piece_bytes: 25,
            best_drive_bytes: 20
        })
    );
    // Freeing on D: first fills its headroom.
    ledger.add("d:", 25);
    assert!(!ledger.has_room(), "D: has 20 usable, still short of 25");
    ledger.add("d:", 5);
    assert!(ledger.has_room());
}

#[test]
fn space_on_a_drive_the_job_does_not_use_does_not_count() {
    let mut ledger = RoomLedger::new(drives(&[("c:", 0)]), 0, vec![10]);
    assert!(!ledger.counts("e:"));
    ledger.add("e:", 100);
    assert!(!ledger.has_room());
}

/// The case #716's review found: 60% of a job free on each of two drives
/// used to add up to enough, and nothing was deleted.
#[test]
fn two_drives_with_sixty_percent_each_do_not_hold_one_job() {
    let ledger = RoomLedger::new(drives(&[("d:", 60), ("e:", 60)]), 0, vec![100]);
    assert_eq!(
        ledger.shortfall(),
        Some(Shortfall {
            piece_bytes: 100,
            best_drive_bytes: 60
        })
    );
}

#[test]
fn room_is_made_on_one_drive_by_its_oldest_takes() {
    let ledger = RoomLedger::new(drives(&[("d:", 60), ("e:", 60)]), 0, vec![100]);
    // Oldest first: D: 30, E: 45, D: 20. Making room on D: takes 50 (both
    // of its takes), on E: 45, so E:'s take goes and D:'s stay.
    let volumes = vols(&["d:", "e:", "d:"]);
    let sizes = [30, 45, 20];
    let chosen = choose_deletions(&ledger, &volumes, |i| Some(sizes[i])).unwrap();
    assert_eq!(chosen, vec![1]);

    // Only D: has takes: both of them go, E:'s free space doesn't help.
    let volumes = vols(&["d:", "d:"]);
    let sizes = [30, 20];
    let chosen = choose_deletions(&ledger, &volumes, |i| Some(sizes[i])).unwrap();
    assert_eq!(chosen, vec![0, 1]);
}

#[test]
fn it_says_so_when_no_one_drive_can_be_made_to_fit() {
    let ledger = RoomLedger::new(drives(&[("d:", 60), ("e:", 60)]), 0, vec![100]);
    // 30 more on each drive: 180 in all, but 90 at most on one.
    let volumes = vols(&["d:", "e:"]);
    let short = choose_deletions(&ledger, &volumes, |_| Some(30)).unwrap_err();
    assert_eq!(
        short,
        Shortfall {
            piece_bytes: 100,
            best_drive_bytes: 90
        }
    );
    // A take the delete refuses frees nothing.
    let short = choose_deletions(&ledger, &vols(&["d:"]), |_| None).unwrap_err();
    assert_eq!(short.best_drive_bytes, 60);
}

#[test]
fn a_job_that_fits_on_one_drive_needs_nothing_while_another_is_full() {
    let ledger = RoomLedger::new(drives(&[("d:", 0), ("e:", 150)]), 0, vec![100]);
    assert!(ledger.has_room());
    let chosen = choose_deletions(&ledger, &vols(&["d:", "e:"]), |_| {
        panic!("nothing is sized when the job fits")
    })
    .unwrap();
    assert!(chosen.is_empty());
}

#[test]
fn several_pieces_are_placed_largest_first_across_drives() {
    // Two blocks of 60 fit one on each 70-byte drive.
    assert!(RoomLedger::new(drives(&[("d:", 70), ("e:", 70)]), 0, vec![60, 60]).has_room());
    // 80 and 50 don't: 80 has no drive. Freeing 10 on D: places 80 there
    // and 50 on E:.
    let ledger = RoomLedger::new(drives(&[("d:", 70), ("e:", 70)]), 0, vec![50, 80]);
    assert!(!ledger.has_room());
    let chosen = choose_deletions(&ledger, &vols(&["e:", "d:"]), |i| Some([5, 10][i])).unwrap();
    assert_eq!(chosen, vec![1]);
}

#[test]
fn pieces_that_need_room_on_two_drives_use_both() {
    // Two blocks of 60, both drives full, one 70-byte take on each: no one
    // drive's takes are enough, so D: is used up and then E:'s take
    // finishes the job.
    let ledger = RoomLedger::new(drives(&[("d:", 0), ("e:", 0)]), 0, vec![60, 60]);
    let volumes = vols(&["d:", "e:"]);
    let sizes = [70, 70];
    let chosen = choose_deletions(&ledger, &volumes, |i| Some(sizes[i])).unwrap();
    assert_eq!(chosen, vec![0, 1]);
}

#[test]
fn folders_on_one_drive_are_one_volume() {
    if cfg!(windows) {
        let mut path = PathBuf::from("C:");
        path.push("captures");
        path.push("s1");
        let mut other = PathBuf::from("c:");
        other.push("clips");
        assert_eq!(volume_of(&path), volume_of(&other));
        assert!(!volume_of(&path).is_empty());
    }
    assert_eq!(volume_of(Path::new("relative")), "");
}

// ── Scanning a Destinations folder ───────────────────────────────────────

/// Sets the modified time of the take's frame and sound to `unix_ms`, as
/// if recorded then (`take_recorded`, #2365).
fn recorded_at(take: &Path, unix_ms: u64) {
    let at = filetime::FileTime::from_system_time(
        std::time::UNIX_EPOCH + Duration::from_millis(unix_ms),
    );
    for file in [take.join("sound.wav"), take.join("all").join("00000.bmp")] {
        filetime::set_file_mtime(file, at).unwrap();
    }
}

/// A frame-sequence take under `<capture>/<session>/<block>/take0000`,
/// recorded before every attempt in `history` (at 0), with `history`
/// recorded in its block folder, each attempt saved under the take's name
/// as `take_meta::record_render_start` saves it (#2316). Returns the take
/// folder.
fn take_with_history(capture: &Scratch, block: &str, history: Vec<RenderAttempt>) -> PathBuf {
    let take = capture
        .join("session_20261011_120000")
        .join(block)
        .join("take0000");
    std::fs::create_dir_all(take.join("all")).unwrap();
    std::fs::write(take.join("sound.wav"), vec![0u8; 100]).unwrap();
    std::fs::write(take.join("all").join("00000.bmp"), vec![0u8; 900]).unwrap();
    recorded_at(&take, 0);
    let mut meta = take_meta::SessionMeta::new("s", 120);
    meta.renders = history
        .into_iter()
        .map(|a| RenderAttempt {
            take: Some("take0000".to_string()),
            ..a
        })
        .collect();
    take_meta::write(take.parent().unwrap(), &meta).unwrap();
    take
}

fn rendered(capture: &Scratch, name: &str) -> String {
    let out = capture.join("exports");
    std::fs::create_dir_all(&out).unwrap();
    let file = out.join(name);
    std::fs::write(&file, b"clip").unwrap();
    file.to_string_lossy().into_owned()
}

/// A frame-sequence take with a sound at `take`, recorded at `unix_ms`.
fn take_recorded_at(take: &Path, unix_ms: u64) {
    std::fs::create_dir_all(take.join("all")).unwrap();
    std::fs::write(take.join("sound.wav"), vec![0u8; 100]).unwrap();
    std::fs::write(take.join("all").join("00000.bmp"), vec![0u8; 900]).unwrap();
    recorded_at(take, unix_ms);
}

fn found_in(capture: &Scratch) -> Vec<PathBuf> {
    finished_takes(&[capture.path().to_path_buf()], &HashSet::new())
        .into_iter()
        .map(|t| t.take_folder)
        .collect()
}

/// #2365: a take recorded by hand into `X`, rendered and cleaned up with its
/// folder, leaves its record in app data (#1527). A new recording into `X`
/// makes `X/take0000` again, after that render started: it was never
/// rendered, so it is not finished.
#[test]
fn a_new_take_where_a_cleaned_up_one_was_is_not_finished_by_its_render() {
    let capture = Scratch::new("take_cleanup_new_take_kept_record");
    let store = Scratch::new("take_cleanup_new_take_store");
    crate::hlcr::take_record::use_store_for_test(store.path());
    let folder = capture.join("X");
    let out = rendered(&capture, "X_take0000_all_ab12.mp4");
    let mut meta = take_meta::SessionMeta::new(String::new(), 0);
    meta.renders = vec![attempt("all", 1_000_000, RenderOutcome::Finished, &out)];
    crate::hlcr::take_record::keep(&folder, &meta).unwrap();
    let take = folder.join("take0000");
    take_recorded_at(&take, 2_000_000);
    assert_eq!(take_meta::read_history(&take).len(), 1, "the kept record");

    assert!(found_in(&capture).is_empty(), "never rendered");
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2365: of takes side by side in `X`, take0001 was rendered and cleaned
/// up; if HLAE gives the next recording the freed number, the new take0001
/// is recorded after that render started, so it is not finished.
#[test]
fn a_new_take_given_a_freed_number_is_not_finished_by_the_old_takes_render() {
    let capture = Scratch::new("take_cleanup_new_take_freed_number");
    let folder = capture.join("X");
    let out = rendered(&capture, "X_take0001_all_ab12.mp4");
    let mut meta = take_meta::SessionMeta::new(String::new(), 0);
    meta.renders = vec![attempt("all", 1_000_000, RenderOutcome::Finished, &out)];
    std::fs::create_dir_all(&folder).unwrap();
    take_meta::write(&folder, &meta).unwrap();
    take_recorded_at(&folder.join("take0000"), 500_000);
    let new = folder.join("take0001");
    take_recorded_at(&new, 2_000_000);

    assert!(!found_in(&capture).contains(&new), "never rendered");
    assert_eq!(
        kept_after_finish(&new, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

fn attempt_of_take_at(started: u64, take_recorded: u64, output: &str) -> RenderAttempt {
    RenderAttempt {
        take_recorded_unix_ms: Some(take_recorded),
        ..attempt("all", started, RenderOutcome::Finished, output)
    }
}

/// #2365 (review finding 1): on a network share whose clock runs ahead of
/// the PC's, a take's files can read later than its own render's start. The
/// render stored the take's time as it started, which still matches, so it
/// counts.
#[test]
fn a_render_started_before_its_takes_file_time_counts_by_its_stored_time() {
    let capture = Scratch::new("take_cleanup_stored_time_skewed");
    let folder = capture.join("X");
    let out = rendered(&capture, "X_take0000_all_ab12.mp4");
    let mut meta = take_meta::SessionMeta::new(String::new(), 0);
    meta.renders = vec![attempt_of_take_at(1_999_000, 2_000_000, &out)];
    std::fs::create_dir_all(&folder).unwrap();
    take_meta::write(&folder, &meta).unwrap();
    let take = folder.join("take0000");
    take_recorded_at(&take, 2_000_000);

    assert_eq!(found_in(&capture), vec![take.clone()]);
    assert_eq!(kept_after_finish(&take, in_place), None);
}

/// #2365 (review finding 2): a different, older take moved by hand into the
/// folder of a rendered and cleaned-up take (its record kept in app data)
/// tells another recorded time than the render stored, so it is not
/// finished by it. A copy of the take that was rendered tells the same time,
/// so it still is.
#[test]
fn another_take_moved_where_a_cleaned_up_one_was_is_not_finished_by_its_render() {
    let capture = Scratch::new("take_cleanup_moved_in_take");
    let store = Scratch::new("take_cleanup_moved_in_store");
    crate::hlcr::take_record::use_store_for_test(store.path());
    let folder = capture.join("X");
    let out = rendered(&capture, "X_take0000_all_ab12.mp4");
    let mut meta = take_meta::SessionMeta::new(String::new(), 0);
    meta.renders = vec![attempt_of_take_at(1_000_000, 900_000, &out)];
    crate::hlcr::take_record::keep(&folder, &meta).unwrap();
    let take = folder.join("take0000");
    take_recorded_at(&take, 500_000);

    assert!(found_in(&capture).is_empty(), "never rendered");
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );

    recorded_at(&take, 900_000);
    assert_eq!(found_in(&capture), vec![take.clone()], "the rendered take");
    assert_eq!(kept_after_finish(&take, in_place), None);
}

/// #2365: a take copied in Explorer keeps its files' modified times, so a
/// render that started after it was recorded still finishes the copy.
#[test]
fn a_copied_take_still_reads_its_render() {
    let capture = Scratch::new("take_cleanup_copied_take");
    let folder = capture.join("X");
    let out = rendered(&capture, "X_take0000_all_ab12.mp4");
    let mut meta = take_meta::SessionMeta::new(String::new(), 0);
    meta.renders = vec![attempt("all", 1_000_000, RenderOutcome::Finished, &out)];
    std::fs::create_dir_all(&folder).unwrap();
    take_meta::write(&folder, &meta).unwrap();
    let take = folder.join("take0000");
    take_recorded_at(&take, 500_000);

    assert_eq!(found_in(&capture), vec![take.clone()]);
    assert_eq!(kept_after_finish(&take, in_place), None);
}

/// A take recorded at 0 in `X/take0000`, with `history` in `X`, each attempt
/// saved under the take's name (#2316): one saved without it only holds the
/// take back, and never stands in for another.
fn take_at_zero_with(capture: &Scratch, history: Vec<RenderAttempt>) -> PathBuf {
    let folder = capture.join("X");
    let mut meta = take_meta::SessionMeta::new(String::new(), 0);
    meta.renders = history.into_iter().map(|a| named("take0000", a)).collect();
    std::fs::create_dir_all(&folder).unwrap();
    take_meta::write(&folder, &meta).unwrap();
    let take = folder.join("take0000");
    take_recorded_at(&take, 0);
    take
}

fn failed_of_take_at(started: u64, take_recorded: u64) -> RenderAttempt {
    RenderAttempt {
        take_recorded_unix_ms: Some(take_recorded),
        ..attempt("all", started, RenderOutcome::Failed, "")
    }
}

/// #2365 (review r2, finding 1): the take's newest render failed, and its
/// stored time doesn't match the files now (FAT32 across two time-zone
/// changes). An older finished render whose stored time matches doesn't
/// stand in for it: the newest attempt decides (#438), so the take is kept.
#[test]
fn an_older_matching_render_does_not_stand_in_for_a_newer_turned_down_one() {
    let capture = Scratch::new("take_cleanup_turned_down_newest");
    let out = rendered(&capture, "X_take0000_all_ab12.mp4");
    let take = take_at_zero_with(
        &capture,
        vec![
            attempt_of_take_at(1_000, 0, &out),
            failed_of_take_at(3_000, 3_600_000),
        ],
    );

    assert!(found_in(&capture).is_empty(), "its newest render failed");
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2365 (review r2, finding 1): the same with an older build's failed
/// attempt between them; dropping it must not bring the older finished
/// render back as the stream's last.
#[test]
fn an_older_builds_attempt_between_does_not_bring_an_older_render_back() {
    let capture = Scratch::new("take_cleanup_turned_down_between");
    let out = rendered(&capture, "X_take0000_all_ab12.mp4");
    let take = take_at_zero_with(
        &capture,
        vec![
            attempt_of_take_at(1_000, 0, &out),
            attempt("all", 2_000, RenderOutcome::Failed, ""),
            failed_of_take_at(3_000, 3_600_000),
        ],
    );

    assert!(found_in(&capture).is_empty(), "its newest render failed");
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2365 (review r2, finding 2): an older build's finished render, before a
/// finished one whose stored time doesn't match, doesn't count for cleanup
/// either, so the take is kept (the scan may still show it Finished).
#[test]
fn an_older_builds_render_before_a_turned_down_one_keeps_the_take() {
    let capture = Scratch::new("take_cleanup_turned_down_finished");
    let old = rendered(&capture, "X_take0000_all_ab12.mp4");
    let other = rendered(&capture, "X_take0000_all_cd34.mp4");
    let take = take_at_zero_with(
        &capture,
        vec![
            attempt("all", 1_000, RenderOutcome::Finished, &old),
            attempt_of_take_at(3_000, 3_600_000, &other),
        ],
    );

    assert!(
        found_in(&capture).is_empty(),
        "no render of this take counts"
    );
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

#[test]
fn only_finished_idle_takes_are_found_oldest_first() {
    let capture = Scratch::new("take_cleanup_scan");
    let a = rendered(&capture, "a.mov");
    let b = rendered(&capture, "b.mov");
    let newer = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 200, RenderOutcome::Finished, &a)],
    );
    let older = take_with_history(
        &capture,
        "chain_01_b1",
        vec![attempt("all", 100, RenderOutcome::Finished, &b)],
    );
    take_with_history(
        &capture,
        "chain_01_b2",
        vec![attempt("all", 50, RenderOutcome::Failed, "")],
    );
    take_with_history(&capture, "chain_01_b3", Vec::new());
    let gone = capture.join("exports").join("missing.mov");
    take_with_history(
        &capture,
        "chain_01_b4",
        vec![attempt(
            "all",
            10,
            RenderOutcome::Finished,
            &gone.to_string_lossy(),
        )],
    );
    let dirs = vec![capture.path().to_path_buf()];

    let found = finished_takes(&dirs, &HashSet::new());
    let folders: Vec<_> = found.iter().map(|t| t.take_folder.clone()).collect();
    assert_eq!(folders, vec![older.clone(), newer.clone()]);

    let busy = HashSet::from([folder_key(&older.to_string_lossy())]);
    let found = finished_takes(&dirs, &busy);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].take_folder, newer);
}

/// #2316: of takes HLAE recorded side by side in one folder, sharing its
/// history file, only the one rendered is finished; the others never go.
#[test]
fn of_takes_side_by_side_only_the_rendered_one_is_finished() {
    let capture = Scratch::new("take_cleanup_side_by_side");
    let folder = capture.join("movies");
    let takes: Vec<PathBuf> = (0..2).map(|i| folder.join(format!("take000{i}"))).collect();
    for take in &takes {
        recorded_take(take);
    }
    let out = rendered(&capture, "movies_take0001_all_ab12.mp4");
    let started = attempt("all", 100, RenderOutcome::Started, "");
    take_meta::record_render_start(&takes[1], &started).unwrap();
    take_meta::record_render_end(
        &takes[1],
        &RenderAttempt {
            outcome: RenderOutcome::Finished,
            output_path: out.clone(),
            output_size_bytes: None,
            error: None,
            ..attempt("all", 100, RenderOutcome::Finished, "")
        },
    )
    .unwrap();

    assert_eq!(
        kept_after_finish(&takes[0], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
    assert_eq!(kept_after_finish(&takes[1], in_place), None);
    let found: Vec<_> = finished_takes(&[capture.path().to_path_buf()], &HashSet::new())
        .into_iter()
        .map(|t| t.take_folder)
        .collect();
    assert_eq!(found, vec![takes[1].clone()]);
}

/// #2316 with #2365: takes recorded side by side a minute apart share one
/// history, and each render in it stores its own take's time. A render of
/// take0001, which carries another time than take0000's files, is no sign that
/// take0000 was recorded over, so both rendered takes are finished.
#[test]
fn takes_side_by_side_recorded_apart_are_each_finished_by_their_own_render() {
    let capture = Scratch::new("take_cleanup_side_by_side_times");
    let (_folder, takes) = two_takes_side_by_side(&capture);
    for (i, take) in (0u64..).zip(&takes) {
        recorded_at(take, 1_000_000 + i * 60_000);
        let started = 2_000_000 + i * 60_000;
        let out = rendered(&capture, &format!("movies_take000{i}_all_ab12.mp4"));
        let attempt = attempt("all", started, RenderOutcome::Started, "");
        take_meta::record_render_start(take, &attempt).unwrap();
        take_meta::record_render_end(
            take,
            &RenderAttempt {
                outcome: RenderOutcome::Finished,
                output_path: out.clone(),
                ..attempt
            },
        )
        .unwrap();
    }

    let mut finished = found(&capture);
    finished.sort();
    assert_eq!(finished, takes);
    for take in &takes {
        assert_eq!(
            kept_after_finish(take, in_place),
            None,
            "{}",
            take.display()
        );
    }
}

/// Two takes HLAE recorded side by side in `movies` (#2316), each with a
/// frame and a sound; the file they share goes in `movies`.
fn two_takes_side_by_side(capture: &Scratch) -> (PathBuf, Vec<PathBuf>) {
    let folder = capture.join("movies");
    let takes: Vec<PathBuf> = (0..2).map(|i| folder.join(format!("take000{i}"))).collect();
    for take in &takes {
        recorded_take(take);
    }
    (folder, takes)
}

/// Saves `renders` as the shared file's history, as a build before #2316
/// wrote it.
fn save_history(folder: &Path, renders: Vec<RenderAttempt>) {
    let mut meta = take_meta::SessionMeta::new(String::new(), 0);
    meta.renders = renders;
    take_meta::write(folder, &meta).unwrap();
}

fn found(capture: &Scratch) -> Vec<PathBuf> {
    finished_takes(&[capture.path().to_path_buf()], &HashSet::new())
        .into_iter()
        .map(|t| t.take_folder)
        .collect()
}

/// #2316: a render saved before take names, named for take0001, finishes
/// take0001. Cleanup deletes take0001 without the shared file, which then
/// sits beside take0000 alone, and the next pass must not count that
/// render as take0000's: take0000 was never rendered.
#[test]
fn a_render_named_for_a_take_never_finishes_the_take_left_beside_it() {
    let capture = Scratch::new("take_cleanup_unnamed_two_passes");
    let (folder, takes) = two_takes_side_by_side(&capture);
    let out = rendered(&capture, "movies_take0001_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );
    assert_eq!(found(&capture), vec![takes[1].clone()]);

    std::fs::remove_dir_all(&takes[1]).unwrap();
    assert!(folder.join(take_meta::TAKE_FILE).is_file());

    assert!(found(&capture).is_empty(), "take0000 was never rendered");
    assert_eq!(
        kept_after_finish(&takes[0], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2316: the same when the user moves the rendered take out of the folder.
#[test]
fn a_render_named_for_a_moved_take_never_finishes_the_one_left() {
    let capture = Scratch::new("take_cleanup_unnamed_moved");
    let (folder, takes) = two_takes_side_by_side(&capture);
    let out = rendered(&capture, "movies_take0001_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );
    let elsewhere = capture.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::rename(&takes[1], elsewhere.join("take0001")).unwrap();

    assert!(found(&capture).is_empty());
    assert_eq!(
        kept_after_finish(&takes[0], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2316: a build before take names reads the file and drops every name
/// when it rewrites it; each render still goes by its video's name, so
/// take0000 never reads as finished, before or after take0001 goes.
#[test]
fn an_older_build_dropping_the_names_finishes_no_other_take() {
    let capture = Scratch::new("take_cleanup_names_dropped");
    let (folder, takes) = two_takes_side_by_side(&capture);
    let out = rendered(&capture, "movies_take0001_all_ab12.mp4");
    take_meta::record_render_start(&takes[1], &attempt("all", 100, RenderOutcome::Started, ""))
        .unwrap();
    take_meta::record_render_end(
        &takes[1],
        &RenderAttempt {
            outcome: RenderOutcome::Finished,
            output_path: out.clone(),
            output_size_bytes: None,
            error: None,
            ..attempt("all", 100, RenderOutcome::Finished, "")
        },
    )
    .unwrap();
    let file = folder.join(take_meta::TAKE_FILE);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for render in json["renders"].as_array_mut().unwrap() {
        assert!(render.as_object_mut().unwrap().remove("take").is_some());
    }
    std::fs::write(&file, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

    assert_eq!(found(&capture), vec![takes[1].clone()]);
    std::fs::remove_dir_all(&takes[1]).unwrap();
    assert!(found(&capture).is_empty());
    assert_eq!(
        kept_after_finish(&takes[0], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2316: beside other takes, a failed Retry saved without a take's name
/// has no video to say whose it was. It may be take0001's, newer than its
/// finished render, so take0001 is not counted finished; one older than
/// that render holds nothing back.
#[test]
fn an_attempt_no_take_owns_keeps_a_take_while_it_is_the_newest() {
    let capture = Scratch::new("take_cleanup_unclaimed");
    let (folder, takes) = two_takes_side_by_side(&capture);
    let out = rendered(&capture, "movies_take0001_all_ab12.mp4");
    save_history(
        &folder,
        vec![
            attempt("all", 100, RenderOutcome::Finished, &out),
            attempt("all", 200, RenderOutcome::Failed, ""),
        ],
    );
    assert_eq!(
        kept_after_finish(&takes[1], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
    assert!(found(&capture).is_empty());

    save_history(
        &folder,
        vec![
            attempt("all", 50, RenderOutcome::Cancelled, ""),
            attempt("all", 100, RenderOutcome::Finished, &out),
        ],
    );
    assert_eq!(kept_after_finish(&takes[1], in_place), None);
    assert_eq!(found(&capture), vec![takes[1].clone()]);

    // Started in the same millisecond as the take's finished render: it
    // may still be a later Retry.
    save_history(
        &folder,
        vec![
            attempt("all", 100, RenderOutcome::Finished, &out),
            attempt("all", 100, RenderOutcome::Failed, ""),
        ],
    );
    assert_eq!(
        kept_after_finish(&takes[1], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
    assert!(found(&capture).is_empty());
}

/// Saved as the current build saves it: under the take's name.
fn named(take: &str, a: RenderAttempt) -> RenderAttempt {
    RenderAttempt {
        take: Some(take.to_string()),
        ..a
    }
}

/// #2316: a build before take names rendered take0001 under its clip name
/// (Studio's name for a captured highlight), which names no take, so
/// beside take0000 it is neither's. A Retry of take0001 on this build
/// finishes it and cleanup removes it; take0000, left alone with the old
/// render, must never read as finished by it: it was never rendered.
#[test]
fn an_old_clip_named_render_never_finishes_the_take_left_after_a_retry() {
    let capture = Scratch::new("take_cleanup_clip_named_retry");
    let (folder, takes) = two_takes_side_by_side(&capture);
    let old = rendered(&capture, "m00cat 3k.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &old)],
    );
    assert!(found(&capture).is_empty(), "the old render is neither's");

    let retry = rendered(&capture, "m00cat 3k (1).mp4");
    take_meta::record_render_start(&takes[1], &attempt("all", 200, RenderOutcome::Started, ""))
        .unwrap();
    take_meta::record_render_end(
        &takes[1],
        &RenderAttempt {
            outcome: RenderOutcome::Finished,
            output_path: retry.clone(),
            output_size_bytes: None,
            error: None,
            ..attempt("all", 200, RenderOutcome::Finished, "")
        },
    )
    .unwrap();
    assert_eq!(found(&capture), vec![takes[1].clone()]);
    assert_eq!(kept_after_finish(&takes[1], in_place), None);

    std::fs::remove_dir_all(&takes[1]).unwrap();
    assert!(found(&capture).is_empty(), "take0000 was never rendered");
    assert_eq!(
        kept_after_finish(&takes[0], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
    assert!(takes[0].join("sound.wav").is_file());
    let rows = take_meta::read_history(&takes[0]);
    assert_eq!(rows.len(), 1, "its rows still show the old render");
}

/// #2316: the same old clip-named render, and take0001 deleted or moved in
/// Explorer instead: take0000, left alone with it, is never finished.
#[test]
fn an_old_clip_named_render_never_finishes_the_take_left_by_hand() {
    for moved in [false, true] {
        let capture = Scratch::new(format_args!("take_cleanup_clip_named_hand_{moved}"));
        let (folder, takes) = two_takes_side_by_side(&capture);
        let old = rendered(&capture, "m00cat 3k.mp4");
        save_history(
            &folder,
            vec![attempt("all", 100, RenderOutcome::Finished, &old)],
        );
        if moved {
            let elsewhere = capture.join("elsewhere");
            std::fs::create_dir_all(&elsewhere).unwrap();
            std::fs::rename(&takes[1], elsewhere.join("take0001")).unwrap();
        } else {
            std::fs::remove_dir_all(&takes[1]).unwrap();
        }

        assert!(found(&capture).is_empty(), "moved: {moved}");
        assert_eq!(
            kept_after_finish(&takes[0], in_place),
            Some(KeptAfterFinish::Unfinished),
            "moved: {moved}"
        );
    }
}

/// #2316: take0001 rendered under its clip name on this build, then a
/// build before take names rewrites the file and drops the name; once
/// take0001 goes, take0000 is never finished by that render.
#[test]
fn an_older_build_dropping_a_clip_named_renders_name_finishes_no_other_take() {
    let capture = Scratch::new("take_cleanup_clip_named_dropped");
    let (folder, takes) = two_takes_side_by_side(&capture);
    let out = rendered(&capture, "m00cat 3k.mp4");
    save_history(
        &folder,
        vec![named(
            "take0001",
            attempt("all", 100, RenderOutcome::Finished, &out),
        )],
    );
    assert_eq!(found(&capture), vec![takes[1].clone()]);

    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );
    assert!(
        found(&capture).is_empty(),
        "neither's once the name is gone"
    );
    std::fs::remove_dir_all(&takes[1]).unwrap();
    assert!(found(&capture).is_empty());
    assert_eq!(
        kept_after_finish(&takes[0], in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2316: a take alone in its block, rendered before take names under its
/// clip name, is no longer cleaned by itself: it stays until deleted or
/// rendered again. Rendered again, it goes.
#[test]
fn a_lone_take_rendered_before_take_names_stays_until_rendered_again() {
    let capture = Scratch::new("take_cleanup_lone_old");
    let take = capture
        .join("session_x")
        .join("chain_01_b0")
        .join("take0000");
    recorded_take(&take);
    let old = rendered(&capture, "m00cat 3k.mp4");
    save_history(
        take.parent().unwrap(),
        vec![attempt("all", 100, RenderOutcome::Finished, &old)],
    );
    assert!(found(&capture).is_empty());
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );

    let again = rendered(&capture, "m00cat 3k (1).mp4");
    take_meta::record_render_start(&take, &attempt("all", 200, RenderOutcome::Started, ""))
        .unwrap();
    take_meta::record_render_end(
        &take,
        &RenderAttempt {
            outcome: RenderOutcome::Finished,
            output_path: again.clone(),
            output_size_bytes: None,
            error: None,
            ..attempt("all", 200, RenderOutcome::Finished, "")
        },
    )
    .unwrap();
    assert_eq!(found(&capture), vec![take.clone()]);
    assert_eq!(kept_after_finish(&take, in_place), None);
}

/// #2316: a take recorded by hand two folders below a record
/// (`movies/clips/take0000`) beside Studio's take of the same name
/// (`movies/take0000`): a render saved before take names, named for
/// `movies/take0000`, finishes that take only.
#[test]
fn a_take_two_folders_down_is_never_finished_by_a_same_named_takes_render() {
    let capture = Scratch::new("take_cleanup_two_down");
    let folder = capture.join("movies");
    let near = folder.join("take0000");
    let far = folder.join("clips").join("take0000");
    for take in [&near, &far] {
        recorded_take(take);
    }
    let out = rendered(&capture, "movies_take0000_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );

    assert_eq!(found(&capture), vec![near.clone()]);
    assert_eq!(
        kept_after_finish(&far, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// A frame-sequence take with a sound at `take`, recorded before every
/// attempt the tests give it (at 0).
fn recorded_take(take: &Path) {
    take_recorded_at(take, 0);
}

/// #2316 review: a take renamed by hand to a name that starts with the
/// take beside it (`take0000_old` beside `take0000`). A render of
/// `take0000_old` saved before take names starts with `take0000_` too, and
/// finishes `take0000_old` only: `take0000` was never rendered.
#[test]
fn a_render_of_a_take_named_like_another_plus_more_never_finishes_the_other() {
    let capture = Scratch::new("take_cleanup_name_starts_another");
    let folder = capture.join("movies");
    let take = folder.join("take0000");
    let old = folder.join("take0000_old");
    recorded_take(&take);
    recorded_take(&old);
    let out = rendered(&capture, "movies_take0000_old_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );

    assert_eq!(found(&capture), vec![old.clone()]);
    assert_eq!(kept_after_finish(&old, in_place), None);
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2316 review: a record in `A` with a take in it and a folder `A` in it
/// holding a take of the same name (`A/take0000`, `A/A/take0000`): Studio's
/// default name is `A_take0000_...` for both, so a render saved before take
/// names finishes neither.
#[test]
fn a_default_name_two_takes_share_finishes_neither() {
    let capture = Scratch::new("take_cleanup_folder_in_its_namesake");
    let folder = capture.join("A");
    let near = folder.join("take0000");
    let far = folder.join("A").join("take0000");
    recorded_take(&near);
    recorded_take(&far);
    let out = rendered(&capture, "A_take0000_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );

    assert!(found(&capture).is_empty(), "either may be the one rendered");
    for take in [&near, &far] {
        assert_eq!(
            kept_after_finish(take, in_place),
            Some(KeptAfterFinish::Unfinished)
        );
    }
}

/// #2316 review: as above with an `old.wav` in `take0000` too. Studio
/// renders `take0000` with its `sound.wav`, so the render of `take0000_old`
/// still finishes `take0000_old` only.
#[test]
fn a_render_of_a_take_named_like_another_plus_a_wav_of_the_other_never_finishes_it() {
    let capture = Scratch::new("take_cleanup_name_starts_another_wav");
    let folder = capture.join("movies");
    let take = folder.join("take0000");
    let old = folder.join("take0000_old");
    recorded_take(&take);
    std::fs::write(take.join("old.wav"), vec![0u8; 100]).unwrap();
    recorded_take(&old);
    let out = rendered(&capture, "movies_take0000_old_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );

    assert_eq!(found(&capture), vec![old.clone()]);
    assert_eq!(kept_after_finish(&old, in_place), None);
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Unfinished)
    );
}

/// #2316 review: once `A/A` is deleted or moved, nothing on disk tells
/// `A/take0000`'s render from `A/A/take0000`'s, so a render saved before
/// take names with the name both shared finishes `A/take0000` again. This
/// pins that, as `docs/features.md` says ("while that folder is there").
#[test]
fn a_default_name_two_takes_shared_counts_again_once_the_other_folder_is_gone() {
    let capture = Scratch::new("take_cleanup_namesake_folder_gone");
    let folder = capture.join("A");
    let near = folder.join("take0000");
    recorded_take(&near);
    recorded_take(&folder.join("A").join("take0000"));
    let out = rendered(&capture, "A_take0000_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );
    assert!(found(&capture).is_empty(), "while A/A is there");

    std::fs::remove_dir_all(folder.join("A")).unwrap();
    assert_eq!(found(&capture), vec![near.clone()]);
    assert_eq!(kept_after_finish(&near, in_place), None);
}

/// #2316 review: a folder in the record named like it but holding no take
/// of the take's name (`movies/movies`, no `take0000` in it) shares no
/// default name with the take, so the take's render still finishes it.
#[test]
fn a_plain_folder_named_like_the_record_leaves_the_takes_render_its_own() {
    let capture = Scratch::new("take_cleanup_plain_namesake_folder");
    let folder = capture.join("movies");
    let take = folder.join("take0000");
    recorded_take(&take);
    std::fs::create_dir_all(folder.join("movies")).unwrap();
    let out = rendered(&capture, "movies_take0000_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );

    assert_eq!(found(&capture), vec![take.clone()]);
    assert_eq!(kept_after_finish(&take, in_place), None);
}

/// #2316 review: a take folder named exactly like its record folder is
/// never its own namesake. A record in `all` with the take `all/all`,
/// which holds its stream folder `all`: the take's render, saved before
/// take names as `all_all_all_...`, finishes it.
#[test]
fn a_take_named_like_its_record_folder_is_finished_by_its_own_render() {
    let capture = Scratch::new("take_cleanup_take_named_like_record");
    let folder = capture.join("all");
    let take = folder.join("all");
    recorded_take(&take);
    let out = rendered(&capture, "all_all_all_ab12.mp4");
    save_history(
        &folder,
        vec![attempt("all", 100, RenderOutcome::Finished, &out)],
    );

    assert_eq!(found(&capture), vec![take.clone()]);
    assert_eq!(kept_after_finish(&take, in_place), None);
}

/// A partial OBS take (#2110) rendered by hand is finished by its history,
/// and still never goes by itself: not after its clip finished, not to make
/// room. A whole take beside it does.
#[test]
fn a_partial_obs_take_is_kept_however_its_render_went() {
    use crate::obs::take_state::{self, ObsTakeState, PartialTake};
    let capture = Scratch::new("take_cleanup_partial");
    let a = rendered(&capture, "a.mov");
    let b = rendered(&capture, "b.mov");
    let c = rendered(&capture, "c.mov");
    let finished = |out: &str| vec![attempt("all", 100, RenderOutcome::Finished, out)];
    let salvaged = take_with_history(&capture, "chain_01_b0", finished(&a));
    let late = take_with_history(&capture, "chain_01_b1", finished(&b));
    let whole = take_with_history(&capture, "chain_01_b2", finished(&c));
    let unrendered = take_with_history(&capture, "chain_01_b3", Vec::new());
    let d = rendered(&capture, "d.mov");
    let not_stopped = take_with_history(&capture, "chain_01_b4", finished(&d));
    take_state::save(
        not_stopped.parent().unwrap(),
        ObsTakeState {
            recording: true,
            ..ObsTakeState::default()
        },
    );
    take_state::save(
        salvaged.parent().unwrap(),
        ObsTakeState {
            salvaged: true,
            ..ObsTakeState::default()
        },
    );
    take_state::save(
        late.parent().unwrap(),
        ObsTakeState {
            started_late_ms: Some(605),
            ..ObsTakeState::default()
        },
    );

    assert_eq!(
        kept_after_finish(&salvaged, in_place),
        Some(KeptAfterFinish::Partial(PartialTake::Salvaged))
    );
    assert_eq!(
        kept_after_finish(&late, in_place),
        Some(KeptAfterFinish::Partial(PartialTake::StartedLate {
            ms: 605
        }))
    );
    assert_eq!(
        kept_after_finish(&not_stopped, in_place),
        Some(KeptAfterFinish::Partial(PartialTake::NotStopped))
    );
    assert_eq!(kept_after_finish(&whole, in_place), None);
    assert_eq!(
        kept_after_finish(&unrendered, in_place),
        Some(KeptAfterFinish::Unfinished)
    );

    let dirs = vec![capture.path().to_path_buf()];
    let found: Vec<_> = finished_takes(&dirs, &HashSet::new())
        .into_iter()
        .map(|t| t.take_folder)
        .collect();
    assert_eq!(found, vec![whole]);
}

/// Review of #2114: making room never picks a partial take. With only a
/// partial take finished on the short drive nothing is chosen; with a whole
/// one beside it, only the whole one goes.
#[test]
fn making_room_passes_over_a_partial_take() {
    use crate::obs::take_state::{self, ObsTakeState};
    let capture = Scratch::new("take_cleanup_plan_partial");
    let a = rendered(&capture, "a.mov");
    let partial = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    take_state::save(
        partial.parent().unwrap(),
        ObsTakeState {
            salvaged: true,
            ..ObsTakeState::default()
        },
    );
    let dirs = vec![capture.path().to_path_buf()];
    let plan = plan_room(
        &need(&capture, 1000),
        &dirs,
        &TakesAside::default(),
        |_| Some(500),
        |_| {},
    );
    assert!(
        matches!(plan, RoomPlan::Short { .. }),
        "the partial take is not room: {plan:?}"
    );

    let b = rendered(&capture, "b.mov");
    let whole = take_with_history(
        &capture,
        "chain_01_b1",
        vec![attempt("all", 200, RenderOutcome::Finished, &b)],
    );
    let plan = plan_room(
        &need(&capture, 1000),
        &dirs,
        &TakesAside::default(),
        |_| Some(500),
        |_| {},
    );
    let RoomPlan::Delete(chosen) = plan else {
        panic!("expected the whole take to go, got {plan:?}");
    };
    let folders: Vec<_> = chosen.iter().map(|d| d.take_folder.clone()).collect();
    assert_eq!(folders, vec![whole]);
}

/// A HUD pair's take holds both halves on disk, so both must be finished
/// even when the Render tab only listed the main row.
#[test]
fn a_takes_streams_are_read_from_its_folder() {
    let capture = Scratch::new("take_cleanup_streams_on_disk");
    let take = take_with_history(&capture, "chain_01_b0", Vec::new());
    assert_eq!(streams_on_disk(&take), streams(&["all"]));
    for stream in ["hudcolor", "hudalpha"] {
        std::fs::create_dir_all(take.join(stream)).unwrap();
        std::fs::write(take.join(stream).join("00000.bmp"), b"b").unwrap();
    }
    let on_disk = streams_on_disk(&take);
    assert_eq!(on_disk, streams(&["all", "hud:hudcolor"]));
    let a = rendered(&capture, "a.mov");
    let main_only = vec![attempt("all", 10, RenderOutcome::Finished, &a)];
    assert_eq!(
        finished_at(&main_only, &on_disk, in_place),
        None,
        "the HUD half was never rendered"
    );
}

fn need(capture: &Scratch, needed: u64) -> SpaceNeed {
    SpaceNeed {
        targets: vec![capture.path().to_path_buf()],
        pieces: vec![needed],
        fallback_pieces: None,
        headroom_bytes: 0,
    }
}

/// A long render asks room for its segments and clip together, else for the
/// clip alone (#1451): with no deletion making room for both, the cleanup
/// makes room for the clip, as it did before segments.
#[test]
fn room_too_short_for_the_segments_is_made_for_the_clip_alone() {
    let capture = Scratch::new("take_cleanup_plan_fallback");
    let a = rendered(&capture, "a.mov");
    let oldest = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let dirs = vec![capture.path().to_path_buf()];
    let with_fallback = |peak: u64, one_piece: u64| SpaceNeed {
        pieces: vec![peak],
        fallback_pieces: Some(vec![one_piece]),
        ..need(&capture, peak)
    };
    // 500 free plus the one take's 1000 is 1500: short of 2400, enough for 1200.
    let plan = plan_room(
        &with_fallback(2400, 1200),
        &dirs,
        &TakesAside::default(),
        |_| Some(500),
        |_| {},
    );
    let RoomPlan::Delete(chosen) = plan else {
        panic!("expected deletions for the clip alone, got {plan:?}");
    };
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].take_folder, oldest);
    // Room for the clip already: nothing is deleted just for segments that
    // can't fit anyway.
    assert!(matches!(
        plan_room(
            &with_fallback(2400, 400),
            &dirs,
            &TakesAside::default(),
            |_| Some(500),
            |_| {}
        ),
        RoomPlan::OnlyFallbackFits
    ));
    // Short even for the clip: Short, as before.
    assert!(matches!(
        plan_room(
            &with_fallback(4000, 2000),
            &dirs,
            &TakesAside::default(),
            |_| Some(500),
            |_| {}
        ),
        RoomPlan::Short { .. }
    ));
}

/// Each test take is 1000 bytes on disk (a 100-byte wav, a 900-byte frame).
const TAKE_BYTES: u64 = 1000;

/// What deleting a test take frees: the take and, since its block folder
/// goes whole (#1527), the history file beside it.
fn freed_by(take: &Path) -> u64 {
    let history = take.parent().unwrap().join(take_meta::TAKE_FILE);
    TAKE_BYTES + std::fs::metadata(history).unwrap().len()
}

#[test]
fn room_is_made_by_the_oldest_finished_takes_only_as_far_as_needed() {
    let capture = Scratch::new("take_cleanup_plan");
    let a = rendered(&capture, "a.mov");
    let b = rendered(&capture, "b.mov");
    let c = rendered(&capture, "c.mov");
    take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 300, RenderOutcome::Finished, &a)],
    );
    let oldest = take_with_history(
        &capture,
        "chain_01_b1",
        vec![attempt("all", 100, RenderOutcome::Finished, &b)],
    );
    let second = take_with_history(
        &capture,
        "chain_01_b2",
        vec![attempt("all", 200, RenderOutcome::Finished, &c)],
    );
    let dirs = vec![capture.path().to_path_buf()];

    // 500 free, 2000 needed: the two oldest takes (2000 bytes) bring it to 2500.
    let plan = plan_room(
        &need(&capture, 2000),
        &dirs,
        &TakesAside::default(),
        |_| Some(500),
        |_| {},
    );
    let RoomPlan::Delete(chosen) = plan else {
        panic!("expected deletions, got {plan:?}");
    };
    let folders: Vec<_> = chosen.iter().map(|d| d.take_folder.clone()).collect();
    assert_eq!(folders, vec![oldest, second]);
    assert!(
        chosen
            .iter()
            .all(|d| d.size_bytes == freed_by(&d.take_folder))
    );
}

/// #1988: the oldest finished take's delete failed lately (a player has its
/// file open), so the plan goes on to the takes behind it instead of picking
/// it again.
#[test]
fn a_take_whose_delete_failed_lately_is_planned_after_the_takes_behind_it() {
    let capture = Scratch::new("take_cleanup_plan_failed_last");
    let a = rendered(&capture, "a.mov");
    let b = rendered(&capture, "b.mov");
    let c = rendered(&capture, "c.mov");
    let oldest = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let second = take_with_history(
        &capture,
        "chain_01_b1",
        vec![attempt("all", 200, RenderOutcome::Finished, &b)],
    );
    let third = take_with_history(
        &capture,
        "chain_01_b2",
        vec![attempt("all", 300, RenderOutcome::Finished, &c)],
    );
    let dirs = vec![capture.path().to_path_buf()];
    let aside = TakesAside {
        failed_lately: HashSet::from([folder_key(&oldest.to_string_lossy())]),
        ..TakesAside::default()
    };
    // 500 free, 2000 needed: two takes make it.
    let plan = plan_room(&need(&capture, 2000), &dirs, &aside, |_| Some(500), |_| {});
    let RoomPlan::Delete(chosen) = plan else {
        panic!("expected deletions, got {plan:?}");
    };
    let folders: Vec<_> = chosen.iter().map(|d| d.take_folder.clone()).collect();
    assert_eq!(folders, vec![second, third]);
}

/// A take whose delete failed lately is still planned, last, when the takes
/// behind it can't make the room alone: its file may be closed by now.
#[test]
fn a_take_whose_delete_failed_lately_is_planned_last_when_it_is_needed() {
    let capture = Scratch::new("take_cleanup_plan_failed_needed");
    let a = rendered(&capture, "a.mov");
    let b = rendered(&capture, "b.mov");
    let oldest = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let second = take_with_history(
        &capture,
        "chain_01_b1",
        vec![attempt("all", 200, RenderOutcome::Finished, &b)],
    );
    let dirs = vec![capture.path().to_path_buf()];
    let aside = TakesAside {
        failed_lately: HashSet::from([folder_key(&oldest.to_string_lossy())]),
        ..TakesAside::default()
    };
    let plan = plan_room(&need(&capture, 2000), &dirs, &aside, |_| Some(500), |_| {});
    let RoomPlan::Delete(chosen) = plan else {
        panic!("expected deletions, got {plan:?}");
    };
    let folders: Vec<_> = chosen.iter().map(|d| d.take_folder.clone()).collect();
    assert_eq!(folders, vec![second, oldest]);
}

/// A failed delete is said once while it keeps failing, however the folder is
/// spelled, and is forgotten a minute after its latest failure.
#[test]
fn a_failed_delete_counts_as_lately_for_a_minute_after_its_last_failure() {
    let mut failed = FailedDeletes::new();
    let start = Instant::now();
    assert!(failed.note(Path::new("E:/caps/s/b0/take0000"), start));
    let later = start + Duration::from_secs(50);
    assert!(!failed.note(Path::new(r"e:\CAPS\s\b0\take0000"), later));
    let key = folder_key("E:/caps/s/b0/take0000");
    assert_eq!(
        failed.lately(start + FAILED_TRIED_LAST_FOR),
        HashSet::from([key.clone()]),
        "counted from its latest failure"
    );
    assert!(failed.lately(later + FAILED_TRIED_LAST_FOR).is_empty());
    assert!(failed.note(
        Path::new("E:/caps/s/b0/take0000"),
        later + FAILED_TRIED_LAST_FOR
    ));
}

#[test]
fn nothing_is_planned_when_there_is_room_or_free_space_is_unknown() {
    let capture = Scratch::new("take_cleanup_plan_enough");
    let a = rendered(&capture, "a.mov");
    take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let dirs = vec![capture.path().to_path_buf()];
    assert!(matches!(
        plan_room(
            &need(&capture, 100),
            &dirs,
            &TakesAside::default(),
            |_| Some(100),
            |_| {}
        ),
        RoomPlan::Enough
    ));
    assert!(matches!(
        plan_room(
            &need(&capture, 100),
            &dirs,
            &TakesAside::default(),
            |_| None,
            |_| {}
        ),
        RoomPlan::Unknown
    ));
    let no_targets = SpaceNeed {
        targets: Vec::new(),
        pieces: vec![100],
        fallback_pieces: None,
        headroom_bytes: 0,
    };
    assert!(matches!(
        plan_room(
            &no_targets,
            &dirs,
            &TakesAside::default(),
            |_| Some(0),
            |_| {}
        ),
        RoomPlan::Unknown
    ));
}

#[test]
fn nothing_is_planned_when_every_finished_take_is_still_not_enough() {
    let capture = Scratch::new("take_cleanup_plan_short");
    let a = rendered(&capture, "a.mov");
    let take = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let dirs = vec![capture.path().to_path_buf()];
    let plan = plan_room(
        &need(&capture, 10_000),
        &dirs,
        &TakesAside::default(),
        |_| Some(0),
        |_| {},
    );
    let RoomPlan::Short {
        needed_bytes,
        available_bytes,
        moved_takes,
    } = plan
    else {
        panic!("expected short, got {plan:?}");
    };
    assert_eq!((needed_bytes, available_bytes), (10_000, freed_by(&take)));
    assert_eq!(moved_takes, 0);
    assert!(take.join("sound.wav").is_file(), "planning deletes nothing");
}

/// A finished take whose video had `size` bytes, rendered to `video`.
fn take_of_video(capture: &Scratch, block: &str, video: &str, size: u64) -> PathBuf {
    let mut render = attempt("all", 100, RenderOutcome::Finished, video);
    render.output_size_bytes = Some(size);
    take_with_history(capture, block, vec![render])
}

#[test]
fn a_take_whose_video_name_was_taken_by_another_video_is_kept() {
    let capture = Scratch::new("take_cleanup_name_taken");
    let video = rendered(&capture, "clip.mov");
    let size = std::fs::metadata(&video).unwrap().len();
    let old = take_of_video(&capture, "chain_01_b0", &video, size + 10);
    let own = take_of_video(&capture, "chain_01_b1", &video, size);
    let found: Vec<_> = finished_takes(&[capture.path().to_path_buf()], &HashSet::new())
        .into_iter()
        .map(|t| t.take_folder)
        .collect();
    assert_eq!(found, vec![own]);
    assert!(old.is_dir());
}

/// Two uncompressed videos of one length have one size, so the size alone
/// can't tell them apart.
#[test]
fn a_take_whose_video_name_went_to_a_video_of_the_same_size_is_kept() {
    let capture = Scratch::new("take_cleanup_name_taken_same_size");
    let video = rendered(&capture, "clip.avi");
    let size = std::fs::metadata(&video).unwrap().len();
    take_of_video(&capture, "chain_01_b0", &video, size);
    let finished = || finished_takes(&[capture.path().to_path_buf()], &HashSet::new()).len();
    assert_eq!(finished(), 1, "a video with no tag goes by its size");
    let tag = |started| crate::hlcr::clip_id::ClipTag::new("s/t", started, "all").to_string();
    write_stream_tag(Path::new(&video), &tag(100)).unwrap();
    assert_eq!(finished(), 1, "its own tag");
    write_stream_tag(Path::new(&video), &tag(200)).unwrap();
    assert_eq!(finished(), 0, "another render's tag");
}

#[test]
fn a_finished_take_whose_clip_moved_is_kept_and_counted() {
    let s = streams(&["all"]);
    let finished = vec![attempt("all", 10, RenderOutcome::Finished, "E:/out/a.mov")];
    assert!(clip_moved(&finished, &s, |_| false));
    assert!(!clip_moved(&finished, &s, EVERY_FILE_EXISTS));
    let failed = vec![attempt("all", 10, RenderOutcome::Failed, "E:/out/a.mov")];
    assert!(!clip_moved(&failed, &s, |_| false));
    assert!(!clip_moved(&[], &s, |_| false));
    let no_path = vec![attempt("all", 10, RenderOutcome::Finished, "")];
    assert!(!clip_moved(&no_path, &s, |_| false));

    let capture = Scratch::new("take_cleanup_plan_moved");
    let gone = capture.join("exports").join("moved.mov");
    let take = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt(
            "all",
            100,
            RenderOutcome::Finished,
            &gone.to_string_lossy(),
        )],
    );
    take_with_history(
        &capture,
        "chain_01_b1",
        vec![attempt("all", 50, RenderOutcome::Failed, "")],
    );
    let dirs = vec![capture.path().to_path_buf()];
    let plan = plan_room(
        &need(&capture, 500),
        &dirs,
        &TakesAside::default(),
        |_| Some(0),
        |_| {},
    );
    let RoomPlan::Short {
        available_bytes,
        moved_takes,
        ..
    } = plan
    else {
        panic!("expected short, got {plan:?}");
    };
    assert_eq!((available_bytes, moved_takes), (0, 1));
    assert!(take.join("sound.wav").is_file());
}

#[test]
fn progress_is_silent_with_room_and_steps_through_a_scan_without() {
    let capture = Scratch::new("take_cleanup_plan_progress");
    let a = rendered(&capture, "a.mov");
    take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let dirs = vec![capture.path().to_path_buf()];
    let mut steps = Vec::new();
    plan_room(
        &need(&capture, 10),
        &dirs,
        &TakesAside::default(),
        |_| Some(10),
        |s| steps.push(s),
    );
    assert!(steps.is_empty(), "{steps:?}");
    plan_room(
        &need(&capture, 900),
        &dirs,
        &TakesAside::default(),
        |_| Some(0),
        |s| steps.push(s),
    );
    assert_eq!(
        steps,
        vec![
            RoomStep::Looking,
            RoomStep::Measuring { done: 0, total: 1 },
            RoomStep::Measuring { done: 1, total: 1 },
        ]
    );
}

#[test]
fn takes_outside_the_destinations_folders_are_never_planned() {
    let capture = Scratch::new("take_cleanup_plan_outside");
    let a = rendered(&capture, "a.mov");
    take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let other = Scratch::new("take_cleanup_plan_outside_other");
    let plan = plan_room(
        &need(&capture, 500),
        &[other.path().to_path_buf()],
        &TakesAside::default(),
        |_| Some(0),
        |_| {},
    );
    assert!(matches!(plan, RoomPlan::Short { .. }), "{plan:?}");
}

/// A sound file HLAE never finished: its header's `data` size is 0 with sound
/// after it, as while the game still writes it.
fn write_unfinished_sound(take: &Path) {
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&[1, 0, 2, 0]);
    wav.extend_from_slice(&22050u32.to_le_bytes());
    wav.extend_from_slice(&88200u32.to_le_bytes());
    wav.extend_from_slice(&[4, 0, 16, 0]);
    wav.extend_from_slice(b"data\0\0\0\0");
    wav.resize(wav.len() + 88200, 0);
    std::fs::write(take.join("sound.wav"), wav).unwrap();
}

/// A take whose sound was never finished is still being recorded, or was cut
/// short: neither moment of clean-up takes it, whatever its render history
/// says. It goes once its sound is whole.
#[test]
fn a_take_whose_sound_is_unfinished_stays() {
    let capture = Scratch::new("take_cleanup_unfinished_sound");
    let a = rendered(&capture, "a.mov");
    let take = take_with_history(
        &capture,
        "chain_01_b0",
        vec![attempt("all", 100, RenderOutcome::Finished, &a)],
    );
    let whole_sound = std::fs::read(take.join("sound.wav")).unwrap();
    write_unfinished_sound(&take);
    let dirs = vec![capture.path().to_path_buf()];
    assert_eq!(
        kept_after_finish(&take, in_place),
        Some(KeptAfterFinish::Partial(
            crate::obs::take_state::PartialTake::SoundUnfinished
        ))
    );
    assert_eq!(finished_takes(&dirs, &HashSet::new()), vec![]);

    std::fs::write(take.join("sound.wav"), whole_sound).unwrap();
    assert_eq!(kept_after_finish(&take, in_place), None);
    assert_eq!(finished_takes(&dirs, &HashSet::new()).len(), 1);
}
