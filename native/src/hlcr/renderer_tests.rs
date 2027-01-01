use super::*;
use crate::hlcr::config::RenderCodec;
use crate::hlcr::config::RenderColours;
use crate::test_support::Scratch;

fn scratch(name: &str) -> Scratch {
    Scratch::new(format_args!("renderer_test_{name}"))
}

fn sized_clip(width: u32, height: u32, frame_count: usize, clip_type: ClipType) -> ClipData {
    ClipData {
        take_folder: String::new(),
        clip_type,
        img_folder: "all".to_string(),
        wav_file: None,
        base_name: "t".to_string(),
        frame_count,
        width,
        height,
        date: String::new(),
        video_file: None,
        alpha_folder: None,
        clip_name: None,
        partial: None,
        has_no_sound: false,
    }
}

/// #774: a reservation on C:\a comes off what C:\b has, so with room for
/// one job on C: the second goes to D:, and to nowhere once D: is full.
#[cfg(windows)]
#[test]
fn reservations_on_one_folder_reduce_its_drives_other_folders() {
    let mut ledger = HashMap::new();
    let free = |p: &Path| Some(if p.starts_with(r"C:\") { 15 } else { 12 });
    let c_only = [PathBuf::from(r"C:\a"), PathBuf::from(r"C:\b")];
    let with_d = [
        PathBuf::from(r"C:\a"),
        PathBuf::from(r"C:\b"),
        PathBuf::from(r"D:\x"),
    ];

    let picked = |r: Reserved| r.picked.map(|p| p.0);
    let first = try_reserve(&mut ledger, &c_only, 10, |_| 0, free);
    assert_eq!(picked(first), Some(PathBuf::from(r"C:\a")));
    assert_eq!(
        picked(try_reserve(&mut ledger, &c_only, 10, |_| 0, free)),
        None
    );
    let second = try_reserve(&mut ledger, &with_d, 10, |_| 0, free);
    assert_eq!(picked(second), Some(PathBuf::from(r"D:\x")));
    assert_eq!(
        picked(try_reserve(&mut ledger, &with_d, 10, |_| 0, free)),
        None
    );
    assert_eq!(ledger.get(&ledger_key(Path::new(r"C:\a"))), Some(&10));
    assert_eq!(ledger.get(&ledger_key(Path::new(r"D:\x"))), Some(&10));
}

/// Windows gives a drive's volume name with a trailing `\`, which reading the
/// ledger's key as a path drops: what renders claimed there read as 0.
#[test]
fn what_renders_claimed_on_a_drive_is_found_by_its_volume_name() {
    let volume = r"\\?\volume{0b5a1c2e-0000-0000-0000-100000000000}\";
    let ledger = HashMap::from([(PathBuf::from(volume), 5), (PathBuf::from("d:"), 7)]);
    assert_eq!(reserved_on(&ledger, volume), 5);
    assert_eq!(reserved_on(&ledger, "e:"), 0);
}

/// The same with the name Windows gives the drive this test runs on.
#[cfg(windows)]
#[test]
fn a_reservation_is_found_by_the_volume_of_any_folder_on_its_drive() {
    let dir = scratch("reserved_on_drive");
    let ledger = HashMap::from([(ledger_key(&dir), 5)]);
    let volume = crate::hlcr::take_cleanup::volume_of(&dir.join("exports"));
    assert_eq!(reserved_on(&ledger, &volume), 5);
}

/// A folder whose free space can't be read is reserved on, as it was when
/// "unknown" was the largest number; a known one still has to have room.
#[test]
fn an_unreadable_export_folder_still_takes_a_reservation() {
    let mut ledger = HashMap::new();
    let dirs = [PathBuf::from("no-drive-a")];
    let hit = try_reserve(&mut ledger, &dirs, 10, |_| 5, |_| None);
    assert_eq!(hit.picked, Some((PathBuf::from("no-drive-a"), 0, None)));
    assert_eq!(ledger.get(&ledger_key(&dirs[0])), Some(&10));
    // Reservations never make an unreadable folder refuse.
    let again = try_reserve(&mut ledger, &dirs, 10, |_| 5, |_| None);
    assert!(again.picked.is_some());
    let mut ledger = HashMap::new();
    let short = try_reserve(&mut ledger, &dirs, 10, |_| 5, |_| Some(15));
    assert_eq!(short.picked, None);
    assert_eq!(short.passed_over, vec![(PathBuf::from("no-drive-a"), 15)]);
    let fits = try_reserve(&mut ledger, &dirs, 10, |_| 5, |_| Some(16));
    assert!(fits.picked.is_some());
}

/// #2273: a render, and the room made for it, goes to the folder that is
/// there, though the one before it is on a drive letter nothing is at.
#[cfg(windows)]
#[tokio::test]
async fn an_unplugged_export_drive_is_passed_over() {
    let root = scratch("unplugged_export");
    let gone = (b'D'..=b'Z')
        .map(|letter| PathBuf::from(format!(r"{}:\", letter as char)))
        .find(|drive| !drive.exists())
        .expect("a free drive letter");
    let mut job = job_for(
        take_clip(&root.join("take0000")),
        &root,
        RenderCodec::ProRes,
    );
    // A size that is known, so no room is asked for one that isn't.
    (job.clip.width, job.clip.height) = (1, 1);
    job.config
        .export_directories
        .insert(0, gone.join("Exports"));
    let (dir, _guard, _) = reserve_room(&job, &Arc::default()).await.unwrap();
    assert_eq!(dir, root.to_path_buf());
    assert_eq!(
        connected_export_folders(&job.config.export_directories),
        [root.to_path_buf()]
    );
}

/// #1430: the Windows drive (here C:) keeps its larger margin, so a job
/// that fits there by the usual margin goes on to D: instead.
#[cfg(windows)]
#[test]
fn a_windows_drive_folder_below_its_keep_free_margin_is_passed_over() {
    const GB: u64 = 1024 * 1024 * 1024;
    let mut ledger = HashMap::new();
    let dirs = [PathBuf::from(r"C:\Exports"), PathBuf::from(r"D:\Exports")];
    let margin_of = |p: &Path| {
        if p.starts_with(r"C:\") {
            50 * GB
        } else {
            EXPORT_SAFETY_MARGIN_BYTES
        }
    };
    let free = |p: &Path| {
        Some(if p.starts_with(r"C:\") {
            40 * GB
        } else {
            100 * GB
        })
    };

    let reserved = try_reserve(&mut ledger, &dirs, 10 * GB, margin_of, free);
    assert_eq!(reserved.picked.map(|p| p.0), Some(dirs[1].clone()));
    assert_eq!(reserved.passed_over, vec![(dirs[0].clone(), 40 * GB)]);
    // It had room by the usual margin, so the skip is the setting's.
    assert_eq!(
        held_back_for_windows_drive(&reserved.passed_over, 10 * GB, margin_of),
        Some(&(dirs[0].clone(), 40 * GB))
    );
}

/// With the Windows drive above its margin, it is used first as before.
#[cfg(windows)]
#[test]
fn a_windows_drive_folder_with_room_past_its_margin_is_still_used_first() {
    const GB: u64 = 1024 * 1024 * 1024;
    let mut ledger = HashMap::new();
    let dirs = [PathBuf::from(r"C:\Exports"), PathBuf::from(r"D:\Exports")];
    let margin_of = |p: &Path| {
        if p.starts_with(r"C:\") {
            50 * GB
        } else {
            EXPORT_SAFETY_MARGIN_BYTES
        }
    };
    let reserved = try_reserve(&mut ledger, &dirs, 10 * GB, margin_of, |_| Some(61 * GB));
    assert_eq!(reserved.picked.map(|p| p.0), Some(dirs[0].clone()));
    assert!(reserved.passed_over.is_empty());
}

/// A folder passed over because it was full by the usual margin too is
/// not blamed on the setting.
#[test]
fn a_folder_full_by_the_usual_margin_is_not_held_back_by_the_setting() {
    const GB: u64 = 1024 * 1024 * 1024;
    let passed = [(PathBuf::from("windows"), 5 * GB)];
    assert_eq!(
        held_back_for_windows_drive(&passed, 10 * GB, |_| 50 * GB),
        None
    );
    // Room by the usual margin, but the folder keeps only that margin.
    let passed = [(PathBuf::from("other"), 20 * GB)];
    assert_eq!(
        held_back_for_windows_drive(&passed, 10 * GB, |_| EXPORT_SAFETY_MARGIN_BYTES),
        None
    );
}

/// Records that a render of `clip` in `codec` (no custom arguments), its
/// frames read at `fps`, wrote `bytes`.
fn learn(clip: &ClipData, codec: RenderCodec, fps: u32, bytes: u64) {
    let key = rate_key(clip, codec, "", fps).expect("a clip with a size and frames");
    record_output_size(key, clip.frame_count, bytes);
}

/// #120: the first clip of a kind reserves the raw estimate; once one
/// has finished, later ones reserve its real rate plus the margin,
/// never more than raw, and only for the same codec and frame size.
#[test]
fn reservations_learn_from_finished_renders() {
    // Frame sizes no other test uses, since the rates are session-wide.
    let first = sized_clip(1234, 567, 100, ClipType::Single);
    let raw = 1234 * 567 * 3 * 100;
    assert_eq!(
        reservation_at_rate(&first, RenderCodec::H264Software, "", 300),
        raw
    );

    learn(&first, RenderCodec::H264Software, 300, 1_000_000);
    let later = sized_clip(1234, 567, 200, ClipType::Single);
    assert_eq!(
        reservation_at_rate(&later, RenderCodec::H264Software, "", 300),
        (1_000_000.0 / 100.0 * INTER_FRAME_RATE_MARGIN * 200.0) as u64
    );
    // A smaller clip never lowers the rate that's kept.
    learn(&first, RenderCodec::H264Software, 300, 10);
    assert_eq!(
        reservation_at_rate(&later, RenderCodec::H264Software, "", 300),
        (1_000_000.0 / 100.0 * INTER_FRAME_RATE_MARGIN * 200.0) as u64
    );
    // Another codec, frame size, custom args or the HUD stream: raw.
    assert_eq!(
        reservation_at_rate(&later, RenderCodec::ProRes, "", 300),
        raw * 2
    );
    let hud = sized_clip(1234, 567, 200, ClipType::HudOnly);
    assert_eq!(
        reservation_at_rate(&hud, RenderCodec::H264Software, "", 300),
        raw * 2
    );
    let custom = rate_key(&first, RenderCodec::Custom, "-c:v mpeg4", 300).unwrap();
    record_output_size(custom, first.frame_count, 1_000);
    assert_eq!(
        reservation_at_rate(&later, RenderCodec::Custom, "-c:v ffv1", 300),
        raw * 2
    );
    // Never above raw, however much a render wrote.
    let big = sized_clip(1234, 568, 10, ClipType::Single);
    learn(&big, RenderCodec::DnxHr, 300, u64::MAX / 4);
    assert_eq!(
        reservation_at_rate(&big, RenderCodec::DnxHr, "", 300),
        1234 * 568 * 3 * 10
    );
}

/// A constant-quality inter-frame codec's size follows the clip, so its
/// learned rate gets more head-room than an intra codec's (#1853): NVENC
/// at QP 15 wrote 1.84x more on one 1440p 300 fps clip than on others.
#[test]
fn a_constant_qp_codec_reserves_more_headroom_than_an_intra_one() {
    // A frame size no other test uses, since the rates are session-wide.
    let clip = sized_clip(1238, 573, 100, ClipType::Single);
    for codec in [
        RenderCodec::NvencH264,
        RenderCodec::NvencHevc,
        RenderCodec::DnxHr,
    ] {
        learn(&clip, codec, 300, 100_000);
    }
    let nvenc = reservation_at_rate(&clip, RenderCodec::NvencH264, "", 300);
    assert_eq!(
        nvenc,
        reservation_at_rate(&clip, RenderCodec::NvencHevc, "", 300)
    );
    let intra = reservation_at_rate(&clip, RenderCodec::DnxHr, "", 300);
    assert_eq!(intra, (1000.0 * LEARNED_RATE_MARGIN * 100.0).ceil() as u64);
    // Room for the 1.84x spread measured, past the intra margin.
    assert!(nvenc as f64 >= 1000.0 * 1.84 * 100.0, "{nvenc}");
    assert!(nvenc > intra);
}

/// #1918: an inter-frame codec writes far more per frame at 60 fps than at
/// 300, so a rate learned from a 300 fps render is not used for a 60 fps
/// job at the same frame size, which keeps the raw estimate until a 60 fps
/// render finishes; nor does a ProRes profile borrow across rates.
#[test]
fn a_learned_rate_at_300_fps_is_not_borrowed_for_60_fps() {
    // A frame size no other test uses, since the rates are session-wide.
    let clip = sized_clip(1240, 575, 100, ClipType::Single);
    let raw = 1240 * 575 * 3 * 100;
    learn(&clip, RenderCodec::NvencH264, 300, 100_000);
    learn(&clip, RenderCodec::ProRes, 300, 100_000);
    let learned = (1000.0 * INTER_FRAME_RATE_MARGIN * 100.0).ceil() as u64;
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::NvencH264, "", 300),
        learned
    );
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::NvencH264, "", 60),
        raw
    );
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::ProRes422, "", 60),
        raw,
        "no ProRes profile borrows a rate learned at another frame rate"
    );
    // A 60 fps render teaches the 60 fps rate, and leaves the 300 fps one.
    learn(&clip, RenderCodec::NvencH264, 60, 400_000);
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::NvencH264, "", 60),
        (4000.0 * INTER_FRAME_RATE_MARGIN * 100.0).ceil() as u64
    );
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::NvencH264, "", 300),
        learned
    );
}

