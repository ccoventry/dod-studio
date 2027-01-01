use std::path::PathBuf;

use super::*;
use crate::hlcr::take_listing::EntryKind;
use crate::hlcr::take_meta::{RenderAttempt, SessionMeta};
use crate::hlcr::take_verdict::{Note, Outcome, Refusal};
use crate::obs::take_state;
use crate::test_support::{Scratch, test_ffmpeg};

/// Every take here is planned, and recorded by the game, as 1 s at 100 fps.
const FPS: i32 = 100;
const FRAMES: u32 = 100;

const ALL_MODES: [CaptureMode; 4] = [
    CaptureMode::FrameSequence,
    CaptureMode::DirectToVideo,
    CaptureMode::Obs,
    CaptureMode::Agr,
];

/// A test wav's byte rate, small so a second of sound is a small file.
const WAV_BYTES_PER_SEC: u32 = 1000;

fn summary() -> ClipSummary {
    ClipSummary {
        start: Some(5.0),
        stop: Some(6.0),
        frames: Some(FRAMES),
        markers: vec!["START_RECORD".to_string(), "STOP_RECORD".to_string()],
        ..ClipSummary::default()
    }
}

fn heard() -> Heard {
    Heard {
        game: Some(summary()),
        ..Heard::default()
    }
}

fn take(block: &Path, mode: CaptureMode) -> TakeToRead<'_> {
    TakeToRead {
        block_folder: block,
        mode,
        capture_fps: FPS,
        plan: None,
        settings: None,
        heard: heard(),
    }
}

/// [`gather`] for a take whose video must not be probed: every mode but OBS.
fn gather_unprobed(take: &TakeToRead) -> Gathered {
    gather(take, &mut |video| {
        panic!("{} was probed", video.display());
    })
}

/// [`gather`] for an OBS take whose video runs `secs` with sound.
fn gather_obs(take: &TakeToRead, secs: f64) -> Gathered {
    gather(take, &mut |_| {
        Ok(VideoReport {
            secs,
            has_audio: true,
        })
    })
}

fn parts(gathered: &Gathered) -> (&TakeEvidence, &[Unread]) {
    match gathered {
        Gathered::Take(take) => (&take.evidence, &take.unread),
        Gathered::RenderedAndDeleted => panic!("the take was taken for a rendered one"),
    }
}

fn movie(gathered: &Gathered) -> MovieFiles {
    match parts(gathered).0.files {
        TakeFiles::FrameSequence(files) | TakeFiles::DirectToVideo(files) => files,
        ref other => panic!("not a movie: {other:?}"),
    }
}

fn obs(gathered: &Gathered) -> ObsFiles {
    match parts(gathered).0.files {
        TakeFiles::Obs(files) => files,
        ref other => panic!("not an OBS take: {other:?}"),
    }
}

fn notes(answer: Answer) -> Vec<Note> {
    match answer {
        Answer::Judged(TakeVerdict {
            outcome: Outcome::Captured(notes),
            ..
        }) => notes,
        other => panic!("not captured: {other:?}"),
    }
}

fn refusal(answer: Answer) -> Refusal {
    match answer {
        Answer::Judged(TakeVerdict {
            outcome: Outcome::NotCaptured(refusal),
            ..
        }) => refusal,
        other => panic!("not refused: {other:?}"),
    }
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A wav whose header says `said_bytes` of sound over `bytes` of it.
fn wav(said_bytes: u32, bytes: u32) -> Vec<u8> {
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&[1, 0, 1, 0]); // PCM, mono
    wav.extend_from_slice(&WAV_BYTES_PER_SEC.to_le_bytes());
    wav.extend_from_slice(&WAV_BYTES_PER_SEC.to_le_bytes()); // byte rate
    wav.extend_from_slice(&[1, 0, 8, 0]);
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&said_bytes.to_le_bytes());
    wav.resize(wav.len() + bytes as usize, 0);
    wav
}

fn whole_wav() -> Vec<u8> {
    wav(WAV_BYTES_PER_SEC, WAV_BYTES_PER_SEC)
}

/// An AVI's header with a video stream of `frames`.
fn avi(frames: u32) -> Vec<u8> {
    let mut strh = b"vids".to_vec();
    strh.resize(56, 0);
    strh[32..36].copy_from_slice(&frames.to_le_bytes());
    let mut avi = b"RIFF\0\0\0\0AVI LIST\0\0\0\0hdrlstrh".to_vec();
    avi.extend_from_slice(&(strh.len() as u32).to_le_bytes());
    avi.extend_from_slice(&strh);
    avi
}

fn write_frames(stream: &Path, frames: u32) {
    for frame in 0..frames {
        write(&stream.join(format!("{frame:05}.bmp")), b"BM");
    }
}

/// A whole direct-to-video take in `block`'s `take0000`.
fn write_video_take(block: &Path) {
    write(&block.join("take0000/all/video.avi"), &avi(FRAMES));
    write(&block.join("take0000/sound.wav"), &whole_wav());
}

fn write_obs_take(block: &Path) {
    write(&block.join("take0000/all/video.mp4"), b"an mp4");
}

/// Every path under `folder` with its bytes, to show that reading a take
/// leaves it as it was.
fn snapshot(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = crate::sys::folder_walk::Walker::new()
        .files(folder)
        .into_iter()
        .map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    files.sort();
    files
}

// --- movies ---------------------------------------------------------------

#[test]
fn a_whole_frame_sequence_is_read_and_captured() {
    let block = Scratch::new("evidence_sequence");
    write_frames(&block.join("take0000/all"), FRAMES);
    write(&block.join("take0000/sound.wav"), &whole_wav());
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::FrameSequence));
    assert_eq!(
        movie(&gathered),
        MovieFiles {
            video: Measure::Known(u64::from(FRAMES)),
            sound: Sound::Finished(Some(1.0)),
            capture_fps: 100,
        }
    );
    assert!(matches!(
        parts(&gathered).0.files,
        TakeFiles::FrameSequence(_)
    ));
    assert_eq!(notes(gathered.answer()), vec![]);
}

