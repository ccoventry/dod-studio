//! What the one rule for Captured (#1674) says of takes already on disk.
//!
//!     judge_takes <capture folder, session or take folder>... [--ffmpeg <ffmpeg.exe>]
//!
//! Finds every take under the folders, reads each with
//! `hlcr::take_evidence::gather` and prints what its files hold and the rule's
//! answer. Read-only. Without `--ffmpeg` it runs the `ffmpeg` on the PATH,
//! which only OBS takes need.
//!
//! How a take was captured is read from its `dodstudio_take.json`. A capture
//! that failed usually has none, as Studio writes it once it counts a take as
//! captured, and the rule can't be asked about a take without one: it is named
//! as skipped, with the reason. So is a folder that can't be listed, and a link
//! to another folder than a block's, which isn't followed unless it is named
//! here itself.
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

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use native::hlcr::take_cleanup::folder_key;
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
    let mut found = Takes::default();
    for folder in &folders {
        found.look_under(folder);
    }
    for (key, block) in &found.blocks {
        let name = short_name(block);
        let unlisted = found.not_looked_in.remove(key);
        let (meta, mode) = match recorded(block) {
            Ok(recorded) => recorded,
            Err(why) => {
                skipped += 1;
                let why = unlisted.map_or(why.to_string(), |(_, why)| why);
                println!("{name}: SKIPPED: {why}");
                continue;
            }
        };
        let take = TakeToRead {
            block_folder: block,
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
    for (key, link) in &found.links {
        if !found.roots.contains(key) {
            println!("{}: NOT LOOKED IN: it is a link", short_name(link));
        }
    }
    for (folder, why) in found.not_looked_in.values() {
        println!("{}: NOT LOOKED IN: {why}", short_name(folder));
    }
    println!(
        "Captured {}, not captured {}, can't tell {}, rendered and deleted {}, skipped {skipped}",
        counts[0], counts[1], counts[2], counts[3]
    );
}

/// The takes found, and what couldn't be looked in, each by `folder_key` so
/// folders named twice count once.
#[derive(Default)]
struct Takes {
    blocks: BTreeMap<String, PathBuf>,
    /// The folders looked under.
    roots: BTreeSet<String>,
    /// Links that a walk passed by. Takes behind one are missing from the
    /// answer, unless it is a root too.
    links: BTreeMap<String, PathBuf>,
    /// Folders that can't be listed, with the reason.
    not_looked_in: BTreeMap<String, (PathBuf, String)>,
}

impl Takes {
    /// Looks for block folders in `folder` and up to three folders down: a
    /// capture folder's sessions, their blocks, their takes.
    fn look_under(&mut self, folder: &Path) {
        let folder = std::path::absolute(folder).expect("a folder's whole path");
        // A take folder is read through the block folder it is in.
        let is_take = has_take_number(&folder);
        let root = folder.parent().filter(|_| is_take).unwrap_or(&folder);
        if is_block_name(root) {
            self.add(root);
        }
        self.roots.insert(key(root));
        self.list(root);
        Walker::new().max_depth(4).walk(root, &mut |found| {
            let block = block_by(found);
            if let Some(block) = block {
                self.add(block);
            }
            let parent_is_take = found.path.parent().is_some_and(has_take_number);
            if found.kind == Kind::File || parent_is_take {
                // A stream's frames say nothing here.
                return Step::Skip;
            }
            if found.kind == Kind::Link && block.is_none() {
                self.links.insert(key(&found.path), found.path.clone());
                return Step::Skip;
            }
            self.list(&found.path);
            // The walk enters no link: a block's is read by `gather`.
            Step::Enter
        });
    }

    fn add(&mut self, block: &Path) {
        self.blocks.insert(key(block), block.to_path_buf());
    }

    fn list(&mut self, folder: &Path) {
        if let Err(e) = std::fs::read_dir(folder) {
            let entry = (folder.to_path_buf(), format!("it can't be listed: {e}"));
            self.not_looked_in.insert(key(folder), entry);
        }
    }
}

fn key(folder: &Path) -> String {
    folder_key(&folder.to_string_lossy())
}

/// The block folder that an entry of a walk shows: by its own name, by HLAE's
/// numbered take folder in it, or by a file of Studio's or an AGR recording.
fn block_by(found: &Found) -> Option<&Path> {
    let path = found.path.as_path();
    if found.kind == Kind::File {
        let is_agr = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("agr"));
        let is_studios = path.file_name().is_some_and(take_meta::is_metadata);
        path.parent().filter(|_| is_agr || is_studios)
    } else if has_take_number(path) {
        path.parent()
    } else {
        Some(path).filter(|path| is_block_name(path))
    }
}

/// Whether a folder has the name Studio gives a block's, whatever is in it.
fn is_block_name(folder: &Path) -> bool {
    file_name(folder).starts_with(CHAIN_DEMO_PREFIX)
}

/// Whether a folder's name is `take` and four digits or more, as HLAE numbers
/// takes. A capture folder can be called `takes` or `take2`.
fn has_take_number(folder: &Path) -> bool {
    let name = file_name(folder).to_lowercase();
    let digits = name.strip_prefix("take").unwrap_or_default();
    digits.len() >= 4 && digits.bytes().all(|b| b.is_ascii_digit())
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// A folder from its session down (`<session>/<take>`): enough to find a take
/// by, and no path of this PC. One that isn't a session of Studio's, a block in
/// one or a take in that is its name alone.
fn short_name(folder: &Path) -> String {
    let below_session = if has_take_number(folder) { 2 } else { 1 };
    let names: Vec<String> = folder.ancestors().map(file_name).collect();
    let session = names
        .iter()
        .take(below_session + 1)
        .position(|name| name.starts_with("session_"));
    let mut shown = names[..=session.unwrap_or(0)].to_vec();
    shown.reverse();
    let shown = shown.join("/");
    if shown.is_empty() {
        "The drive or share named".to_string()
    } else {
        shown
    }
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
                "it has no dodstudio_take.json: its capture failed, or Studio never recorded how it \
                 was captured",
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