/// An NVENC H.264 job for a 100-frame take in `take_folder` at `width` x
/// `height`, with Render Settings' Source FPS at 300 and resumable renders
/// off, exporting to `export_dir`.
fn nvenc_job(take_folder: &Path, export_dir: &Path, width: u32, height: u32) -> RenderJob {
    let clip = ClipData {
        frame_count: 100,
        width,
        height,
        ..take_clip(take_folder)
    };
    let config = RenderConfig {
        target_codec: RenderCodec::NvencH264,
        resumable_renders: false,
        ..source_copy_config(export_dir)
    };
    let (tx, _rx) = mpsc::channel();
    RenderJob::new(
        "0".to_string(),
        clip,
        config,
        tx,
        Arc::new(AtomicBool::new(false)),
    )
}

/// Ends `job`'s render as FFmpeg's end does, its file `bytes` long.
fn end_render(job: &RenderJob, export_dir: &Path, bytes: usize) {
    end_render_at(job, export_dir, bytes, None);
}

/// [`end_render`] for a video that stops `short` of its take, if it does.
fn end_render_at(
    job: &RenderJob,
    export_dir: &Path,
    bytes: usize,
    short: Option<crate::hlcr::take_meta::StopsShort>,
) {
    let output = OutputNaming::new(job).reserve(job, export_dir, ".mp4");
    std::fs::write(&output.partial, vec![0u8; bytes]).unwrap();
    super::ffmpeg_run::name_output(job, &output, short).expect("the render is named");
}

/// Writes the take's `dodstudio_take.json`, captured at `capture_fps`.
fn write_take_file(take_folder: &Path, capture_fps: i32) {
    let meta = crate::hlcr::take_meta::SessionMeta::new("s", capture_fps);
    crate::hlcr::take_meta::write(take_folder, &meta).unwrap();
}

/// A video that stops early is small for its take's frames: the next render
/// keeps the raw estimate until a whole one has finished.
#[test]
fn a_video_that_stops_short_teaches_no_size() {
    let root = scratch("rate_of_a_short_video");
    let (take_folder, export_dir) = take_dirs(&root);
    // A frame size no other test uses, since the rates are session-wide.
    let job = nvenc_job(&take_folder, &export_dir, 1250, 585);
    let reserved = || reservation_at_rate(&job.clip, RenderCodec::NvencH264, "", job.fps_used);
    let raw = 1250 * 585 * 3 * 100;

    let short = crate::hlcr::take_meta::StopsShort { frames: 5, of: 100 };
    end_render_at(&job, &export_dir, 5_000, Some(short));
    assert_eq!(reserved(), raw);

    end_render(&job, &export_dir, 100_000);
    assert_eq!(
        reserved(),
        (1000.0 * INTER_FRAME_RATE_MARGIN * 100.0).ceil() as u64
    );
}

/// Frames that outlast their sound, as when they are read at a lower rate than
/// they were captured at, end with it: the video is whole, and its size is that
/// of the frames it holds.
#[test]
fn a_video_ended_by_its_sound_teaches_the_size_of_the_frames_it_holds() {
    let root = scratch("rate_of_a_video_ended_by_its_sound");
    let (take_folder, export_dir) = take_dirs(&root);
    // A frame size no other test uses, since the rates are session-wide.
    let mut job = nvenc_job(&take_folder, &export_dir, 1250, 587);
    job.clip.wav_file = Some("sound.wav".to_string());
    // 0.25 s by its header: 75 of the take's 100 frames at 300 a second.
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    for part in [16u32, 0x0001_0001, 1_000, 1_000, 0x0008_0001] {
        wav.extend_from_slice(&part.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&250u32.to_le_bytes());
    wav.extend_from_slice(&[0; 250]);
    std::fs::write(take_folder.join("sound.wav"), wav).unwrap();

    end_render(&job, &export_dir, 75_000);
    assert_eq!(
        reservation_at_rate(&job.clip, RenderCodec::NvencH264, "", job.fps_used),
        (1000.0 * INTER_FRAME_RATE_MARGIN * 100.0).ceil() as u64
    );
}

/// #1918 review: a take whose file says 60 fps, rendered with Render
/// Settings at 300, is read at 60, so its render's end learns the 60 fps
/// rate, its drive routing reserves it, and the estimate the footer and the
/// room before a batch ask for, given the setting, finds it; 300 stays raw.
#[tokio::test]
async fn a_take_recorded_at_60_fps_is_learned_and_reserved_at_60_with_a_setting_of_300() {
    let root = scratch("rate_at_recorded_fps");
    let (take_folder, export_dir) = take_dirs(&root);
    write_take_file(&take_folder, 60);
    let job = nvenc_job(&take_folder, &export_dir, 1244, 579);
    let clip = job.clip.clone();
    let raw = 1244 * 579 * 3 * 100;
    end_render(&job, &export_dir, 100_000);
    let learned = (1000.0 * INTER_FRAME_RATE_MARGIN * 100.0).ceil() as u64;
    let nvenc = RenderCodec::NvencH264;
    assert_eq!(reservation_at_rate(&clip, nvenc, "", 60), learned);
    assert_eq!(reservation_at_rate(&clip, nvenc, "", 300), raw);
    assert_eq!(job_reservation_estimate(&clip, nvenc, "", 300), learned);
    let ledger = Arc::new(Mutex::new(HashMap::new()));
    let room = reserve_room(&job, &ledger).await;
    assert!(room.is_some(), "room on the test drive");
    assert_eq!(ledger.lock().unwrap().values().sum::<u64>(), learned);
}

/// #1918 review: a take rendered while its capture batch still runs has no
/// take file when its render starts (#2010), so its frames are read at
/// the rate the render is given; a file written during the render does not move
/// what the render's end learns to the recorded rate.
#[test]
fn a_take_file_written_during_the_render_leaves_the_rate_it_learns() {
    let root = scratch("rate_file_written_late");
    let (take_folder, export_dir) = take_dirs(&root);
    let job = nvenc_job(&take_folder, &export_dir, 1246, 581);
    write_take_file(&take_folder, 60);
    end_render(&job, &export_dir, 100_000);
    let learned = (1000.0 * INTER_FRAME_RATE_MARGIN * 100.0).ceil() as u64;
    let nvenc = RenderCodec::NvencH264;
    assert_eq!(reservation_at_rate(&job.clip, nvenc, "", 300), learned);
    assert_eq!(
        reservation_at_rate(&job.clip, nvenc, "", 60),
        1246 * 581 * 3 * 100
    );
}

/// Each ProRes profile learns its own rate; until it has one, it borrows
/// another profile's through their size ratio. Other codecs never do.
#[test]
fn a_prores_profile_borrows_another_profiles_rate_until_it_has_its_own() {
    // A frame size no other test uses, since the rates are session-wide.
    let clip = sized_clip(1236, 571, 100, ClipType::Single);
    let raw = 1236 * 571 * 3 * 100;
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::ProResLt, "", 300),
        raw
    );
    // HQ wrote 1000 bytes a frame.
    learn(&clip, RenderCodec::ProRes, 300, 100_000);
    let expect = |ratio: f64| (1000.0 * ratio * LEARNED_RATE_MARGIN * 100.0).ceil() as u64;
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::ProRes, "", 300),
        expect(1.0)
    );
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::ProRes422, "", 300),
        expect(0.72)
    );
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::ProResLt, "", 300),
        expect(0.42)
    );
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::ProRes4444, "", 300),
        expect(1.35)
    );
    // LT's own measured rate wins over the borrowed one.
    learn(&clip, RenderCodec::ProResLt, 300, 30_000);
    assert_eq!(
        reservation_at_rate(&clip, RenderCodec::ProResLt, "", 300),
        (300.0 * LEARNED_RATE_MARGIN * 100.0).ceil() as u64
    );
    // Not for another codec, nor the HUD stream.
    assert_eq!(reservation_at_rate(&clip, RenderCodec::DnxHr, "", 300), raw);
    let hud = sized_clip(1236, 571, 100, ClipType::HudOnly);
    assert_eq!(
        reservation_at_rate(&hud, RenderCodec::ProRes422, "", 300),
        raw
    );
}

