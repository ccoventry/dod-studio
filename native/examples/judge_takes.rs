//! What the one rule for Captured (#1674) says of takes already on disk.
//!
//!     judge_takes <capture folder, session or take folder>... [--ffmpeg <ffmpeg.exe>]
//!
//! Finds every take under the folders, reads each with
//! `hlcr::take_evidence::gather` and prints what its files hold and the rule's
//! answer. Read-only. Without `--ffmpeg` it runs the `ffmpeg` on the PATH,
//! which only OBS takes need.
//!
//! How a take was captured is read from its `dodstudio_take.json`. Studio
//! writes that only for a take it counts as captured, so a failed capture has
//! none, and the rule can't be asked about it: such a take is named as
//! skipped, with the reason, and so is a folder that can't be listed.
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
use native::hlcr::take_meta::{self, SessionMeta, TAKE_FILE_PARTIAL};
use native::hlcr::take_verdict::{Measure, Outcome, TakeFiles};
use native::patch::CaptureMode;
use native::shared::paths::CHAIN_DEMO_PREFIX;
use native::sys::folder_walk::{Found, Kind, Step, Walker};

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
    let mut skipped = 0usize;
    for block in takes_under(&folders) {
        let name = short_name(&block);
        let (meta, mode) = match recorded(&block) {
            Ok(recorded) => recorded,
            Err(why) => {
                skipped += 1;
                println!("{name}: SKIPPED: {why}");
                continue;
            }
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
        "Captured {}, not captured {}, can't tell {}, rendered and deleted {}, skipped {skipped}",
        counts[0], counts[1], counts[2], counts[3]
    );
}

/// The block folders in `folders` and up to three folders down (a capture
/// folder's sessions, their blocks, their takes), in order. Names each folder
/// that can't be listed, as the takes in it are missing from the answer.
fn takes_under(folders: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut blocks = BTreeSet::new();
    for folder in folders {
        // A take folder is read through the block folder it is in.
        let is_take = has_take_number(folder);
        let root = folder.parent().filter(|_| is_take).unwrap_or(folder);
        name_unlisted(root);
        if is_block_name(root) {
            blocks.insert(root.to_path_buf());
        }
        Walker::new().max_depth(4).walk(root, &mut |found| {
            blocks.extend(block_by(found));
            let parent_is_take = found.path.parent().is_some_and(has_take_number);
            if found.kind != Kind::Dir || parent_is_take {
                // A stream's frames say nothing here.
                return Step::Skip;
            }
            name_unlisted(&found.path);
            Step::Enter
        });
    }
    blocks
}

/// The block folder that an entry of a walk shows: by its own name, by HLAE's
/// numbered take folder in it, or by a file of Studio's or an AGR recording.
fn block_by(found: &Found) -> Option<PathBuf> {
    let path = found.path.as_path();
    let block = if found.kind == Kind::File {
        let is_agr = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("agr"));
        let is_studios = path.file_name().is_some_and(take_meta::is_metadata);
        path.parent().filter(|_| is_agr || is_studios)
    } else if has_take_number(path) {
        path.parent()
    } else {
        Some(path).filter(|path| is_block_name(path))
    };
    block.map(Path::to_path_buf)
}

/// Whether a folder has the name Studio gives a block's, whatever is in it.
fn is_block_name(folder: &Path) -> bool {
    file_name(folder).starts_with(CHAIN_DEMO_PREFIX)
}

/// Whether a folder's name is `take` and digits, as HLAE numbers takes. A
/// capture folder can be called `takes`.
fn has_take_number(folder: &Path) -> bool {
    let name = file_name(folder).to_lowercase();
    let digits = name.strip_prefix("take").unwrap_or_default();
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn name_unlisted(folder: &Path) {
    if let Err(e) = std::fs::read_dir(folder) {
        println!("{}: CAN'T BE LISTED: {e}", short_name(folder));
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// `<session>/<take>`: enough to find a take by, and no path of this PC.
fn short_name(block: &Path) -> String {
    let session = block.parent().map(file_name).unwrap_or_default();
    format!("{session}/{}", file_name(block))
}

/// What Studio recorded of the take in `block`, or why there is nothing to
/// judge it by.
fn recorded(block: &Path) -> Result<(SessionMeta, CaptureMode), &'static str> {
    let unreadable = "its dodstudio_take.json can't be read, or a newer Studio wrote it";
    let meta = match take_meta::read_exact(&[block]) {
        Ok(Some(meta)) => meta,
        Ok(None) if block.join(TAKE_FILE_PARTIAL).exists() => return Err(unreadable),
        Ok(None) => {
            return Err(
                "it has no dodstudio_take.json, which Studio writes only for a take it counts as \
                 captured",
            );
        }
        Err(_) => return Err(unreadable),
    };
    let id = meta
        .settings
        .as_ref()
        .map(|settings| settings.mode.clone())
        .or(meta.capture_mode.clone())
        .filter(|id| !id.is_empty())
        .ok_or("its dodstudio_take.json doesn't say how it was captured")?;
    Ok((meta, CaptureMode::from_str_id(&id)))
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