#[test]
fn a_whole_direct_to_video_take_is_read_and_captured() {
    let block = Scratch::new("evidence_video");
    write_video_take(block.path());
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    assert_eq!(
        movie(&gathered).video,
        Measure::Known(u64::from(FRAMES)),
        "from the AVI's header"
    );
    assert!(matches!(
        parts(&gathered).0.files,
        TakeFiles::DirectToVideo(_)
    ));
    assert_eq!(notes(gathered.answer()), vec![]);
}

#[test]
fn reading_a_take_changes_nothing_in_its_folder() {
    let block = Scratch::new("evidence_read_only");
    write_video_take(block.path());
    write_obs_take(&block.join("obs"));
    take_state::save(
        &block.join("obs"),
        ObsTakeState {
            salvaged: true,
            ..ObsTakeState::default()
        },
    );
    write(&block.join("agr/a.agr"), &[1; 40]);
    write(&block.join("agr/take0000/sound.wav"), &whole_wav());
    let before = snapshot(block.path());
    gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    gather_unprobed(&take(block.path(), CaptureMode::FrameSequence));
    gather_obs(&take(&block.join("obs"), CaptureMode::Obs), 1.0);
    gather_unprobed(&take(&block.join("agr"), CaptureMode::Agr));
    assert_eq!(snapshot(block.path()), before);
}

/// HLAE writes each stream with an FFmpeg of its own, so one can stop alone.
#[test]
fn a_hud_stream_that_stopped_alone_makes_the_take_short() {
    let block = Scratch::new("evidence_short_hud");
    write_video_take(block.path());
    write(&block.join("take0000/hudcolor/video.avi"), &avi(FRAMES));
    write(&block.join("take0000/hudalpha/video.avi"), &avi(40));
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    assert_eq!(
        refusal(gathered.answer()),
        Refusal::FewerFrames {
            file_frames: 40,
            game_frames: FRAMES
        }
    );
}

/// Whatever there is, or isn't, to hold it to: the game's frames, the sound,
/// neither.
#[test]
fn a_video_with_no_frames_is_never_captured() {
    let block = Scratch::new("evidence_unfinished_avi");
    let sound = block.join("take0000/sound.wav");
    for unfinished in [avi(0), Vec::new()] {
        write(&block.join("take0000/all/video.avi"), &unfinished);
        for wav in [Some(whole_wav()), Some(wav(0, 0)), None] {
            match wav {
                Some(wav) => write(&sound, &wav),
                None => std::fs::remove_file(&sound).unwrap(),
            }
            for game in [Some(summary()), None] {
                let mut take = take(block.path(), CaptureMode::DirectToVideo);
                take.heard.game = game;
                let gathered = gather_unprobed(&take);
                assert_eq!(movie(&gathered).video, Measure::Known(0));
                assert_eq!(refusal(gathered.answer()), Refusal::EmptyVideo);
            }
        }
    }
}

/// HLAE's FFmpeg for one stream never started, or its frames are lost.
#[test]
fn a_stream_folder_with_no_video_beside_whole_ones_leaves_the_take_untold() {
    let block = Scratch::new("evidence_empty_stream");
    write_video_take(block.path());
    std::fs::create_dir_all(block.join("take0000/hudcolor")).unwrap();
    write(&block.join("take0000/hudalpha/00007.bmp"), b"BM");
    // Not a stream, and nothing to say.
    write(&block.join("take0000/notes/notes.txt"), b"mine");
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    let streams = ["hudalpha", "hudcolor"].map(|name| Unread::Stream(name.to_string()));
    assert_eq!(gathered.answer(), Answer::CantTell(streams.to_vec()));
}

#[test]
fn a_sound_never_finished_refuses_the_take() {
    let block = Scratch::new("evidence_unfinished_wav");
    write_video_take(block.path());
    write(
        &block.join("take0000/sound.wav"),
        &wav(0, WAV_BYTES_PER_SEC),
    );
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    assert_eq!(refusal(gathered.answer()), Refusal::SoundUnfinished);
}

#[test]
fn sound_with_no_picture_anywhere_is_no_video() {
    let block = Scratch::new("evidence_no_video");
    write(&block.join("take0000/sound.wav"), &whole_wav());
    std::fs::create_dir_all(block.join("take0000/all")).unwrap();
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    assert_eq!(parts(&gathered).1, []);
    assert_eq!(refusal(gathered.answer()), Refusal::NoVideo);
}

#[test]
fn a_take_with_its_sound_export_off_is_captured_with_the_note() {
    let block = Scratch::new("evidence_no_sound");
    write(&block.join("take0000/all/video.avi"), &avi(FRAMES));
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    assert_eq!(notes(gathered.answer()), vec![Note::NoSound]);
}

fn unix_ms_now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.unwrap().as_millis() as u64
}

/// A take record with one render, as it stands in the block folder.
fn write_render(block: &Path, render: RenderAttempt) {
    let mut record = SessionMeta::new("s", 60);
    record.renders.push(render);
    take_meta::write(block, &record).unwrap();
}