/// Renders a generated 2560x1440 Ut Video take with every ProRes choice
/// through `run_render_job` and reads back each file's profile with
/// ffprobe. Needs FFmpeg: `DODSTUDIO_TEST_FFMPEG` is the path to ffmpeg.exe, with
/// ffprobe.exe beside it, else both on PATH. Prints each file's size next to
/// HQ's.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn prores_choices_render_with_their_profile() {
    let ffmpeg = crate::test_support::required_test_ffmpeg();
    let ffprobe = ffmpeg.with_file_name(if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    });
    let root = scratch("prores_profiles");
    let take_folder = root.join("demo").join("take0000");
    let stream = take_folder.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();
    let frames = 150usize;
    let made = std::process::Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg(format!(
            "testsrc2=size=2560x1440:rate=300:duration={}",
            frames as f64 / 300.0
        ))
        .args(["-pix_fmt", "rgb24", "-c:v", "utvideo"])
        .arg(stream.join("video.avi"))
        .status()
        .unwrap();
    assert!(made.success());
    let made = std::process::Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg(format!(
            "sine=frequency=440:duration={}",
            frames as f64 / 300.0
        ))
        .arg(take_folder.join("sound.wav"))
        .status()
        .unwrap();
    assert!(made.success());

    let mut sizes = Vec::new();
    for (codec, profile) in [
        (RenderCodec::ProRes, "HQ"),
        (RenderCodec::ProRes422, "Standard"),
        (RenderCodec::ProResLt, "LT"),
        (RenderCodec::ProRes4444, "4444"),
    ] {
        let clip = ClipData {
            clip_name: Some(codec.to_str_id().to_string()),
            take_folder: take_folder.to_string_lossy().into_owned(),
            clip_type: ClipType::Single,
            img_folder: "all".to_string(),
            wav_file: Some("sound.wav".to_string()),
            base_name: "t".to_string(),
            frame_count: frames,
            width: 2560,
            height: 1440,
            date: "-".to_string(),
            video_file: Some("video.avi".to_string()),
            alpha_folder: None,
            partial: None,
            has_no_sound: false,
        };
        let config = RenderConfig {
            ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
            target_codec: codec,
            ..source_copy_config(&export_dir)
        };
        let (tx, rx) = mpsc::channel();
        run_render_job(
            "0".to_string(),
            clip,
            config,
            tx,
            Arc::new(AtomicBool::new(false)),
            Arc::new(Mutex::new(HashMap::new())),
        )
        .await;
        let updates = drain(&rx);
        assert_eq!(last_finished(&updates), Some((true, None)), "{:?}", updates);
        let out = updates
            .iter()
            .find_map(|u| match u {
                RenderUpdate::OutputPath(_, p) => Some(p.clone()),
                _ => None,
            })
            .unwrap();
        let probe = std::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=codec_name,profile,pix_fmt",
                "-of",
                "default=noprint_wrappers=1",
            ])
            .arg(&out)
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&probe.stdout);
        assert!(
            report.lines().any(|l| l == format!("profile={profile}")),
            "{codec:?}: {report}"
        );
        assert!(report.contains("codec_name=prores"), "{codec:?}: {report}");
        sizes.push((codec, std::fs::metadata(&out).unwrap().len()));
    }
    let hq = sizes[0].1 as f64;
    for (codec, size) in &sizes {
        println!(
            "{:?}: {} bytes, {:.2}x HQ (default ratio {})",
            codec,
            size,
            *size as f64 / hq,
            codec.prores_profile().unwrap().2
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

fn source_copy_config(export_dir: &Path) -> RenderConfig {
    RenderConfig {
        ffmpeg_path: "ffmpeg".to_string(),
        source_folder: String::new(),
        export_directories: vec![export_dir.to_path_buf()],
        fps: 300,
        target_codec: RenderCodec::SourceCopy,
        custom_codec_args: String::new(),
        colours: RenderColours::Untagged,
        max_concurrent_renders: 1,
        clip_tag: None,
        resumable_renders: true,
        live_thread_share: Default::default(),
        segment_runners: Default::default(),
        stall_limit: Default::default(),
    }
}

fn drain(rx: &mpsc::Receiver<RenderUpdate>) -> Vec<RenderUpdate> {
    let mut out = Vec::new();
    while let Ok(u) = rx.try_recv() {
        out.push(u);
    }
    out
}

fn last_finished(updates: &[RenderUpdate]) -> Option<(bool, Option<String>)> {
    updates.iter().rev().find_map(|u| match u {
        RenderUpdate::Finished(_, success, err) => Some((*success, err.clone())),
        _ => None,
    })
}

/// The core of issue #82's "skip" path: an OBS take with no separate wav
/// (audio already muxed into the video) is routed into the export pool
/// as a plain copy — no FFmpeg spawn, original file left in place.
#[tokio::test]
async fn skip_copies_the_source_video_into_the_export_pool() {
    let root = scratch("skip_ok");
    let take_folder = root.join("take");
    let stream = take_folder.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("video.mp4"), b"fake obs video bytes").unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();

    let clip = ClipData {
        clip_name: None,
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: None,
        base_name: "demo-take-obs".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: Some("video.mp4".to_string()),
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };

    let (tx, rx) = mpsc::channel();
    run_render_job(
        "0".to_string(),
        clip,
        source_copy_config(&export_dir),
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;

    let updates = drain(&rx);
    assert_eq!(last_finished(&updates), Some((true, None)), "{:?}", updates);
    let output_path = updates
        .iter()
        .find_map(|u| match u {
            RenderUpdate::OutputPath(_, p) => Some(p.clone()),
            _ => None,
        })
        .expect("OutputPath was not sent");
    assert!(output_path.ends_with(".mp4"), "{}", output_path);
    assert_eq!(
        std::fs::read(&output_path).unwrap(),
        b"fake obs video bytes"
    );
    // A copy, not a move — the original take is untouched.
    assert!(stream.join("video.mp4").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// No export folder: refused, with nothing written anywhere (it used to
/// land in the working directory).
#[tokio::test]
async fn a_render_with_no_export_folder_is_refused() {
    let root = scratch("no_export");
    let take_folder = root.join("take");
    let stream = take_folder.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("video.mp4"), b"fake obs video bytes").unwrap();
    let clip = ClipData {
        clip_name: None,
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: None,
        base_name: "no-export-take".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: Some("video.mp4".to_string()),
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };
    let mut config = source_copy_config(&root);
    config.export_directories.clear();

    let (tx, rx) = mpsc::channel();
    run_render_job(
        "0".to_string(),
        clip,
        config,
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;

    let updates = drain(&rx);
    assert_eq!(
        last_finished(&updates),
        Some((
            false,
            Some(crate::messages::render::NO_EXPORT_FOLDER.to_string())
        )),
        "{:?}",
        updates
    );
    assert!(
        !updates
            .iter()
            .any(|u| matches!(u, RenderUpdate::OutputPath(..)))
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A clip name (#441) names the finished file, and a second render of the
/// same clip gets a suffix instead of overwriting the first.
#[tokio::test]
async fn a_clip_name_names_the_file_and_never_overwrites() {
    let root = scratch("clip_name");
    let take_folder = root.join("take");
    let stream = take_folder.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("video.mp4"), b"v").unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();

    let clip = ClipData {
        clip_name: Some("anzio_krod_4k".to_string()),
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: None,
        base_name: "demo-take-obs".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: Some("video.mp4".to_string()),
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };

    for _ in 0..2 {
        let (tx, rx) = mpsc::channel();
        run_render_job(
            "0".to_string(),
            clip.clone(),
            source_copy_config(&export_dir),
            tx,
            Arc::new(AtomicBool::new(false)),
            Arc::new(Mutex::new(HashMap::new())),
        )
        .await;
        assert_eq!(last_finished(&drain(&rx)), Some((true, None)));
    }
    assert!(export_dir.join("anzio_krod_4k.mp4").is_file());
    assert!(export_dir.join("anzio_krod_4k_1.mp4").is_file());
}

/// #1430: a clip name cut for the export folders at queue time can meet
/// a longer folder added mid-batch; the render cuts it again so the path
/// stays within the limit, keeping the wav and HUD suffixes.
#[test]
fn a_clip_name_is_cut_to_fit_a_longer_export_folder() {
    let short = Path::new("D:/clips");
    let long_name = "x".repeat(200);
    let long = PathBuf::from(format!("E:/{}", "f".repeat(100)));
    let clip = ClipData {
        clip_name: Some(long_name.clone()),
        ..sized_clip(1, 1, 1, ClipType::Single)
    };
    let room = name_room(short, "-sound", true, ".mov");
    let stem = clip_file_stem(&clip, "-sound", true, room).unwrap();
    assert_eq!(stem, format!("{long_name}-sound_hud"));

    let room = name_room(&long, "-sound", true, ".mov");
    let stem = clip_file_stem(&clip, "-sound", true, room).unwrap();
    assert!(stem.ends_with("-sound_hud"));
    // The unfinished file's path, the longer of the two, is the one that
    // fits exactly (#1439).
    let path_units =
        long.to_string_lossy().len() + 1 + stem.len() + 3 + PARTIAL_MARK.len() + ".mov".len();
    assert_eq!(path_units, OUTPUT_PATH_LIMIT);

    // No room at all: the default name, not an empty one.
    let deep = PathBuf::from(format!("E:/{}", "f".repeat(300)));
    let room = name_room(&deep, "", false, ".mov");
    assert_eq!(clip_file_stem(&clip, "", false, room), None);
    assert_eq!(fit_name("ab. c", 3), "ab");
    assert_eq!(fit_name("é😀", 2), "é");
}

/// #1430 with #1439: the name a render reserves, and so the unfinished
/// `.partial` file it writes, is the cut name, and the unfinished file's
/// path stays within the limit even when `_N` is added for a clash.
#[test]
fn the_reserved_and_partial_names_are_the_cut_clip_name() {
    let root = scratch("reserve_cut_name");
    let used = root.to_string_lossy().encode_utf16().count();
    let folder = root.join("f".repeat(OUTPUT_PATH_LIMIT - used - 60));
    let clip = ClipData {
        clip_name: Some("x".repeat(200)),
        ..sized_clip(1, 1, 1, ClipType::Single)
    };
    let (tx, _rx) = mpsc::channel();
    let job = RenderJob::new(
        "0".to_string(),
        clip,
        source_copy_config(&folder),
        tx,
        Arc::new(AtomicBool::new(false)),
    );
    let naming = OutputNaming::new(&job);
    let first = naming.reserve(&job, &folder, ".mov");
    // A second render of the same clip while the first is in flight.
    let second = naming.reserve(&job, &folder, ".mov");

    let room = name_room(&folder, &naming.wav_part, false, ".mov");
    let cut = "x".repeat(room);
    assert_eq!(first.out_file, folder.join(format!("{cut}.mov")));
    assert_eq!(
        first.partial,
        folder.join(format!("{cut}{PARTIAL_MARK}.mov"))
    );
    assert_eq!(second.out_file, folder.join(format!("{cut}_1.mov")));
    for reserved in [&first, &second] {
        let units = reserved.partial.to_string_lossy().encode_utf16().count();
        assert!(units <= OUTPUT_PATH_LIMIT, "{units} units");
    }
}

/// #2273: a take with no clip name got another file name each render, so the
/// `.partial` file of a render that a crash ended stayed for good beside the
/// one started again.
#[test]
fn an_unnamed_take_started_again_after_a_crash_replaces_its_unfinished_file() {
    let root = scratch("reserve_unnamed_again");
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();
    let name_for = |session: &str| {
        let take = root.join(session).join("dodstudio_chain_01_b0/take0000");
        let job = job_for(take_clip(&take), &export_dir, RenderCodec::ProRes);
        let reserved = OutputNaming::new(&job).reserve(&job, &export_dir, ".mov");
        (reserved.out_file.clone(), reserved.partial.clone())
    };
    let (first, first_partial) = name_for("session_1");
    std::fs::write(&first_partial, b"half").unwrap();
    assert_eq!(name_for("session_1"), (first.clone(), first_partial));
    assert_ne!(name_for("session_2").0, first, "another take, named alike");

    std::fs::write(&first, b"done").unwrap();
    assert_ne!(name_for("session_1").0, first, "a finished video stays");
}

#[test]
fn a_clip_name_is_cleaned_for_windows() {
    assert_eq!(sanitize_file_stem("anzio: krod?  "), "anzio_ krod_");
    assert_eq!(sanitize_file_stem("a/b\\c|d."), "a_b_c_d");
    assert_eq!(sanitize_file_stem(" . "), "");
}

/// HUD/alpha compositing always needs the FFmpeg alpha-merge pass, so
/// skip cannot apply to it regardless of how the clip's audio arrived.
#[tokio::test]
async fn skip_is_refused_for_a_hud_clip() {
    let root = scratch("skip_hud_refused");
    let take_folder = root.join("take");
    let stream = take_folder.join("hudcolor");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("video.mp4"), b"x").unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();

    let clip = ClipData {
        clip_name: None,
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::HudOnly,
        img_folder: "hudcolor".to_string(),
        wav_file: None,
        base_name: "demo-take-obs".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: Some("video.mp4".to_string()),
        alpha_folder: Some("hudalpha".to_string()),
        partial: None,
        has_no_sound: false,
    };

    let (tx, rx) = mpsc::channel();
    run_render_job(
        "0".to_string(),
        clip,
        source_copy_config(&export_dir),
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;

    let updates = drain(&rx);
    match last_finished(&updates) {
        Some((false, Some(_))) => {}
        other => panic!("expected a rejection, got {:?}", other),
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A clip with neither a wav nor a captured video has no audio source at
/// all — this must fail loudly rather than render a silent clip.
#[tokio::test]
async fn a_clip_with_no_audio_source_at_all_is_refused() {
    let root = scratch("no_audio_source");
    let take_folder = root.join("take");
    std::fs::create_dir_all(take_folder.join("all")).unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();

    let clip = ClipData {
        clip_name: None,
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: None,
        base_name: "demo-take-obs".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: None,
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };

    let (tx, rx) = mpsc::channel();
    run_render_job(
        "0".to_string(),
        clip,
        source_copy_config(&export_dir),
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;

    let updates = drain(&rx);
    match last_finished(&updates) {
        Some((false, Some(_))) => {}
        other => panic!("expected a rejection, got {:?}", other),
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Skip needs an actual captured video to copy — an OBS-shaped clip
/// missing its video file (moved, deleted) must fail rather than copy
/// nothing and report success.
#[tokio::test]
async fn skip_is_refused_when_the_source_video_is_missing() {
    let root = scratch("skip_missing_video");
    let take_folder = root.join("take");
    std::fs::create_dir_all(take_folder.join("all")).unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();

    let clip = ClipData {
        clip_name: None,
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: None,
        base_name: "demo-take-obs".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        // Claims a video that was never written.
        video_file: Some("video.mp4".to_string()),
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };

    let (tx, rx) = mpsc::channel();
    run_render_job(
        "0".to_string(),
        clip,
        source_copy_config(&export_dir),
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;

    let updates = drain(&rx);
    match last_finished(&updates) {
        Some((false, Some(_))) => {}
        other => panic!("expected a rejection, got {:?}", other),
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A clip with its own separate wav has something real to mux — skipping
/// it would silently discard that audio track rather than reflect it,
/// so `clip_is_skip_eligible` (shared with the Tauri per-job toggle gate)
/// must refuse it even if a caller forces `SourceCopy` anyway.
#[tokio::test]
async fn skip_is_refused_when_the_clip_still_has_a_separate_wav() {
    let root = scratch("skip_has_wav");
    let take_folder = root.join("take");
    let stream = take_folder.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(stream.join("video.mp4"), b"x").unwrap();
    std::fs::write(take_folder.join("sound.wav"), b"wav").unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();

    let clip = ClipData {
        clip_name: None,
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: Some("sound.wav".to_string()),
        base_name: "demo-take".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: Some("video.mp4".to_string()),
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };

    let (tx, rx) = mpsc::channel();
    run_render_job(
        "0".to_string(),
        clip,
        source_copy_config(&export_dir),
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;

    let updates = drain(&rx);
    match last_finished(&updates) {
        Some((false, Some(_))) => {}
        other => panic!("expected a rejection, got {:?}", other),
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// #80's sibling gap on the Skip path itself: a plain `tokio::fs::copy`
/// has no way to honor a mid-copy cancel. `copy_cancellable` must remove
/// whatever partial file it started, not leave a truncated one sitting
/// under the pipeline's naming looking like a finished export.
#[tokio::test]
async fn copy_cancellable_removes_the_partial_file_when_cancelled() {
    let root = scratch("copy_cancel");
    let src = root.join("src.bin");
    std::fs::write(&src, vec![0u8; 1024]).unwrap();
    let dst = root.join("dst.bin");
    let cancel = AtomicBool::new(true);

    let cancelled = copy_cancellable(&src, &dst, &cancel).await.unwrap();
    assert!(cancelled);
    assert!(
        !dst.exists(),
        "a cancelled copy must not leave a partial file behind"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn copy_cancellable_completes_normally_without_a_cancel() {
    let root = scratch("copy_ok");
    let src = root.join("src.bin");
    std::fs::write(&src, b"hello world").unwrap();
    let dst = root.join("dst.bin");
    let cancel = AtomicBool::new(false);

    let cancelled = copy_cancellable(&src, &dst, &cancel).await.unwrap();
    assert!(!cancelled);
    assert_eq!(std::fs::read(&dst).unwrap(), b"hello world");
    let _ = std::fs::remove_dir_all(&root);
}

/// A cancelled or failed render removes its partial file. A finished
/// clip is never at risk: its name is never a partial name (#1439).
#[tokio::test]
async fn remove_partial_output_removes_the_jobs_partial_file() {
    let root = scratch("partial_output");
    let written = root.join("clip.partial.mp4");
    std::fs::write(&written, b"48 bytes of a header").unwrap();
    remove_partial_output(&written).await;
    assert!(!written.exists(), "the job's partial file must go");
    // Already gone is fine.
    remove_partial_output(&written).await;
    let _ = std::fs::remove_dir_all(&root);
}

/// Makes `file` and holds it open so that it can't be deleted.
#[cfg(windows)]
pub(super) fn held_open(file: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut alone = std::fs::OpenOptions::new();
    alone.write(true).create_new(true).share_mode(0);
    alone.open(file).unwrap()
}

/// #2273: a file another program has open for a moment goes once it is let go.
#[cfg(windows)]
#[tokio::test]
async fn a_partial_file_in_use_for_a_moment_still_goes() {
    let root = scratch("partial_in_use");
    let partial = root.join("soon.partial.mp4");
    let open = held_open(&partial);
    tokio::join!(remove_partial_output(&partial), async {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        drop(open);
    });
    assert!(!partial.exists());
}

#[cfg(windows)]
#[tokio::test]
async fn a_partial_file_that_cannot_be_removed_is_logged() {
    let root = scratch("partial_stays");
    let partial = root.join("stays.partial.mp4");
    let open = held_open(&partial);
    remove_partial_output(&partial).await;
    drop(open);
    assert!(partial.exists());
    let log = std::fs::read_to_string(crate::activity_log_path()).unwrap();
    let line = crate::messages::render::partial_not_removed(partial.display(), "");
    assert!(log.contains(line.trim_end()), "{line}");
}

// ── Whole-job behaviour, pinned before #1177 split `run_render_job` ──────

/// A take folder `<root>/demo/take0000` with an `all` stream folder, and
/// an export folder beside it.
fn take_dirs(root: &Path) -> (PathBuf, PathBuf) {
    let take_folder = root.join("demo").join("take0000");
    std::fs::create_dir_all(take_folder.join("all")).unwrap();
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();
    (take_folder, export_dir)
}

fn take_clip(take_folder: &Path) -> ClipData {
    ClipData {
        clip_name: None,
        take_folder: take_folder.to_string_lossy().into_owned(),
        clip_type: ClipType::Single,
        img_folder: "all".to_string(),
        wav_file: None,
        base_name: "t".to_string(),
        frame_count: 0,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: None,
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    }
}

async fn run(clip: ClipData, config: RenderConfig, cancel: bool) -> Vec<RenderUpdate> {
    let (tx, rx) = mpsc::channel();
    run_render_job(
        "7".to_string(),
        clip,
        config,
        tx,
        Arc::new(AtomicBool::new(cancel)),
        Arc::new(Mutex::new(HashMap::new())),
    )
    .await;
    drain(&rx)
}

/// The updates as plain text, so a sequence compares in one assert.
fn describe(updates: &[RenderUpdate]) -> Vec<String> {
    updates
        .iter()
        .map(|u| match u {
            RenderUpdate::Progress(id, p) => format!("{id} progress {p}"),
            RenderUpdate::Speed(id, s) => format!("{id} speed {s}"),
            RenderUpdate::Status(id, s) => format!("{id} status {s}"),
            RenderUpdate::OutputPath(id, _) => format!("{id} output"),
            RenderUpdate::Resumed(id, resumed) => format!("{id} resumed {resumed}"),
            RenderUpdate::StopsShort(id, short) => {
                format!("{id} stops at {} of {}", short.frames, short.of)
            }
            RenderUpdate::MayStopShort(id) => format!("{id} may stop short"),
            RenderUpdate::Frames(id, frames) => format!("{id} frames {frames}"),
            RenderUpdate::Finished(id, ok, err) => {
                format!("{id} finished {ok} {}", err.as_deref().unwrap_or("-"))
            }
        })
        .collect()
}

fn only_refusal(updates: &[RenderUpdate], text: &str) {
    assert_eq!(
        describe(updates),
        vec![format!("7 finished false {text}")],
        "{updates:?}"
    );
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Each refusal before any work is one `Finished` with its own text, in
/// this order: FFmpeg, take folder, wav, HUD without a wav, no audio, Skip
/// not allowed.
#[tokio::test]
async fn refusals_before_any_work_send_one_finished_with_their_text() {
    let root = scratch("refusals");
    let (take_folder, export_dir) = take_dirs(&root);
    let h264 = |ffmpeg: &str| RenderConfig {
        ffmpeg_path: ffmpeg.to_string(),
        target_codec: RenderCodec::H264Software,
        ..source_copy_config(&export_dir)
    };
    let missing_ffmpeg = root.join("nope").join("ffmpeg.exe");

    let mut with_wav = take_clip(&take_folder);
    with_wav.wav_file = Some("sound.wav".to_string());
    let updates = run(
        with_wav.clone(),
        h264(&missing_ffmpeg.to_string_lossy()),
        false,
    )
    .await;
    only_refusal(
        &updates,
        &crate::messages::render::ffmpeg_not_found_at(missing_ffmpeg.display()),
    );

    // Skip never runs FFmpeg, so a bad path doesn't stop it; the missing
    // take folder does.
    let gone = root.join("demo").join("take9999");
    let mut skip_cfg = source_copy_config(&export_dir);
    skip_cfg.ffmpeg_path = missing_ffmpeg.to_string_lossy().into_owned();
    let updates = run(take_clip(&gone), skip_cfg, false).await;
    only_refusal(
        &updates,
        &format!("Take folder not found: {}", gone.display()),
    );

    let updates = run(with_wav.clone(), h264("ffmpeg"), false).await;
    only_refusal(
        &updates,
        &format!(
            "Audio file not found: {}",
            take_folder.join("sound.wav").display()
        ),
    );

    let mut hud = take_clip(&take_folder);
    hud.clip_type = ClipType::HudOnly;
    hud.video_file = Some("video.avi".to_string());
    let updates = run(hud, h264("ffmpeg"), false).await;
    only_refusal(
        &updates,
        "HUD/alpha clips need a separate audio track (sound.wav), but this take has none.",
    );

    let updates = run(take_clip(&take_folder), h264("ffmpeg"), false).await;
    only_refusal(
        &updates,
        "No audio source for this take: no sound.wav and no audio-bearing video.",
    );

    std::fs::write(take_folder.join("sound.wav"), b"wav").unwrap();
    let mut hud = with_wav.clone();
    hud.clip_type = ClipType::HudOnly;
    hud.video_file = Some("video.avi".to_string());
    let updates = run(hud, source_copy_config(&export_dir), false).await;
    only_refusal(
        &updates,
        "Skip (keep original) isn't available for HUD/alpha clips — pick a codec to render them.",
    );
    let mut wav_and_video = with_wav.clone();
    wav_and_video.video_file = Some("video.avi".to_string());
    let updates = run(wav_and_video, source_copy_config(&export_dir), false).await;
    only_refusal(
        &updates,
        "Skip (keep original) isn't available for a take with its own separate audio track — pick a codec to render it.",
    );
    assert!(files_in(&export_dir).is_empty());
}

/// No export folder with room for the job: refused with the space it
/// needed, before anything is written.
#[tokio::test]
async fn a_job_too_big_for_every_export_folder_is_refused_with_the_space_it_needs() {
    let root = scratch("no_room");
    let (take_folder, export_dir) = take_dirs(&root);
    std::fs::write(take_folder.join("sound.wav"), b"wav").unwrap();
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    // A frame size no other test uses, since learned rates are session-wide.
    (clip.width, clip.height, clip.frame_count) = (100_003, 100_000, 1_000_000);
    let config = RenderConfig {
        target_codec: RenderCodec::H264Software,
        ..source_copy_config(&export_dir)
    };
    let needed = 100_003u64 * 100_000 * 3 * 1_000_000 + EXPORT_SAFETY_MARGIN_BYTES;
    let updates = run(clip, config, false).await;
    only_refusal(
        &updates,
        &format!(
            "Not rendered: every export folder (1) has less than {:.1} GB free once the other renders running now are counted. Free some space or add another export folder in Configuration → Render Settings.",
            needed as f64 / (1024.0 * 1024.0 * 1024.0)
        ),
    );
}

/// The only export folder can't be made: the refusal says which one it is.
#[tokio::test]
async fn an_export_folder_that_cannot_be_made_is_named() {
    let root = scratch("export_not_made");
    let (take_folder, _) = take_dirs(&root);
    std::fs::write(take_folder.join("all/video.mp4"), b"whole video").unwrap();
    let mut clip = take_clip(&take_folder);
    clip.video_file = Some("video.mp4".to_string());
    std::fs::write(root.join("a_file"), b"").unwrap();
    let exports = root.join("a_file").join("exports");
    let updates = run(clip, source_copy_config(&exports), false).await;
    let (finished, reason) = last_finished(&updates).unwrap();
    let reason = reason.unwrap();
    let named = format!("Failed to create output folder {}: ", exports.display());
    assert!(!finished && reason.starts_with(&named), "{reason}");
}

/// Custom with no arguments is refused after the export folder is
/// picked, with nothing written into it.
#[tokio::test]
async fn custom_without_arguments_is_refused() {
    let root = scratch("custom_empty");
    let (take_folder, export_dir) = take_dirs(&root);
    std::fs::write(take_folder.join("sound.wav"), b"wav").unwrap();
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    let config = RenderConfig {
        target_codec: RenderCodec::Custom,
        custom_codec_args: "   ".to_string(),
        ..source_copy_config(&export_dir)
    };
    let updates = run(clip, config, false).await;
    only_refusal(
        &updates,
        "Custom codec selected but no FFmpeg arguments were entered.",
    );
    assert!(files_in(&export_dir).is_empty());
}

/// An FFmpeg path that names a file which isn't a program: `Rendering`,
/// then the spawn error.
#[tokio::test]
async fn an_ffmpeg_that_cannot_start_reports_the_spawn_error() {
    let root = scratch("spawn_fail");
    let (take_folder, export_dir) = take_dirs(&root);
    std::fs::write(take_folder.join("sound.wav"), b"wav").unwrap();
    let not_a_program = root.join("ffmpeg.txt");
    std::fs::write(&not_a_program, b"not a program").unwrap();
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    let config = RenderConfig {
        ffmpeg_path: not_a_program.to_string_lossy().into_owned(),
        target_codec: RenderCodec::H264Software,
        ..source_copy_config(&export_dir)
    };
    let updates = run(clip, config, false).await;
    let text = describe(&updates);
    assert_eq!(text.len(), 2, "{text:?}");
    assert_eq!(text[0], "7 status Rendering");
    assert!(
        text[1].starts_with("7 finished false Failed to spawn FFmpeg process: "),
        "{text:?}"
    );
}

/// A Skip job's whole update sequence, and the file name it gets without
/// a clip name: `<demo>_<take>_all_<4 hex digits>.<source extension>`.
#[tokio::test]
async fn skip_sends_its_updates_in_order_and_names_the_file_after_the_take() {
    let root = scratch("skip_sequence");
    let (take_folder, export_dir) = take_dirs(&root);
    std::fs::write(take_folder.join("all").join("video.mkv"), b"v").unwrap();
    let mut clip = take_clip(&take_folder);
    clip.video_file = Some("video.mkv".to_string());
    let updates = run(clip, source_copy_config(&export_dir), false).await;
    assert_eq!(
        describe(&updates),
        vec![
            "7 status Rendering",
            "7 status Finished",
            "7 progress 100",
            "7 output",
            "7 finished true -",
        ]
    );
    let names = files_in(&export_dir);
    assert_eq!(names.len(), 1);
    let name = &names[0];
    let hash = name
        .strip_prefix("demo_take0000_all_")
        .and_then(|rest| rest.strip_suffix(".mkv"))
        .unwrap_or_else(|| panic!("{name}"));
    assert!(
        hash.len() == 4 && hash.chars().all(|c| c.is_ascii_hexdigit()),
        "{name}"
    );
    let output = updates.iter().find_map(|u| match u {
        RenderUpdate::OutputPath(_, p) => Some(PathBuf::from(p)),
        _ => None,
    });
    assert_eq!(output, Some(export_dir.join(name)));
}

/// Cancel set before a Skip job starts: `Cancelled`, nothing copied.
#[tokio::test]
async fn skip_cancelled_before_it_starts_copies_nothing() {
    let root = scratch("skip_cancel_first");
    let (take_folder, export_dir) = take_dirs(&root);
    std::fs::write(take_folder.join("all").join("video.mp4"), b"v").unwrap();
    let mut clip = take_clip(&take_folder);
    clip.video_file = Some("video.mp4".to_string());
    let updates = run(clip, source_copy_config(&export_dir), true).await;
    assert_eq!(
        describe(&updates),
        vec!["7 status Cancelled", "7 finished false Cancelled by user"]
    );
    assert!(files_in(&export_dir).is_empty());
}

fn real_ffmpeg() -> PathBuf {
    crate::test_support::required_test_ffmpeg()
}

/// A 10-frame BMP take with a sound.wav, made by FFmpeg.
fn make_bmp_take(ffmpeg: &Path, take_folder: &Path) {
    make_bmp_take_sized(ffmpeg, take_folder, "64x48");
}

/// [`make_bmp_take`] at a frame size: NVENC refuses frames as small as
/// 64x48.
fn make_bmp_take_sized(ffmpeg: &Path, take_folder: &Path, size: &str) {
    let made = std::process::Command::new(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi"])
        .arg("-i")
        .arg(format!("testsrc2=size={size}:rate=30:duration=0.334"))
        .args(["-frames:v", "10", "-start_number", "0"])
        .arg(take_folder.join("all").join("%05d.bmp"))
        .status()
        .unwrap();
    assert!(made.success());
    let made = std::process::Command::new(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi"])
        .args(["-i", "sine=frequency=440:duration=0.334"])
        .arg(take_folder.join("sound.wav"))
        .status()
        .unwrap();
    assert!(made.success());
}

/// Cancel set before the job looks for its FFmpeg: none is started, the row
/// never says Rendering, and nothing is written.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_ffmpeg_render_cancelled_at_once_leaves_no_file() {
    let ffmpeg = real_ffmpeg();
    let root = scratch("ffmpeg_cancel");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&ffmpeg, &take_folder);
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    let config = RenderConfig {
        ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
        target_codec: RenderCodec::H264Software,
        ..source_copy_config(&export_dir)
    };
    let updates = run(clip, config, true).await;
    assert_eq!(
        describe(&updates),
        vec!["7 status Cancelled", "7 finished false Cancelled by user"]
    );
    assert!(files_in(&export_dir).is_empty());
}

/// FFmpeg exiting with an error: `Error`, its exit code and log in the
/// message, its partial file removed.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_ffmpeg_failure_reports_its_exit_code_and_log() {
    let ffmpeg = real_ffmpeg();
    let root = scratch("ffmpeg_fail");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&ffmpeg, &take_folder);
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    let config = RenderConfig {
        ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
        target_codec: RenderCodec::Custom,
        custom_codec_args: "-c:v no_such_codec".to_string(),
        ..source_copy_config(&export_dir)
    };
    let text = describe(&run(clip, config, false).await);
    assert_eq!(text.len(), 3, "{text:?}");
    assert_eq!(text[0], "7 status Rendering");
    assert_eq!(text[1], "7 status Error");
    assert!(
        text[2].starts_with("7 finished false FFmpeg failed with exit code: ")
            && text[2].contains("no_such_codec"),
        "{text:?}"
    );
    assert!(files_in(&export_dir).is_empty());
}

/// A finished BMP render: `Rendering`, progress and speed lines while
/// FFmpeg reports, then `Finished`, 100, the output path, success.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_ffmpeg_render_reports_progress_then_finishes() {
    let ffmpeg = real_ffmpeg();
    let root = scratch("ffmpeg_ok");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&ffmpeg, &take_folder);
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    clip.clip_name = Some("bmp_take".to_string());
    let config = RenderConfig {
        ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
        target_codec: RenderCodec::H264Software,
        fps: 30,
        ..source_copy_config(&export_dir)
    };
    let text = describe(&run(clip, config, false).await);
    assert_eq!(text.first().map(String::as_str), Some("7 status Rendering"));
    assert_eq!(
        text[text.len() - 4..],
        [
            "7 status Finished",
            "7 progress 100",
            "7 output",
            "7 finished true -"
        ]
    );
    let middle = &text[1..text.len() - 4];
    assert!(middle.contains(&"7 progress 100".to_string()), "{text:?}");
    assert!(
        middle
            .iter()
            .all(|l| l.starts_with("7 progress ") || l.starts_with("7 speed ")),
        "{text:?}"
    );
    assert_eq!(files_in(&export_dir), vec!["bmp_take.mp4"]);
}

/// A whole render job finishes with each codec #1853 and #1854 changed:
/// ProRes through `prores_aw`, both NVENC choices at constant QP. Needs an
/// NVIDIA GPU as well as FFmpeg.
#[tokio::test]
#[ignore = "needs FFmpeg (DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH) and an NVIDIA GPU"]
async fn a_render_job_finishes_with_prores_aw_and_both_nvenc_choices() {
    let ffmpeg = real_ffmpeg();
    for (codec, file) in [
        (RenderCodec::ProRes422, "take.mov"),
        (RenderCodec::NvencH264, "take.mp4"),
        (RenderCodec::NvencHevc, "take.mp4"),
    ] {
        let root = scratch(&format!("ffmpeg_codec_{}", codec.to_str_id()));
        let (take_folder, export_dir) = take_dirs(&root);
        make_bmp_take_sized(&ffmpeg, &take_folder, "320x240");
        let mut clip = take_clip(&take_folder);
        clip.wav_file = Some("sound.wav".to_string());
        clip.frame_count = 10;
        clip.clip_name = Some("take".to_string());
        let config = RenderConfig {
            ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
            target_codec: codec,
            fps: 30,
            ..source_copy_config(&export_dir)
        };
        let text = describe(&run(clip, config, false).await);
        assert_eq!(
            text.last().map(String::as_str),
            Some("7 finished true -"),
            "{codec:?}: {text:?}"
        );
        assert_eq!(files_in(&export_dir), vec![file], "{codec:?}");
    }
}

/// What a render of `clip` with a real FFmpeg sends, finished.
async fn rendered(clip: ClipData, codec: RenderCodec, export_dir: &Path) -> Vec<RenderUpdate> {
    let config = RenderConfig {
        ffmpeg_path: real_ffmpeg().to_string_lossy().into_owned(),
        target_codec: codec,
        custom_codec_args: "-c:v ffv1 -t 0.1".to_string(),
        fps: 30,
        ..source_copy_config(export_dir)
    };
    let updates = run(clip, config, false).await;
    assert_eq!(last_finished(&updates), Some((true, None)), "{updates:?}");
    updates
}

/// `clip` rendered with `codec`: where its video stops short, if it does,
/// after checking that it finished. Custom's arguments keep 3 frames.
async fn stops_short_after(
    clip: ClipData,
    codec: RenderCodec,
    export_dir: &Path,
) -> Option<(usize, usize)> {
    let updates = rendered(clip, codec, export_dir).await;
    updates.iter().find_map(|u| match u {
        RenderUpdate::StopsShort(_, short) => Some((short.frames, short.of)),
        _ => None,
    })
}

/// The frame sequence in `folder` as an AVI beside it, as a take captured to
/// video holds it. Returns its path.
fn make_avi(ffmpeg: &Path, folder: &Path) -> PathBuf {
    let avi = folder.join("video.avi");
    let made = std::process::Command::new(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(["-framerate", "30", "-i"])
        .arg(folder.join("%05d.bmp"))
        .args(["-c:v", "utvideo"])
        .arg(&avi)
        .status()
        .unwrap();
    assert!(made.success());
    avi
}

/// Leaves the first `1 / part` of `file`, as a drive that failed does: its
/// header still says all of it.
fn cut_to(file: &Path, part: usize) {
    let bytes = std::fs::read(file).unwrap();
    std::fs::write(file, &bytes[..bytes.len() / part]).unwrap();
}

/// FFmpeg ends a video at a frame it can't read and exits with success: the
/// render says where, in every container, and still finishes with its video.
/// Custom arguments may cut the video themselves, so there the take's own
/// frames say it.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_render_cut_off_by_an_unreadable_frame_says_where_it_stops() {
    let codecs = [
        RenderCodec::ProRes422,
        RenderCodec::H264Software,
        RenderCodec::HuffYuv,
        RenderCodec::Custom,
    ];
    let root = scratch("ffmpeg_stops_short");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&real_ffmpeg(), &take_folder);
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    for codec in codecs {
        let whole = stops_short_after(clip.clone(), codec, &export_dir).await;
        assert_eq!(whole, None, "{codec:?}");
    }
    let sixth = take_folder.join("all").join("00005.bmp");
    std::fs::write(&sixth, b"").unwrap();
    for codec in codecs {
        let empty = stops_short_after(clip.clone(), codec, &export_dir).await;
        assert_eq!(empty, Some((5, 10)), "{codec:?}");
    }
    std::fs::remove_file(&sixth).unwrap();
    let gone = stops_short_after(clip.clone(), codecs[0], &export_dir).await;
    assert_eq!(gone, Some((5, 10)));
    // Scanned while it was being written: the 9 there now count, not the 4.
    clip.frame_count = 4;
    let grown = stops_short_after(clip, codecs[0], &export_dir).await;
    assert_eq!(grown, Some((5, 9)));
}

/// An OBS take in `take_folder`: 3 s of a 60 fps picture with its sound in
/// `all/<name>`, encoded with FFmpeg's `options`.
fn make_obs_take(ffmpeg: &Path, take_folder: &Path, name: &str, options: &[&str]) -> ClipData {
    let made = std::process::Command::new(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=64x48:rate=60"])
        .args(["-f", "lavfi", "-i", "sine=sample_rate=48000"])
        .args(["-t", "3", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac"])
        .args(options)
        .arg(take_folder.join("all").join(name))
        .status()
        .unwrap();
    assert!(made.success());
    ClipData {
        video_file: Some(name.to_string()),
        ..take_clip(take_folder)
    }
}

/// FFmpeg ends an OBS take's video where it can't read on too, and no folder
/// of frames or AVI header says how long the take is: its MP4's own track
/// does, in the same seconds as the video's.
#[tokio::test]
#[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_obs_take_cut_off_by_a_bad_read_says_where_it_stops() {
    let root = scratch("ffmpeg_obs_stops_short");
    let (take_folder, export_dir) = take_dirs(&root);
    // Its track list first, so the half that is left still says all of it.
    let front = ["-movflags", "+faststart"];
    let clip = make_obs_take(&real_ffmpeg(), &take_folder, "video.mp4", &front);
    cut_to(&take_folder.join("all").join("video.mp4"), 2);
    for codec in [
        RenderCodec::ProRes422,
        RenderCodec::H264Software,
        RenderCodec::HuffYuv,
    ] {
        let short = stops_short_after(clip.clone(), codec, &export_dir).await;
        let (frames, of) = short.unwrap_or_else(|| panic!("{codec:?}: reads as whole"));
        assert_eq!(of, 180, "{codec:?}");
        assert!((45..135).contains(&frames), "{codec:?}: {frames}");
    }
}

/// An MKV says its length nowhere this cheap to read, so nothing is marked,
/// but FFmpeg's own error is passed on.
#[tokio::test]
#[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_obs_mkv_cut_off_by_a_bad_read_may_stop_short() {
    let root = scratch("ffmpeg_obs_may_stop_short");
    let (take_folder, export_dir) = take_dirs(&root);
    let clip = make_obs_take(&real_ffmpeg(), &take_folder, "video.mkv", &[]);
    let said = "7 may stop short".to_string();
    cut_to(&take_folder.join("all").join("video.mkv"), 2);
    let cut = describe(&rendered(clip, RenderCodec::ProRes422, &export_dir).await);
    assert!(cut.contains(&said), "{cut:?}");
}

/// What OBS really leaves is never marked: frames it dropped, sound or a
/// picture that ends a little before the other, another rate, and the
/// containers it can write.
#[tokio::test]
#[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_whole_obs_take_is_whole_however_obs_wrote_it() {
    let root = scratch("ffmpeg_obs_whole");
    let (take_folder, export_dir) = take_dirs(&root);
    let dropped = "select='not(between(n,60,80))*gt(random(0),0.3)'";
    let shapes: [(&str, &[&str]); 9] = [
        ("video.mp4", &[]),
        ("video.mov", &[]),
        ("video.mkv", &[]),
        ("video.mp4", &["-vf", dropped, "-fps_mode", "vfr"]),
        ("video.mp4", &["-vf", "trim=end=2.8"]),
        ("video.mp4", &["-af", "atrim=end=2.8"]),
        ("video.mp4", &["-vf", "setpts=PTS+0.3/TB"]),
        ("video.mp4", &["-r", "300"]),
        ("video.mp4", &["-movflags", "+frag_keyframe+empty_moov"]),
    ];
    for (name, options) in shapes {
        let clip = make_obs_take(&real_ffmpeg(), &take_folder, name, options);
        for codec in [
            RenderCodec::ProRes422,
            RenderCodec::H264Software,
            RenderCodec::HuffYuv,
            RenderCodec::Custom,
        ] {
            let updates = describe(&rendered(clip.clone(), codec, &export_dir).await);
            let said_short = updates.iter().any(|u| u.contains(" stop"));
            assert!(!said_short, "{name} {options:?} {codec:?}: {updates:?}");
        }
        std::fs::remove_file(take_folder.join("all").join(name)).unwrap();
    }
}

/// Pictures beside a stream's numbered frames are none of its frames.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_whole_render_of_a_take_with_other_pictures_beside_it_is_whole() {
    let root = scratch("ffmpeg_stray_pictures");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&real_ffmpeg(), &take_folder);
    let all = take_folder.join("all");
    for stray in ["cover.bmp", "00003 - Copy.bmp"] {
        std::fs::copy(all.join("00003.bmp"), all.join(stray)).unwrap();
    }
    let clip = ClipData {
        has_no_sound: true,
        frame_count: crate::hlcr::scanner::stream_frame_count(&all),
        ..take_clip(&take_folder)
    };
    assert_eq!(clip.frame_count, 10);
    let short = stops_short_after(clip, RenderCodec::ProRes422, &export_dir).await;
    assert_eq!(short, None);
}

/// Sound that ends before the picture ends the video there (`-shortest`):
/// that video is as whole as its take.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_render_trimmed_to_shorter_sound_is_whole() {
    let root = scratch("ffmpeg_short_sound");
    let (take_folder, export_dir) = take_dirs(&root);
    let ffmpeg = real_ffmpeg();
    make_bmp_take(&ffmpeg, &take_folder);
    let made = std::process::Command::new(&ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi"])
        .args(["-i", "sine=frequency=440:duration=0.2"])
        .arg(take_folder.join("sound.wav"))
        .status()
        .unwrap();
    assert!(made.success());
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    for codec in [RenderCodec::ProRes422, RenderCodec::H264Software] {
        let short = stops_short_after(clip.clone(), codec, &export_dir).await;
        assert_eq!(short, None, "{codec:?}");
    }
}

/// A `sound.wav` the drive lost the end of ends the video too: its header
/// says how much there was.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_render_cut_by_a_cut_off_wav_says_where_it_stops() {
    let root = scratch("ffmpeg_cut_wav");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&real_ffmpeg(), &take_folder);
    cut_to(&take_folder.join("sound.wav"), 3);
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    for codec in [RenderCodec::ProRes422, RenderCodec::H264Software] {
        let short = stops_short_after(clip.clone(), codec, &export_dir).await;
        let (frames, of) = short.unwrap_or_else(|| panic!("{codec:?}: called whole"));
        assert!(frames >= 2, "{codec:?}: {frames}");
        assert_eq!(of, 10, "{codec:?}");
    }
}

/// A HUD video ends where its colour or its alpha does, frame sequence or
/// AVI, whatever codec is picked for the clip: Custom arguments are never the
/// HUD's.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_hud_render_says_where_its_colour_or_alpha_stops() {
    let root = scratch("ffmpeg_hud_stops_short");
    let (take_folder, export_dir) = take_dirs(&root);
    let ffmpeg = real_ffmpeg();
    make_bmp_take(&ffmpeg, &take_folder);
    for stream in ["hudcolor", "hudalpha"] {
        std::fs::create_dir_all(take_folder.join(stream)).unwrap();
        for frame in 0..10 {
            let name = format!("{frame:05}.bmp");
            std::fs::copy(
                take_folder.join("all").join(&name),
                take_folder.join(stream).join(&name),
            )
            .unwrap();
        }
    }
    let clip = ClipData {
        clip_type: ClipType::HudOnly,
        img_folder: "hudcolor".to_string(),
        alpha_folder: Some("hudalpha".to_string()),
        wav_file: Some("sound.wav".to_string()),
        frame_count: 10,
        ..take_clip(&take_folder)
    };
    let whole = stops_short_after(clip.clone(), RenderCodec::Custom, &export_dir).await;
    assert_eq!(whole, None);
    std::fs::remove_file(take_folder.join("hudalpha").join("00007.bmp")).unwrap();
    let alpha = stops_short_after(clip.clone(), RenderCodec::Custom, &export_dir).await;
    assert_eq!(alpha, Some((7, 10)));
    std::fs::write(take_folder.join("hudcolor").join("00004.bmp"), b"").unwrap();
    let colour = stops_short_after(clip.clone(), RenderCodec::Custom, &export_dir).await;
    assert_eq!(colour, Some((4, 10)));

    let clip = ClipData {
        video_file: Some("video.avi".to_string()),
        ..clip
    };
    let pair = ["hudcolor", "hudalpha"].map(|stream| take_folder.join(stream).join("video.avi"));
    let picture = make_avi(&ffmpeg, &take_folder.join("all"));
    let restore = || {
        for avi in &pair {
            std::fs::copy(&picture, avi).unwrap();
        }
    };
    restore();
    let whole = stops_short_after(clip.clone(), RenderCodec::Custom, &export_dir).await;
    assert_eq!(whole, None);
    for avi in &pair {
        restore();
        cut_to(avi, 2);
        let short = stops_short_after(clip.clone(), RenderCodec::Custom, &export_dir).await;
        let (frames, of) = short.unwrap_or_else(|| panic!("{avi:?}: called whole"));
        assert!((3..=6).contains(&frames), "{avi:?}: {frames}");
        assert_eq!(of, 10);
    }
}

/// An AVI take whose file ends before its header says it does.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_render_of_a_cut_off_avi_says_where_it_stops() {
    let ffmpeg = real_ffmpeg();
    let root = scratch("ffmpeg_avi_stops_short");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&ffmpeg, &take_folder);
    let avi = make_avi(&ffmpeg, &take_folder.join("all"));
    let clip = ClipData {
        video_file: Some("video.avi".to_string()),
        wav_file: Some("sound.wav".to_string()),
        frame_count: 10,
        ..take_clip(&take_folder)
    };
    let codec = RenderCodec::ProRes422;
    let whole = stops_short_after(clip.clone(), codec, &export_dir).await;
    assert_eq!(whole, None);
    cut_to(&avi, 2);
    let (frames, of) = stops_short_after(clip.clone(), codec, &export_dir)
        .await
        .unwrap();
    assert!((3..=6).contains(&frames), "{frames}");
    assert_eq!(of, 10);
    // Custom arguments may be what cut it, and an AVI's own frames can't be
    // counted cheaply.
    let custom = stops_short_after(clip, RenderCodec::Custom, &export_dir).await;
    assert_eq!(custom, None);
}

/// FFmpeg failing after it has started writing (a broken frame halfway,
/// `-xerror`): `Error` with its log, and the half-written file removed.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_ffmpeg_failure_partway_removes_the_half_written_file() {
    let ffmpeg = real_ffmpeg();
    let root = scratch("ffmpeg_fail_partway");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&ffmpeg, &take_folder);
    std::fs::write(take_folder.join("all").join("00005.bmp"), b"not a bmp").unwrap();
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    let config = RenderConfig {
        ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
        target_codec: RenderCodec::Custom,
        custom_codec_args: "-c:v ffv1 -xerror".to_string(),
        fps: 30,
        ..source_copy_config(&export_dir)
    };
    let text = describe(&run(clip, config, false).await);
    assert_eq!(text.first().map(String::as_str), Some("7 status Rendering"));
    assert_eq!(text[text.len() - 2], "7 status Error", "{text:?}");
    assert!(
        text[text.len() - 1].starts_with("7 finished false FFmpeg failed with exit code: "),
        "{text:?}"
    );
    assert!(files_in(&export_dir).is_empty());
}

/// Cancel partway through a render: the export drive stays reserved
/// while FFmpeg writes, the half-written file is removed, and the
/// reservation is released once the job ends.
#[tokio::test]
#[ignore = "needs FFmpeg: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn an_ffmpeg_render_cancelled_partway_keeps_its_reservation_till_it_ends() {
    let ffmpeg = real_ffmpeg();
    let root = scratch("ffmpeg_cancel_partway");
    let (take_folder, export_dir) = take_dirs(&root);
    make_bmp_take(&ffmpeg, &take_folder);
    let mut clip = take_clip(&take_folder);
    clip.wav_file = Some("sound.wav".to_string());
    clip.frame_count = 10;
    // `realtime` slows the 10 frames to several seconds, so the job is
    // still running when it is looked at and cancelled.
    let config = RenderConfig {
        ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
        target_codec: RenderCodec::Custom,
        custom_codec_args: "-c:v ffv1 -vf realtime=speed=0.05".to_string(),
        fps: 30,
        ..source_copy_config(&export_dir)
    };
    let reserved = |ledger: &Arc<Mutex<HashMap<PathBuf, u64>>>| -> u64 {
        ledger.lock().unwrap().values().sum()
    };
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let ledger = Arc::new(Mutex::new(HashMap::new()));
    let job = tokio::spawn(run_render_job(
        "7".to_string(),
        clip,
        config,
        tx,
        cancel.clone(),
        ledger.clone(),
    ));

    let mut updates = Vec::new();
    let started = std::time::Instant::now();
    while files_in(&export_dir).is_empty() {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "FFmpeg never wrote its output: {:?}",
            describe(&updates)
        );
        assert!(!job.is_finished(), "{:?}", describe(&drain(&rx)));
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        updates.extend(drain(&rx));
    }
    assert!(reserved(&ledger) > 0, "nothing reserved while rendering");
    cancel.store(true, Ordering::Relaxed);
    tokio::time::timeout(std::time::Duration::from_secs(10), job)
        .await
        .expect("the job did not stop on Cancel")
        .unwrap();
    updates.extend(drain(&rx));

    let text = describe(&updates);
    assert_eq!(text.first().map(String::as_str), Some("7 status Rendering"));
    assert_eq!(
        text[text.len() - 2..],
        ["7 status Cancelled", "7 finished false Cancelled by user"],
        "{text:?}"
    );
    assert!(
        text[1..text.len() - 2]
            .iter()
            .all(|l| l.starts_with("7 progress ") || l.starts_with("7 speed ")),
        "{text:?}"
    );
    assert!(files_in(&export_dir).is_empty());
    assert_eq!(reserved(&ledger), 0);
}

/// A segmented render's asks (#1451): its own drive for a resume, twice
/// the clip anywhere, then the clip alone, each on drives with `free` room.
fn segmented_asks() -> Vec<RoomAsk> {
    let (a, b) = (PathBuf::from("no-drive-a"), PathBuf::from("no-drive-b"));
    vec![
        RoomAsk {
            dirs: vec![b.clone()],
            amount: 15,
        },
        RoomAsk {
            dirs: vec![a.clone(), b.clone()],
            amount: 20,
        },
        RoomAsk {
            dirs: vec![a, b],
            amount: 10,
        },
    ]
}

fn first_fit(free_a: u64, free_b: u64) -> (Option<usize>, Option<PathBuf>, HashMap<PathBuf, u64>) {
    let mut ledger = HashMap::new();
    let free = |p: &Path| {
        Some(if p.ends_with("no-drive-a") {
            free_a
        } else {
            free_b
        })
    };
    let (fitted, reserved) = reserve_first_fit(&mut ledger, &segmented_asks(), |_| 0, free);
    (fitted, reserved.picked.map(|p| p.0), ledger)
}

/// The resume's own drive is asked first, for the clip and the segments
/// still to render, even when another drive has room for a fresh start.
#[test]
fn a_resume_reserves_on_its_own_drive_first() {
    let (fitted, dir, ledger) = first_fit(100, 16);
    assert_eq!(fitted, Some(0));
    assert_eq!(dir, Some(PathBuf::from("no-drive-b")));
    assert_eq!(ledger.values().sum::<u64>(), 15, "only the ask that fitted");
}

#[test]
fn a_fresh_start_takes_twice_the_clip_on_any_drive() {
    let (fitted, dir, _) = first_fit(21, 5);
    assert_eq!(fitted, Some(1));
    assert_eq!(dir, Some(PathBuf::from("no-drive-a")));
}

/// Room for the clip but not for the segments too (#1451 review): the
/// render goes ahead in one piece, as it did before segments.
#[test]
fn room_for_the_clip_only_falls_back_to_one_piece() {
    let (fitted, dir, ledger) = first_fit(11, 5);
    assert_eq!(fitted, Some(2));
    assert_eq!(dir, Some(PathBuf::from("no-drive-a")));
    assert_eq!(ledger.values().sum::<u64>(), 10);
}

#[test]
fn no_room_even_for_the_clip_fits_nothing() {
    let (fitted, dir, ledger) = first_fit(9, 9);
    assert_eq!((fitted, dir), (None, None));
    assert!(ledger.is_empty());
}

/// The batch's FFmpeg line (#1451): an FFmpeg that isn't there is logged as
/// unread, and the batch carries on.
#[test]
fn an_ffmpeg_that_is_not_there_is_logged_as_unread() {
    let dir = scratch("ffmpeg_version_missing");
    let missing = dir.join("ffmpeg.exe");
    let line = render_batch_start_line(&missing.to_string_lossy(), false);
    assert!(
        line.starts_with("[render] could not read the version of the FFmpeg"),
        "{line}"
    );
    assert!(line.ends_with("; resumable renders off"), "{line}");
}

/// #1739: Uncompressed RGB writes the raw frames themselves, so its
/// reservation must cover a real file: frames, sound, chunk headers, the
/// index and row padding (66 px rows pad 2 bytes). Skipped (passes) where
/// no FFmpeg runs.
#[test]
fn uncompressed_rgb_reservation_covers_the_real_file() {
    let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let dir = scratch("uncompressed_rgb_reservation");
    let wav = dir.join("take.wav");
    let made = std::process::Command::new(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "sine=duration=2:sample_rate=48000", "-ac", "2"])
        .arg(&wav)
        .status()
        .expect("FFmpeg starts");
    assert!(made.success(), "FFmpeg failed to write {}", wav.display());
    let mut clip = sized_clip(66, 50, 60, ClipType::Single);
    clip.take_folder = dir.to_string_lossy().into_owned();
    clip.wav_file = Some("take.wav".to_string());
    let config = RenderConfig {
        target_codec: RenderCodec::UncompressedRgb,
        ..RenderConfig::default()
    };
    let e = ffmpeg_args::encode_settings(false, &config).unwrap();
    let out = dir.join("clip.avi");
    let rendered = std::process::Command::new(&ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "testsrc2=size=66x50:rate=30", "-i"])
        .arg(&wav)
        .args(["-frames:v", "60"])
        .args(&e.video_args)
        .args(["-c:a", "pcm_s16le"])
        .arg(&out)
        .status()
        .expect("FFmpeg starts");
    assert!(
        rendered.success(),
        "FFmpeg failed to write {}",
        out.display()
    );
    let real = std::fs::metadata(&out).unwrap().len();
    let reserved = job_reservation_estimate(&clip, RenderCodec::UncompressedRgb, "", 300);
    assert!(
        reserved >= real,
        "reserved {reserved} bytes for a {real}-byte file"
    );
    assert!(
        real > 66 * 50 * 3 * 60,
        "the file ({real}) is bigger than its raw frames, or this test proves nothing"
    );
}

/// A take with no sound renders with a silent track (#2300), 16-bit PCM at
/// 22,050 Hz stereo: an Uncompressed RGB reservation counts its 88,200 bytes
/// a second, here 30 s (600 frames read at 20 fps). A size no other test
/// uses, so no learned rate stands in for the estimate.
#[test]
fn an_uncompressed_rgb_reservation_counts_the_silent_track() {
    let with_sound = sized_clip(77, 43, 600, ClipType::Single);
    let no_sound = ClipData {
        has_no_sound: true,
        ..with_sound.clone()
    };
    let estimate =
        |clip: &ClipData| job_reservation_estimate(clip, RenderCodec::UncompressedRgb, "", 20);
    assert_eq!(estimate(&no_sound) - estimate(&with_sound), 88_200 * 30);
}

/// A job for `clip` rendering to ProRes (or Skip) into `export_dir`.
fn job_for(clip: ClipData, export_dir: &Path, codec: RenderCodec) -> RenderJob {
    let config = RenderConfig {
        target_codec: codec,
        ..source_copy_config(export_dir)
    };
    let (tx, _rx) = mpsc::channel();
    RenderJob::new(
        "0".to_string(),
        clip,
        config,
        tx,
        Arc::new(AtomicBool::new(false)),
    )
}

/// #2300: a take with no sound has nothing to mux, and is let through to
/// render with a silent track, a HUD pair too; a take that isn't marked so
/// is still refused for want of a sound.
#[test]
fn a_take_with_no_sound_passes_the_input_checks_and_others_without_sound_do_not() {
    let root = scratch("silent_inputs");
    let take_folder = root.join("take0000");
    std::fs::create_dir_all(take_folder.join("all")).unwrap();
    let export_dir = root.join("export");
    let no_sound = |clip_type| ClipData {
        clip_type,
        has_no_sound: true,
        ..take_clip(&take_folder)
    };
    for clip_type in [ClipType::Single, ClipType::HudOnly] {
        let job = job_for(no_sound(clip_type), &export_dir, RenderCodec::ProRes);
        assert_eq!(check_inputs(&job), Ok(()), "{clip_type:?}");
    }
    let unmarked = job_for(take_clip(&take_folder), &export_dir, RenderCodec::ProRes);
    assert_eq!(
        check_inputs(&unmarked),
        Err(crate::messages::render::no_audio_source())
    );
    let hud = ClipData {
        clip_type: ClipType::HudOnly,
        video_file: Some("video.avi".to_string()),
        ..take_clip(&take_folder)
    };
    assert_eq!(
        check_inputs(&job_for(hud, &export_dir, RenderCodec::ProRes)),
        Err(crate::messages::render::hud_needs_separate_audio())
    );
}

/// The picked FFmpeg is looked for beside the async worker: a drive that is
/// slow to answer must not hold up the other renders. The runtime here has one
/// worker, so the look only sees the other task's word when it isn't on it.
#[tokio::test]
async fn a_slow_look_for_the_ffmpeg_does_not_hold_the_worker() {
    static OTHERS_RUN: AtomicBool = AtomicBool::new(false);
    let is_file = |_: &Path| {
        (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            OTHERS_RUN.load(Ordering::SeqCst)
        })
    };
    let root = scratch("slow_ffmpeg_look");
    let mut job = job_for(take_clip(&root), &root.join("export"), RenderCodec::ProRes);
    job.config.ffmpeg_path = "Z:/no-such-drive/ffmpeg.exe".to_string();
    let others = async { OTHERS_RUN.store(true, Ordering::SeqCst) };
    let (there, ()) = tokio::join!(ffmpeg_run::ffmpeg_is_there(&job, is_file), others);
    assert!(matches!(there, Ok(true)));
    let there = ffmpeg_run::ffmpeg_is_there(&job, |_| false).await;
    assert!(matches!(there, Ok(false)));
}

/// Cancel is seen while the drive is still silent.
#[tokio::test]
async fn cancel_ends_the_wait_for_a_slow_look_for_the_ffmpeg() {
    static CANCEL_SEEN: AtomicBool = AtomicBool::new(false);
    // Ends as soon as the test is done with it, or after 5 s if it waits.
    let is_file = |_: &Path| {
        (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            CANCEL_SEEN.load(Ordering::SeqCst)
        })
    };
    let root = scratch("cancelled_ffmpeg_look");
    let mut job = job_for(take_clip(&root), &root.join("export"), RenderCodec::ProRes);
    job.config.ffmpeg_path = "Z:/no-such-drive/ffmpeg.exe".to_string();
    let started = std::time::Instant::now();
    let (there, ()) = tokio::join!(ffmpeg_run::ffmpeg_is_there(&job, is_file), async {
        job.cancel.store(true, Ordering::Relaxed);
    });
    let waited = started.elapsed();
    CANCEL_SEEN.store(true, Ordering::SeqCst);
    assert!(there.is_err());
    assert!(waited < std::time::Duration::from_secs(3), "{waited:?}");
}

