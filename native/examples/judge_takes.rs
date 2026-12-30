//! What the one rule for Captured (#1674) says of takes already on disk.
//!
//!     judge_takes <capture folder, session or take folder>... [--ffmpeg <ffmpeg.exe>]
//!
//! Finds every take with a `dodstudio_take.json` or an OBS state file under
//! the folders, reads each with `hlcr::take_evidence::gather` and prints what
//! its files hold and the rule's answer. Read-only. Without `--ffmpeg` it runs
//! the `ffmpeg` on the PATH, which only OBS takes need.
//!
//! The hook's summary of a clip lives in the batch that recorded it, not
//! beside the take, so a take is judged without one: a movie against its own
//! sound, or its plan when it has none, and an OBS take's length isn't judged
//! at all. Its length is printed with the plan's, to compare.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a dev-only probe, where a panic is the error report"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use native::hlcr::take_evidence::{Answer, Gathered, Heard, TakeToRead, gather, probe_obs_video};
use native::hlcr::take_meta::{self, SessionMeta, TAKE_FILE, TAKE_FILE_PARTIAL};
use native::hlcr::take_verdict::{Measure, Outcome, TakeFiles};
use native::patch::CaptureMode;
use native::sys::folder_walk::Walker;

fn main() {
    let mut folders = Vec::new();
    let mut ffmpeg = PathBuf::from("ffmpeg");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--ffmpeg" {
            ffmpeg = args.next().expect("--ffmpeg needs a path").into();
        } else {
            folders.push(PathBuf::from(arg));
        }
    }
    assert!(!folders.is_empty(), "name a capture folder to read");

    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let never = AtomicBool::new(false);
    let mut probe = |video: &Path| runtime.block_on(probe_obs_video(&ffmpeg, video, &never));

    let mut counts = [0usize; 4];
    for block in takes_under(&folders) {
        let name = short_name(&block);
        let Some((meta, mode)) = recorded(&block) else {
            println!("{name}: how it was captured isn't recorded, skipped");
            continue;
        };
        let take = TakeToRead {
            block_folder: &block,
            mode,
            capture_fps: meta.capture_fps,
            plan: meta.plan.as_ref(),
            settings: meta.settings.as_ref(),
            heard: Heard::default(),
        };
        let gathered = gather(&take, &mut probe);
        let (kind, words) = answer_words(&gathered.answer());
        counts[kind] += 1;
        println!("{name}: {words}");
        println!("    {}", evidence_words(&gathered, mode));
    }
    println!(
        "Captured {}, not captured {}, can't tell {}, rendered and deleted {}",
        counts[0], counts[1], counts[2], counts[3]
    );
}

/// The block folders under `folders` that Studio left a note in, in order.
fn takes_under(folders: &[PathBuf]) -> BTreeSet<PathBuf> {
    folders
        .iter()
        .flat_map(|folder| Walker::new().max_depth(4).files(folder))
        .filter(|file| file.file_name().is_some_and(take_meta::is_metadata))
        .filter_map(|file| file.parent().map(Path::to_path_buf))
        .collect()
}

/// `<session>/<take>`: enough to find a take by, and no path of this PC.
fn short_name(block: &Path) -> String {
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    format!(
        "{}/{}",
        block.parent().map(name).unwrap_or_default(),
        name(block)
    )
}

fn recorded(block: &Path) -> Option<(SessionMeta, CaptureMode)> {
    if ![TAKE_FILE, TAKE_FILE_PARTIAL]
        .iter()
        .any(|name| block.join(name).is_file())
    {
        return None;
    }
    let meta = take_meta::read_for_take(block)?;
    let id = meta
        .settings
        .as_ref()
        .map(|settings| settings.mode.clone())
        .or(meta.capture_mode.clone())
        .filter(|id| !id.is_empty())?;
    Some((meta, CaptureMode::from_str_id(&id)))
}

fn answer_words(answer: &Answer) -> (usize, String) {
    match answer {
        Answer::Judged(verdict) => match (&verdict.outcome, verdict.not_captured_reason()) {
            (Outcome::Captured(notes), _) if notes.is_empty() => (0, "Captured".to_string()),
            (Outcome::Captured(notes), _) => (0, format!("Captured, with {notes:?}")),
            (_, reason) => (1, format!("NOT CAPTURED: {}", reason.unwrap_or_default())),
        },
        Answer::CantTell(unread) => {
            let lines: Vec<String> = unread.iter().map(|what| what.reason()).collect();
            (2, format!("CAN'T TELL: {}", lines.join("; ")))
        }
        Answer::RenderedAndDeleted => (3, "Rendered and deleted".to_string()),
    }
}

/// What the files hold, with the video's length beside the plan's.
fn evidence_words(gathered: &Gathered, mode: CaptureMode) -> String {
    let Gathered::Take(take) = gathered else {
        return "no picture left to read".to_string();
    };
    let evidence = &take.evidence;
    let video_secs = match evidence.files {
        TakeFiles::FrameSequence(movie) | TakeFiles::DirectToVideo(movie) => match movie.video {
            Measure::Known(frames) if movie.capture_fps > 0 => {
                Some(frames as f64 / f64::from(movie.capture_fps))
            }
            _ => None,
        },
        TakeFiles::Obs(obs) => match obs.video {
            Measure::Known(secs) => Some(secs),
            _ => None,
        },
        TakeFiles::Agr(_) => None,
    };
    let secs = |secs: Option<f64>| secs.map_or("?".to_string(), |secs| format!("{secs:.3} s"));
    let planned = evidence.plan.as_ref().map(|plan| plan.video_length_secs());
    format!(
        "{}, video {} of {} planned, {:?}",
        mode.to_str_id(),
        secs(video_secs),
        secs(planned),
        evidence.files
    )
}