/// The video or frames were rendered and removed, and the sound and the empty
/// stream folder stayed: FFmpeg did start.
#[test]
fn a_take_with_only_its_sound_left_after_its_render_was_rendered() {
    let whose = Answer::CantTell(vec![Unread::WhoseRender]);
    for mode in [CaptureMode::DirectToVideo, CaptureMode::FrameSequence] {
        let block = Scratch::new("evidence_sound_left");
        write_video_take(block.path());
        let movie_take = take(block.path(), mode);
        let after = |render| {
            write_render(block.path(), render);
            gather_unprobed(&movie_take).answer()
        };
        let render = |take: Option<&str>, video: &str| RenderAttempt {
            take: take.map(str::to_string),
            output_path: format!("D:/out/{video}"),
            started_unix_ms: unix_ms_now(),
            ..finished_render()
        };
        // While the video is there, it is judged.
        assert_eq!(notes(after(render(None, "clip.mp4"))), vec![]);
        std::fs::remove_file(block.join("take0000/all/video.avi")).unwrap();
        // An older build named no take.
        for named in [None, Some("take0000")] {
            let rendered = after(render(named, "clip.mp4"));
            assert_eq!(rendered, Answer::RenderedAndDeleted);
        }
        let failed = RenderAttempt {
            outcome: RenderOutcome::Failed,
            ..render(None, "clip.mp4")
        };
        for other in [failed, render(Some("take0000_old"), "clip.mp4")] {
            assert_eq!(refusal(after(other)), Refusal::NoVideo);
        }
        // From before the sound was written: another recording's, or its own
        // by a clock that is off.
        let before = RenderAttempt {
            started_unix_ms: 1,
            ..render(None, "clip.mp4")
        };
        assert_eq!(after(before), whose);
        // With another take there, a render that names none goes by its
        // video's name.
        write(&block.join("take0001/sound.wav"), &whole_wav());
        let name = block.path().file_name().unwrap().to_string_lossy();
        let of = |take: &str| render(None, &format!("{name}_{take}_all_1a2b.mp4"));
        assert_eq!(after(of("take0001")), Answer::RenderedAndDeleted);
        assert_eq!(refusal(after(of("take0000"))), Refusal::NoVideo);
        assert_eq!(after(render(None, "clip.mp4")), whose);
        write(&block.join(take_meta::TAKE_FILE), b"{\"format\":2,");
        let untold = Answer::CantTell(vec![Unread::TakeRecord]);
        assert_eq!(gather_unprobed(&movie_take).answer(), untold);
    }
}

#[test]
fn a_take_right_in_its_block_folder_with_only_its_sound_left_was_rendered() {
    let block = Scratch::new("evidence_sound_left_flat");
    write(&block.join("sound.wav"), &whole_wav());
    std::fs::create_dir_all(block.join("all")).unwrap();
    write_render(
        block.path(),
        RenderAttempt {
            started_unix_ms: unix_ms_now(),
            ..finished_render()
        },
    );
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    assert_eq!(
        gather_unprobed(&direct).answer(),
        Answer::RenderedAndDeleted
    );
}

/// An AGR take's folder holds nothing but its sound until that is moved
/// beside the `.agr`.
#[test]
fn an_agr_take_is_captured_whatever_its_record_says() {
    let block = Scratch::new("evidence_agr_record");
    write(&block.join("a.agr"), &[1; 40]);
    write(&block.join("take0000/sound.wav"), &whole_wav());
    let agr = take(block.path(), CaptureMode::Agr);
    let whole = gather_unprobed(&agr).answer();
    assert!(matches!(&whole, Answer::Judged(verdict) if verdict.is_captured()));
    write(&block.join(take_meta::TAKE_FILE), b"{\"format\":2,");
    assert_eq!(gather_unprobed(&agr).answer(), whole);
}

/// The older take stays when only the newest was rendered and deleted: it is
/// not the take the batch heard of.
#[test]
fn a_newest_take_rendered_and_deleted_beside_an_older_one_is_not_judged_by_it() {
    let block = Scratch::new("evidence_newest_rendered");
    write(&block.join("take0000/sound.wav"), &whole_wav());
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    let record = |take: Option<&str>, outcome| {
        let mut record = SessionMeta::new("s", 60);
        record.renders.push(RenderAttempt {
            take: take.map(str::to_string),
            outcome,
            ..finished_render()
        });
        take_meta::write(block.path(), &record).unwrap();
    };
    // As a render writes it down.
    let newest = block.join("take0001");
    write(&newest.join("all/video.avi"), &avi(FRAMES));
    take_meta::write(block.path(), &SessionMeta::new("s", 60)).unwrap();
    take_meta::record_render_start(&newest, &finished_render()).unwrap();
    take_meta::record_render_end(&newest, &finished_render()).unwrap();
    std::fs::remove_dir_all(&newest).unwrap();
    let gathered = gather_unprobed(&direct);
    assert_eq!(gathered.answer(), Answer::RenderedAndDeleted);
    // A render of a copy or of a take in a folder below, and one that failed,
    // say nothing of a newer take.
    for (named, outcome) in [
        (Some("take0000 - Copy"), RenderOutcome::Finished),
        (Some("take0000/take0001"), RenderOutcome::Finished),
        (Some("take0001"), RenderOutcome::Failed),
    ] {
        record(named, outcome);
        assert_eq!(refusal(gather_unprobed(&direct).answer()), Refusal::NoVideo);
    }
    // Nor does the older take's own render, or one that names none, and both
    // started before its sound was written.
    let whose = Answer::CantTell(vec![Unread::WhoseRender]);
    for named in [Some("take0000"), None] {
        record(named, RenderOutcome::Finished);
        assert_eq!(gather_unprobed(&direct).answer(), whose);
    }
    // A copy of the older take is not the newest.
    record(Some("take0001"), RenderOutcome::Finished);
    write(&block.join("take0000 - Copy/sound.wav"), &whole_wav());
    let gathered = gather_unprobed(&direct);
    assert_eq!(gathered.answer(), Answer::RenderedAndDeleted);
    // Only the copy is left: nothing says which came first.
    std::fs::remove_dir_all(block.join("take0000")).unwrap();
    assert_eq!(refusal(gather_unprobed(&direct).answer()), Refusal::NoVideo);
    // The newer take is still there: it is the one judged.
    write(&newest.join("all/video.avi"), &avi(FRAMES));
    let gathered = gather_unprobed(&direct);
    assert_eq!(movie(&gathered).video, Measure::Known(FRAMES.into()));
}

#[test]
fn the_newest_take_folder_is_the_take_whatever_it_holds() {
    let block = Scratch::new("evidence_newest");
    write_video_take(block.path());
    write(&block.join("take0001/all/video.avi"), &avi(10));
    write(&block.join("take0001/sound.wav"), &whole_wav());
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    assert_eq!(movie(&gather_unprobed(&direct)).video, Measure::Known(10));
    // Only its sound: its own FFmpeg never started.
    write(&block.join("take0002/sound.wav"), &whole_wav());
    assert_eq!(refusal(gather_unprobed(&direct).answer()), Refusal::NoVideo);
    // Nothing Studio knows: not passed over for the older one.
    write(&block.join("take0003/odd.bin"), b"odd");
    assert_eq!(
        gather_unprobed(&direct).answer(),
        Answer::CantTell(vec![Unread::UnknownFiles])
    );
}