/// The same for an export folder on a share that doesn't answer.
#[tokio::test]
async fn cancel_ends_the_wait_for_a_slow_look_at_the_export_folders() {
    static CANCEL_SEEN: AtomicBool = AtomicBool::new(false);
    let look = |dirs: &[PathBuf]| {
        for _ in 0..500 {
            if CANCEL_SEEN.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        dirs.to_vec()
    };
    let root = scratch("cancelled_folder_look");
    let job = job_for(take_clip(&root), &root.join("export"), RenderCodec::ProRes);
    let started = std::time::Instant::now();
    let (folders, ()) = tokio::join!(unplugged::folders_for(&job, look), async {
        job.cancel.store(true, Ordering::Relaxed);
    });
    let waited = started.elapsed();
    CANCEL_SEEN.store(true, Ordering::SeqCst);
    assert!(folders.is_err());
    assert!(waited < std::time::Duration::from_secs(3), "{waited:?}");
}

/// A render cancelled during the look ends as cancelled, not as one that
/// found no FFmpeg.
#[tokio::test]
async fn a_render_cancelled_during_the_ffmpeg_look_is_not_a_failed_one() {
    let root = scratch("cancelled_not_failed");
    let config = RenderConfig {
        target_codec: RenderCodec::ProRes,
        ffmpeg_path: "Z:/no-such-drive/ffmpeg.exe".to_string(),
        ..source_copy_config(&root.join("export"))
    };
    for (cancelled, reason) in [
        (true, crate::messages::render::CANCELLED.to_string()),
        (
            false,
            crate::messages::render::ffmpeg_not_found_at(&config.ffmpeg_path),
        ),
    ] {
        let (tx, rx) = mpsc::channel();
        run_render_job(
            "0".to_string(),
            take_clip(&root),
            config.clone(),
            tx,
            Arc::new(AtomicBool::new(cancelled)),
            Arc::new(Mutex::new(HashMap::new())),
        )
        .await;
        let ended = rx.try_iter().find_map(|update| match update {
            RenderUpdate::Finished(_, false, reason) => reason,
            _ => None,
        });
        assert_eq!(ended, Some(reason));
    }
}

/// Skip would copy a video with no sound track: refused for a take with no
/// sound, with a reason that says so (#2300).
#[test]
fn skip_is_refused_for_a_take_with_no_sound() {
    let root = scratch("silent_skip");
    let take_folder = root.join("take0000");
    std::fs::create_dir_all(take_folder.join("all")).unwrap();
    let clip = ClipData {
        video_file: Some("video.avi".to_string()),
        has_no_sound: true,
        ..take_clip(&take_folder)
    };
    assert!(!super::super::scanner::clip_is_skip_eligible(&clip));
    let job = job_for(clip, &root.join("export"), RenderCodec::SourceCopy);
    assert_eq!(
        check_inputs(&job),
        Err(crate::messages::render::skip_not_without_sound())
    );
}

/// #2300 end to end: an HLAE frame sequence with no `sound.wav` is found by
/// the scan and renders to a clip with a sound track, instead of being left
/// out. Skipped (passes) where no FFmpeg runs.
#[tokio::test]
async fn a_take_with_no_sound_is_scanned_and_renders_with_a_sound_track() {
    let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let root = scratch("silent_end_to_end");
    let take_folder = root.join("dodstudio_chain_01_b0").join("take0000");
    let stream = take_folder.join("all");
    std::fs::create_dir_all(&stream).unwrap();
    let made = std::process::Command::new(&ffmpeg)
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=size=64x48:rate=300", "-frames:v", "150"])
        .args(["-start_number", "0"])
        .arg(stream.join("%05d.bmp"))
        .status()
        .unwrap();
    assert!(made.success());
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).unwrap();

    let (tx, clips) = mpsc::channel();
    let (status_tx, _status) = mpsc::channel();
    super::super::scanner::scan_folder_background(vec![root.to_path_buf()], tx, status_tx);
    let clips: Vec<ClipData> = clips.try_iter().collect();
    assert_eq!(clips.len(), 1, "{clips:?}");
    assert!(clips[0].has_no_sound);

    let config = RenderConfig {
        ffmpeg_path: ffmpeg.to_string_lossy().into_owned(),
        target_codec: RenderCodec::H264Software,
        ..source_copy_config(&export_dir)
    };
    let updates = run(clips[0].clone(), config, false).await;
    assert_eq!(last_finished(&updates), Some((true, None)), "{updates:?}");
    let out = updates
        .iter()
        .find_map(|u| match u {
            RenderUpdate::OutputPath(_, p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    let probe = std::process::Command::new(&ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(&out)
        .output()
        .unwrap();
    let report = String::from_utf8_lossy(&probe.stderr);
    assert!(
        report
            .lines()
            .any(|l| l.contains("Audio:") && l.contains("22050 Hz")),
        "{report}"
    );
    assert!(report.contains("Duration: 00:00:00.5"), "{report}");
}

/// A HUD video is never made with the Custom codec's arguments, so one that
/// cuts the video there takes the kill times off the clip's render alone.
#[test]
fn custom_arguments_that_cut_the_video_leave_a_huds_kill_times() {
    use crate::hlcr::kill_times::NoKillTimes;
    use crate::hlcr::take_meta::{self, SessionMeta};
    use crate::hlcr::take_plan::{PlannedKill, TakePlan};

    let root = scratch("hud_custom_kill_times");
    let mut meta = SessionMeta::new("s", 300);
    meta.plan = Some(TakePlan {
        length_secs: 10.0,
        kill_offsets_secs: vec![2.0],
        sped_up: Vec::new(),
        lead_secs: None,
        kills: vec![PlannedKill {
            at_secs: 2.0,
            headshot: false,
            weapon: "K98".to_string(),
        }],
    });
    take_meta::write(&root, &meta).unwrap();
    let kill_times = |clip_type| {
        let clip = ClipData {
            clip_type,
            ..take_clip(&root)
        };
        let config = RenderConfig {
            target_codec: RenderCodec::Custom,
            custom_codec_args: "-ss 2 -c:v ffv1".to_string(),
            ..source_copy_config(&root)
        };
        let (tx, _rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        RenderJob::new("0".to_string(), clip, config, tx, cancel).kill_times
    };
    assert_eq!(kill_times(ClipType::Single), Err(NoKillTimes::Retimed));
    assert_eq!(kill_times(ClipType::HudOnly), Ok("v1//2.000,,K98".into()));
}