#[test]
fn a_take_nobody_recorded_is_nothing_on_disk() {
    let block = Scratch::new("evidence_empty");
    // What a batch leaves for a clip that never recorded: folders and
    // Studio's own file.
    std::fs::create_dir_all(block.join("take0000/all")).unwrap();
    take_meta::write(block.path(), &SessionMeta::new("s", FPS)).unwrap();
    for folder in [block.path().to_path_buf(), block.join("not_made")] {
        for mode in ALL_MODES {
            let gathered = gather_unprobed(&take(&folder, mode));
            assert_eq!(parts(&gathered).1, []);
            assert_eq!(refusal(gathered.answer()), Refusal::NothingOnDisk);
        }
    }
}

// --- what can't be read ---------------------------------------------------

/// The evidence kept for a take that couldn't be looked at must never refuse
/// it by itself: that would be a guess about files nobody read.
#[test]
fn a_take_that_cannot_be_looked_at_is_never_judged_by_its_files() {
    let block = Scratch::new("evidence_gone");
    for (folder, unread) in [
        (BlockFolder::DriveGone, Unread::DriveGone),
        (
            BlockFolder::Unreadable("Access is denied.".to_string()),
            Unread::Folder("Access is denied.".to_string()),
        ),
    ] {
        for mode in ALL_MODES {
            let gathered = gather_from(&take(block.path(), mode), folder.clone(), &mut |_| {
                panic!("nothing to probe")
            });
            assert_eq!(gathered.answer(), Answer::CantTell(vec![unread.clone()]));
        }
    }
}

/// What the batch heard still refuses a take nobody can look at.
#[test]
fn a_clip_cut_short_on_a_drive_that_went_away_is_cut_short() {
    let block = Scratch::new("evidence_gone_cut");
    let mut take = take(block.path(), CaptureMode::DirectToVideo);
    take.heard.cut_short = Some(CutShortBy::DriveGone);
    let gathered = gather_from(&take, BlockFolder::DriveGone, &mut |_| unreachable!());
    assert_eq!(
        refusal(gathered.answer()),
        Refusal::CutShort(CutShortBy::DriveGone)
    );
}

/// The drive is unplugged mid-batch and the batch ends: the clips after that
/// one have no take on it to look for.
#[test]
fn a_clip_never_reached_on_a_drive_that_went_away_was_never_reached() {
    let block = Scratch::new("evidence_gone_unreached");
    for (reach, expected) in [
        (Reach::NotReached, Refusal::NotReached),
        (Reach::SkippedByGame, Refusal::SkippedByGame),
    ] {
        for mode in ALL_MODES {
            let mut take = take(block.path(), mode);
            take.heard = Heard {
                reach,
                ..Heard::default()
            };
            for folder in [
                BlockFolder::DriveGone,
                BlockFolder::Unreadable("denied".to_string()),
            ] {
                let gathered = gather_from(&take, folder, &mut |_| unreachable!());
                assert_eq!(refusal(gathered.answer()), expected);
            }
            // The hook's summary says it was reached after all.
            take.heard.game = Some(summary());
            let gathered = gather_from(&take, BlockFolder::DriveGone, &mut |_| unreachable!());
            assert_eq!(gathered.answer(), Answer::CantTell(vec![Unread::DriveGone]));
        }
    }
}

#[test]
fn a_clip_cut_or_failed_on_a_gone_drive_was_reached_whatever_else_is_said() {
    let block = Scratch::new("evidence_gone_reached");
    let mut obs = take(block.path(), CaptureMode::Obs);
    let answer = |take: &TakeToRead| {
        gather_from(take, BlockFolder::DriveGone, &mut |_| unreachable!()).answer()
    };
    obs.heard = Heard {
        reach: Reach::NotReached,
        cut_short: Some(CutShortBy::DriveGone),
        ..Heard::default()
    };
    let cut = Refusal::CutShort(CutShortBy::DriveGone);
    assert_eq!(refusal(answer(&obs)), cut);
    obs.heard = Heard {
        reach: Reach::NotReached,
        obs: ObsHeard {
            stopped: true,
            ..ObsHeard::default()
        },
        ..Heard::default()
    };
    assert_eq!(answer(&obs), Answer::CantTell(vec![Unread::DriveGone]));
}

#[test]
fn files_in_a_shape_studio_does_not_know_are_not_nothing_recorded() {
    let block = Scratch::new("evidence_unknown");
    write(&block.join("take0000/all/2026-12-29 01-02-03.flv"), b"flv");
    for mode in ALL_MODES {
        let gathered = gather_unprobed(&take(block.path(), mode));
        assert_eq!(
            gathered.answer(),
            Answer::CantTell(vec![Unread::UnknownFiles])
        );
    }
}

/// Not a take whose FFmpeg never started: frames of another format, or none
/// where the first should be.
#[test]
fn frames_studio_cannot_read_beside_the_sound_are_not_no_video() {
    for (tag, frame) in [("tga", "00000.tga"), ("late", "00001.bmp")] {
        let block = Scratch::new(format!("evidence_odd_frames_{tag}"));
        write(&block.join("take0000/sound.wav"), &whole_wav());
        write(&block.join("take0000/all").join(frame), b"a frame");
        let gathered = gather_unprobed(&take(block.path(), CaptureMode::FrameSequence));
        assert_eq!(
            gathered.answer(),
            Answer::CantTell(vec![Unread::UnknownFiles])
        );
    }
}

#[test]
fn a_sound_with_no_readable_header_leaves_a_whole_video_untold() {
    let block = Scratch::new("evidence_odd_wav");
    write_video_take(block.path());
    write(&block.join("take0000/sound.wav"), b"not a wav");
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    assert_eq!(
        gather_unprobed(&direct).answer(),
        Answer::CantTell(vec![Unread::SoundLength])
    );
    // A video short of the game's frames is refused all the same.
    write(&block.join("take0000/all/video.avi"), &avi(50));
    assert!(matches!(
        refusal(gather_unprobed(&direct).answer()),
        Refusal::FewerFrames { .. }
    ));
}

#[test]
fn a_video_whose_frames_nothing_counts_is_untold() {
    let block = Scratch::new("evidence_not_avi");
    write(&block.join("take0000/all/video.mkv"), b"mkv");
    write(&block.join("take0000/hudcolor/video.mkv"), b"mkv");
    write(&block.join("take0000/sound.wav"), &whole_wav());
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    let not_an_avi = |stream: &str| Unread::Video {
        stream: stream.to_string(),
        why: crate::messages::take_verdict::NOT_AN_AVI.to_string(),
    };
    assert_eq!(
        gathered.answer(),
        Answer::CantTell(vec![not_an_avi("all"), not_an_avi("hudcolor")])
    );
}

/// Listed, and gone by the time it is read: neither passed over nor empty.
#[test]
fn a_video_that_went_after_the_listing_is_untold() {
    let block = Scratch::new("evidence_went");
    write_video_take(block.path());
    write(&block.join("take0000/hudcolor/video.avi"), &avi(FRAMES));
    let folder = look_at(block.path(), &Disk::real());
    std::fs::remove_file(block.join("take0000/hudcolor/video.avi")).unwrap();
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    let gathered = gather_from(&direct, folder, &mut |_| unreachable!());
    assert!(matches!(
        gathered.answer(),
        Answer::CantTell(unread)
            if matches!(&unread[..], [Unread::Video { stream, .. }] if stream == "hudcolor")
    ));
}

/// HLAE's FFmpeg, or a virus scan, can hold the file.
#[cfg(windows)]
#[test]
fn a_video_another_program_holds_is_untold_not_empty() {
    use std::os::windows::fs::OpenOptionsExt;
    let block = Scratch::new("evidence_held");
    write_video_take(block.path());
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(block.join("take0000/all/video.avi"))
        .unwrap();
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::DirectToVideo));
    assert_eq!(movie(&gathered).video, Measure::Unread);
    assert!(matches!(gathered.answer(), Answer::CantTell(_)));
}

#[test]
fn an_unknown_capture_rate_matters_only_without_the_games_frames() {
    let block = Scratch::new("evidence_no_rate");
    write_video_take(block.path());
    let mut take = take(block.path(), CaptureMode::DirectToVideo);
    take.capture_fps = 0;
    assert_eq!(notes(gather_unprobed(&take).answer()), vec![]);
    take.heard.game = None;
    assert_eq!(
        gather_unprobed(&take).answer(),
        Answer::CantTell(vec![Unread::CaptureRate])
    );
}

// --- rendered while capturing ---------------------------------------------

/// From JSON, not a literal, so a field added to it later needs no change here.
fn finished_render() -> RenderAttempt {
    serde_json::from_value(serde_json::json!({
        "started_unix_ms": 1,
        "stream": "all",
        "codec": "x264",
        "fps": 60,
        "outcome": "finished",
    }))
    .expect("a render")
}

#[test]
fn a_take_rendered_and_deleted_is_not_a_missing_one() {
    let block = Scratch::new("evidence_rendered");
    let meta = |outcome| SessionMeta {
        renders: vec![RenderAttempt {
            outcome,
            ..finished_render()
        }],
        ..SessionMeta::new("s", FPS)
    };
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    take_meta::write(block.path(), &meta(RenderOutcome::Finished)).unwrap();
    assert_eq!(
        gather_unprobed(&direct).answer(),
        Answer::RenderedAndDeleted
    );
    // A render that didn't finish deletes nothing: the take is missing.
    take_meta::write(block.path(), &meta(RenderOutcome::Failed)).unwrap();
    assert_eq!(
        refusal(gather_unprobed(&direct).answer()),
        Refusal::NothingOnDisk
    );
    // A rendered take still there is judged like any other.
    take_meta::write(block.path(), &meta(RenderOutcome::Finished)).unwrap();
    write_video_take(block.path());
    assert_eq!(notes(gather_unprobed(&direct).answer()), vec![]);
}

/// Files are still there, nobody read them: not a take that was deleted.
#[test]
fn a_rendered_take_that_cannot_be_read_is_untold_not_deleted() {
    let block = Scratch::new("evidence_rendered_unread");
    write_video_take(block.path());
    let record = SessionMeta {
        renders: vec![finished_render()],
        ..SessionMeta::new("s", FPS)
    };
    take_meta::write(block.path(), &record).unwrap();
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    let unreadable = BlockFolder::Unreadable("denied".to_string());
    let gathered = gather_from(&direct, unreadable, &mut |_| unreachable!());
    assert_eq!(
        gathered.answer(),
        Answer::CantTell(vec![Unread::Folder("denied".to_string())])
    );
    // The record on the drive can't speak for a drive that isn't there.
    let gathered = gather_from(&direct, BlockFolder::DriveGone, &mut |_| unreachable!());
    assert_eq!(gathered.answer(), Answer::CantTell(vec![Unread::DriveGone]));
}

/// Delete Take removes the block folder and keeps the record in app data.
#[test]
fn a_rendered_take_whose_folder_studio_removed_needs_no_drive() {
    let root = Scratch::new("evidence_rendered_kept");
    take_record::use_store_for_test(&root.join("store"));
    let block = root.join("session/block");
    let record = SessionMeta {
        renders: vec![finished_render()],
        ..SessionMeta::new("s", FPS)
    };
    take_record::keep(&block, &record).unwrap();
    let direct = take(&block, CaptureMode::DirectToVideo);
    for folder in [BlockFolder::Empty, BlockFolder::DriveGone] {
        let gathered = gather_from(&direct, folder, &mut |_| unreachable!());
        assert_eq!(gathered.answer(), Answer::RenderedAndDeleted);
    }
}

#[test]
fn a_kept_record_that_cannot_be_read_is_untold() {
    let root = Scratch::new("evidence_kept_bad");
    let store = root.join("store");
    take_record::use_store_for_test(&store);
    let block = root.join("session/block");
    let direct = take(&block, CaptureMode::DirectToVideo);
    assert_eq!(
        refusal(gather_unprobed(&direct).answer()),
        Refusal::NothingOnDisk,
        "no record at all"
    );
    take_record::keep(&block, &SessionMeta::new("s", FPS)).unwrap();
    let kept = crate::sys::folder_walk::Walker::new().files(&store);
    assert_eq!(kept.len(), 1);
    let untold = Answer::CantTell(vec![Unread::TakeRecord]);
    std::fs::write(&kept[0], b"{").unwrap();
    assert_eq!(gather_unprobed(&direct).answer(), untold);
    // Only the half-moved copy is there, and it can't be opened either.
    std::fs::remove_file(&kept[0]).unwrap();
    std::fs::create_dir(kept[0].with_extension("json.partial")).unwrap();
    assert_eq!(gather_unprobed(&direct).answer(), untold);
}

/// A power cut can leave only the partial the take file was written as: a
/// whole one answers for the file, a cut-off one can't say.
#[test]
fn an_empty_block_with_only_a_partial_record_is_judged_by_it_when_it_is_whole() {
    let block = Scratch::new("evidence_partial_record");
    let partial = block.join(take_meta::TAKE_FILE_PARTIAL);
    let mut record = SessionMeta::new("s", 60);
    record.renders.push(finished_render());
    write(&partial, &serde_json::to_vec(&record).unwrap());
    for mode in ALL_MODES {
        let gathered = gather_unprobed(&take(block.path(), mode));
        assert_eq!(gathered.answer(), Answer::RenderedAndDeleted);
    }
    write(&partial, b"{\"format\":2,");
    for mode in ALL_MODES {
        let gathered = gather_unprobed(&take(block.path(), mode));
        assert_eq!(
            gathered.answer(),
            Answer::CantTell(vec![Unread::TakeRecord])
        );
    }
}

/// An older Studio's crash mid-write left it cut off, and it is all a rendered
/// and deleted take left.
#[test]
fn an_empty_block_with_an_unreadable_record_is_untold() {
    let block = Scratch::new("evidence_bad_record");
    write(&block.join(take_meta::TAKE_FILE), b"{\"format\":2,");
    for mode in ALL_MODES {
        let gathered = gather_unprobed(&take(block.path(), mode));
        assert_eq!(
            gathered.answer(),
            Answer::CantTell(vec![Unread::TakeRecord])
        );
    }
    // Not even for a clip the batch says it never reached: its state file may
    // say otherwise.
    take_state::note_cut_by_batch_end(block.path());
    let mut unreached = take(block.path(), CaptureMode::Obs);
    unreached.heard = Heard {
        reach: Reach::NotReached,
        ..Heard::default()
    };
    assert_eq!(
        refusal(gather_unprobed(&unreached).answer()),
        Refusal::CutShort(CutShortBy::Stopped)
    );
    // Beside a take that reads, the record isn't asked.
    write_video_take(block.path());
    let direct = take(block.path(), CaptureMode::DirectToVideo);
    assert_eq!(notes(gather_unprobed(&direct).answer()), vec![]);
}

// --- OBS ------------------------------------------------------------------

#[test]
fn a_whole_obs_take_is_read_and_captured() {
    let block = Scratch::new("evidence_obs");
    write_obs_take(block.path());
    let mut probed = Vec::new();
    let gathered = gather(&take(block.path(), CaptureMode::Obs), &mut |video| {
        probed.push(video.to_path_buf());
        Ok(VideoReport {
            secs: 1.0,
            has_audio: true,
        })
    });
    assert_eq!(probed, [block.join("take0000/all").join("video.mp4")]);
    assert_eq!(
        obs(&gathered),
        ObsFiles {
            start: ObsStart::OnTime,
            salvaged: false,
            stopped: true,
            video: Measure::Known(1.0),
            has_audio: true,
            lead_ms: None,
            lead_prompt: false,
        }
    );
    assert_eq!(notes(gathered.answer()), vec![]);
}

#[test]
fn an_obs_take_is_refused_for_what_its_state_file_says() {
    let whole = ObsTakeState::default();
    let block = Scratch::new("evidence_obs_state");
    write_obs_take(block.path());
    for (state, expected) in [
        (
            ObsTakeState {
                not_recorded: true,
                ..whole
            },
            Refusal::ObsNotRecorded,
        ),
        (
            ObsTakeState {
                started_late_ms: Some(605),
                ..whole
            },
            Refusal::ObsStartedLate { ms: 605 },
        ),
        (
            ObsTakeState {
                salvaged: true,
                ..whole
            },
            Refusal::ObsSalvaged,
        ),
        (
            ObsTakeState {
                recording: true,
                ..whole
            },
            Refusal::ObsNotStopped,
        ),
        (
            ObsTakeState {
                cut_by_batch_end: true,
                ..whole
            },
            Refusal::CutShort(CutShortBy::Stopped),
        ),
    ] {
        take_state::save(block.path(), state);
        let gathered = gather_obs(&take(block.path(), CaptureMode::Obs), 1.0);
        assert_eq!(refusal(gathered.answer()), expected);
    }
}

/// The fault that failed OBS can fail the state file's write too.
#[test]
fn what_the_batch_heard_of_obs_counts_without_the_state_file() {
    let block = Scratch::new("evidence_obs_heard");
    write_obs_take(block.path());
    let quiet = ObsHeard::default();
    for (heard, expected) in [
        (
            ObsHeard {
                not_recorded: true,
                ..quiet
            },
            Refusal::ObsNotRecorded,
        ),
        (
            ObsHeard {
                started_late_ms: Some(40),
                ..quiet
            },
            Refusal::ObsStartedLate { ms: 40 },
        ),
        (
            ObsHeard {
                salvaged: true,
                ..quiet
            },
            Refusal::ObsSalvaged,
        ),
    ] {
        let mut take = take(block.path(), CaptureMode::Obs);
        take.heard.obs = heard;
        assert_eq!(refusal(gather_obs(&take, 1.0).answer()), expected);
    }
}

/// The write that clears "recording" can fail alone.
#[test]
fn a_stop_the_batch_saw_counts_over_a_state_file_left_behind() {
    let block = Scratch::new("evidence_obs_left_behind");
    write_obs_take(block.path());
    let left_behind = ObsTakeState {
        recording: true,
        lead_ms: Some(400),
        ..ObsTakeState::default()
    };
    take_state::save(block.path(), left_behind);
    let mut take = take(block.path(), CaptureMode::Obs);
    take.heard.obs.stopped = true;
    let gathered = gather_obs(&take, 1.0);
    assert_eq!(notes(gathered.answer()), vec![]);
    assert_eq!(obs(&gathered).lead_ms, None, "not this recording's");
}

#[test]
fn the_late_start_the_batch_heard_is_named_over_the_files() {
    let block = Scratch::new("evidence_obs_both_late");
    write_obs_take(block.path());
    let late = ObsTakeState {
        started_late_ms: Some(605),
        ..ObsTakeState::default()
    };
    take_state::save(block.path(), late);
    let mut take = take(block.path(), CaptureMode::Obs);
    take.heard.obs.started_late_ms = Some(40);
    assert_eq!(
        refusal(gather_obs(&take, 1.0).answer()),
        Refusal::ObsStartedLate { ms: 40 }
    );
}

#[test]
fn what_ended_the_batch_is_named_over_the_state_files_word() {
    let block = Scratch::new("evidence_obs_cancel");
    write_obs_take(block.path());
    take_state::note_cut_by_batch_end(block.path());
    let mut take = take(block.path(), CaptureMode::Obs);
    take.heard.cut_short = Some(CutShortBy::Cancel);
    assert_eq!(
        refusal(gather_obs(&take, 1.0).answer()),
        Refusal::CutShort(CutShortBy::Cancel)
    );
}

/// A failed write can leave an earlier recording's lead-in in the file.
#[test]
fn the_lead_in_on_file_counts_only_for_a_recording_that_ended_as_planned() {
    let block = Scratch::new("evidence_obs_lead");
    write_obs_take(block.path());
    let led = ObsTakeState {
        lead_ms: Some(400),
        lead_prompt: true,
        ..ObsTakeState::default()
    };
    let lead_read = |state: ObsTakeState, heard: ObsHeard| {
        take_state::save(block.path(), state);
        let mut take = take(block.path(), CaptureMode::Obs);
        take.heard.obs = heard;
        let files = obs(&gather_obs(&take, 1.0));
        (files.lead_ms, files.lead_prompt)
    };
    let quiet = ObsHeard::default();
    assert_eq!(lead_read(led, quiet), (Some(400), true));
    let not_prompt = ObsTakeState {
        lead_prompt: false,
        ..led
    };
    assert_eq!(lead_read(not_prompt, quiet), (Some(400), false));
    for state in [
        ObsTakeState {
            recording: true,
            ..led
        },
        ObsTakeState {
            salvaged: true,
            ..led
        },
        ObsTakeState {
            started_late_ms: Some(300),
            ..led
        },
    ] {
        assert_eq!(lead_read(state, quiet), (None, false), "{state:?}");
    }
    let salvaged = ObsHeard {
        salvaged: true,
        ..quiet
    };
    assert_eq!(lead_read(led, salvaged), (None, false));
}

#[test]
fn an_obs_state_file_that_does_not_read_leaves_the_take_untold() {
    let block = Scratch::new("evidence_obs_bad_state");
    write_obs_take(block.path());
    write(&block.join(take_state::FILE), b"{\"recording\":");
    // Far too short, and still not refused: how much lead-in the file should
    // hold isn't known.
    let gathered = gather_obs(&take(block.path(), CaptureMode::Obs), 0.1);
    assert_eq!(gathered.answer(), Answer::CantTell(vec![Unread::ObsState]));
}

#[test]
fn an_obs_video_whose_length_cannot_be_read_is_untold() {
    let block = Scratch::new("evidence_obs_unprobed");
    write_obs_take(block.path());
    let obs_take = take(block.path(), CaptureMode::Obs);
    let gathered = gather(&obs_take, &mut |_| Err("no FFmpeg".to_string()));
    assert_eq!(
        gathered.answer(),
        Answer::CantTell(vec![Unread::Video {
            stream: "all".to_string(),
            why: "no FFmpeg".to_string(),
        }])
    );
}

/// A plan from before #2357 holds no lead-in, so a good take would read as a
/// second too long.
#[test]
fn an_old_obs_plan_gets_the_lead_in_its_capture_used() {
    let block = Scratch::new("evidence_obs_old_plan");
    write_obs_take(block.path());
    let plan: TakePlan =
        serde_json::from_str(r#"{"length_secs":1.0,"kill_offsets_secs":[]}"#).unwrap();
    let settings = CaptureSettings {
        mode: CaptureMode::Obs.to_str_id().to_string(),
        before: 5.0,
        ..CaptureSettings::default()
    };
    let mut take = take(block.path(), CaptureMode::Obs);
    take.plan = Some(&plan);
    let lead = |take: &TakeToRead| {
        let gathered = gather_obs(take, 2.0);
        let plan = parts(&gathered).0.plan.clone();
        plan.unwrap().lead_secs
    };
    assert_eq!(lead(&take), None, "with nothing to say how it was captured");
    take.settings = Some(&settings);
    assert_eq!(lead(&take), Some(1.0));
    // 1 s of clip and 1 s of lead-in: 1.4 s is short of it, not of the clip.
    assert!(matches!(
        refusal(gather_obs(&take, 1.4).answer()),
        Refusal::ObsVideoShort { .. }
    ));
}

/// Skipped (passes) where no FFmpeg runs.
#[tokio::test]
async fn ffmpeg_reads_an_obs_videos_length_and_sound() {
    let Some(ffmpeg) = test_ffmpeg() else {
        eprintln!("no FFmpeg: set DODSTUDIO_TEST_FFMPEG to run this test");
        return;
    };
    let folder = Scratch::new("evidence_obs_probe");
    let make = |name: &str, sound: bool| {
        let mut args = vec!["-y", "-loglevel", "error", "-f", "lavfi", "-i"];
        args.push("testsrc2=size=64x48:rate=30:duration=2");
        if sound {
            args.extend(["-f", "lavfi", "-i", "sine=duration=2", "-c:a", "pcm_s16le"]);
        }
        args.extend(["-c:v", "mjpeg", name]);
        let made = std::process::Command::new(&ffmpeg)
            .current_dir(folder.path())
            .args(args)
            .status()
            .unwrap();
        assert!(made.success());
        folder.join(name)
    };
    let cancel = AtomicBool::new(false);
    let with_sound = make("with_sound.mkv", true);
    let report = probe_obs_video(&ffmpeg, &with_sound, &cancel)
        .await
        .unwrap();
    assert!((report.secs - 2.0).abs() < 0.1, "{} s", report.secs);
    assert!(report.has_audio);
    let silent = make("silent.mkv", false);
    let report = probe_obs_video(&ffmpeg, &silent, &cancel).await.unwrap();
    assert!(!report.has_audio);
    // The longest track is the file's length: the sound here.
    let made = std::process::Command::new(&ffmpeg)
        .current_dir(folder.path())
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=size=64x48:rate=30:duration=1", "-f", "lavfi"])
        .args(["-i", "sine=duration=3", "-c:v", "mjpeg", "-c:a"])
        .args(["pcm_s16le", "long_sound.mkv"])
        .status()
        .unwrap();
    assert!(made.success());
    let report = probe_obs_video(&ffmpeg, &folder.join("long_sound.mkv"), &cancel)
        .await
        .unwrap();
    assert!((report.secs - 3.0).abs() < 0.1, "{} s", report.secs);
    // A file cut off before it says anything.
    let cut = folder.join("cut.mp4");
    std::fs::write(&cut, b"\0\0\0\x18ftypisom").unwrap();
    assert_eq!(
        probe_obs_video(&ffmpeg, &cut, &cancel).await,
        Err(crate::messages::take_verdict::NO_VIDEO_LENGTH.to_string())
    );
}

// --- AGR ------------------------------------------------------------------

#[test]
fn an_agr_take_is_read_with_its_sound_moved_or_not() {
    let block = Scratch::new("evidence_agr");
    write(&block.join("chain_01_b0.agr"), &[1; 40]);
    let agr_take = take(block.path(), CaptureMode::Agr);
    assert_eq!(
        notes(gather_unprobed(&agr_take).answer()),
        vec![Note::NoSound]
    );
    write(&block.join("take0000/sound.wav"), &whole_wav());
    let files = TakeFiles::Agr(AgrFiles {
        agr: AgrFile::HasFrames,
        sound: Sound::Finished(Some(1.0)),
    });
    assert_eq!(parts(&gather_unprobed(&agr_take)).0.files, files);
    // As `agr_take::place_take_sound` leaves it.
    let placed = block.join("chain_01_b0.wav");
    std::fs::rename(block.join("take0000/sound.wav"), &placed).unwrap();
    assert_eq!(parts(&gather_unprobed(&agr_take)).0.files, files);
    write(&placed, &wav(0, 500));
    assert_eq!(
        refusal(gather_unprobed(&agr_take).answer()),
        Refusal::SoundUnfinished
    );
    // A newer one still to be moved is the take's, and the only one asked.
    write(&block.join("take0000/sound.wav"), &whole_wav());
    assert_eq!(parts(&gather_unprobed(&agr_take)).0.files, files);
}

#[test]
fn an_agr_file_with_frames_counts_beside_an_empty_one() {
    let block = Scratch::new("evidence_agr_two");
    let header = [1; agr_take::AGR_HEADER_BYTES as usize];
    write(&block.join("a.agr"), &header);
    write(&block.join("b.AGR"), &[1; 40]);
    write(&block.join("c.agr"), &header);
    let agr_take = take(block.path(), CaptureMode::Agr);
    assert_eq!(
        notes(gather_unprobed(&agr_take).answer()),
        vec![Note::NoSound]
    );
}

#[test]
fn an_agr_sound_that_cannot_be_read_is_untold() {
    let block = Scratch::new("evidence_agr_bad_sound");
    write(&block.join("chain_01_b0.agr"), &[1; 40]);
    write(&block.join("take0000/sound.wav"), b"not a wav");
    let gathered = gather_unprobed(&take(block.path(), CaptureMode::Agr));
    assert_eq!(
        gathered.answer(),
        Answer::CantTell(vec![Unread::SoundLength])
    );
}

/// Listed, and gone or closed to Studio when it is looked at.
#[test]
fn an_agr_file_that_cannot_be_looked_at_is_untold() {
    let block = Scratch::new("evidence_agr_unread");
    let disk = Disk {
        list: &|folder| Ok(vec![(folder.join("chain_01_b0.agr"), EntryKind::File)]),
        drive_answers: &|_| true,
    };
    let agr_take = take(block.path(), CaptureMode::Agr);
    let folder = look_at(block.path(), &disk);
    let gathered = gather_from(&agr_take, folder, &mut |_| unreachable!());
    assert!(matches!(
        gathered.answer(),
        Answer::CantTell(unread) if matches!(unread[..], [Unread::Agr(_)])
    ));
}

#[test]
fn an_agr_file_with_only_its_header_recorded_nothing() {
    let block = Scratch::new("evidence_agr_empty");
    let header = [1; agr_take::AGR_HEADER_BYTES as usize];
    write(&block.join("chain_01_b0.agr"), &header);
    let agr_take = take(block.path(), CaptureMode::Agr);
    assert_eq!(
        refusal(gather_unprobed(&agr_take).answer()),
        Refusal::AgrEmpty
    );
}

// --- reach ----------------------------------------------------------------

#[test]
fn a_clip_the_batch_never_reached_says_so() {
    let block = Scratch::new("evidence_not_reached");
    let mut take = take(block.path(), CaptureMode::DirectToVideo);
    take.heard = Heard {
        reach: Reach::NotReached,
        ..Heard::default()
    };
    assert_eq!(
        refusal(gather_unprobed(&take).answer()),
        Refusal::NotReached
    );
}
