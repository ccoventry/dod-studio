//! Protocol-48 copies of protocol-47 demos (#1549), the Studio half: every
//! path that starts a demo with the game's `viewdemo` (an in-place Launch
//! Preview, a Seek Between Clips batch, a review) plays a converted copy of a
//! protocol-47 demo, since `viewdemo` refuses the original
//! (`native::patch::protocol48_copies`). A protocol-48 demo plays itself.
//! Patched batches need nothing: `StreamPatcher` converts as it copies. The
//! original is never written. A review's copies and the answers that name
//! them: `review_copies`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use native::patch::copy_cache::{Pins, prune};
use native::patch::protocol48_copies::{KEEP_COPIES, Playable, Step, prepare_playable_in};
use native::patch::{PatchJob, PatcherConfig};
use tauri::Emitter;

use crate::capture_batch_end::PreGameEnd;
use crate::copy_progress::{CopiesFor, CopyStep, DemoPlace, emit_preview_plays_copy, emit_step};

/// The least time between two progress reports (CLAUDE.md's ~33 ms).
const REPORT_EVERY: Duration = Duration::from_millis(33);

/// Where copies are made and where their analyzer cache entries go: Studio's
/// own folders, or a test's.
pub(crate) struct Folders {
    pub(crate) copies: PathBuf,
    pub(crate) analyzer: PathBuf,
}

impl Folders {
    pub(crate) fn studio() -> Self {
        Self {
            copies: native::patch::protocol48_copies::copies_root(),
            analyzer: native::analyzer_cache_root(),
        }
    }
}

fn file_name(demo: &Path) -> String {
    demo.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| demo.display().to_string())
}

/// How far through its demo `step` is.
fn fraction_of(step: Step) -> f32 {
    const READ_SHARE: f32 = 0.9;
    match step {
        Step::Reading(f) => f * READ_SHARE,
        Step::Writing => READ_SHARE,
    }
}

/// Calls `report` with each step, at most every [`REPORT_EVERY`]
/// (a step change always reports).
fn throttled(name: String, mut report: impl FnMut(CopyStep)) -> impl FnMut(Step) {
    let mut last: Option<(Instant, std::mem::Discriminant<Step>)> = None;
    move |step: Step| {
        let kind = std::mem::discriminant(&step);
        if last.is_some_and(|(at, k)| k == kind && at.elapsed() < REPORT_EVERY) {
            return;
        }
        last = Some((Instant::now(), kind));
        report(CopyStep {
            status: crate::messages::converting_demo(&name, step),
            fraction: fraction_of(step),
        });
    }
}

/// The file the game plays for `demo` under `folders`: its converted copy
/// when it is a protocol-47 demo, else `demo` itself. `report` gets each
/// step while a copy is made. `Err` is the line saying why it can't
/// play.
pub(crate) fn playable_file(
    demo: &Path,
    folders: &Folders,
    report: impl FnMut(CopyStep),
) -> Result<(PathBuf, Playable), String> {
    let mut progress = throttled(file_name(demo), report);
    let played = prepare_playable_in(demo, &folders.copies, &folders.analyzer, &mut progress)
        .map_err(|e| crate::messages::demo_cannot_be_converted(&file_name(demo), e))?;
    Ok((played.file(demo), played))
}

/// What a Launch Preview plays for a demo: `file`, and whether it is a
/// converted copy.
pub struct PreviewFile {
    pub file: PathBuf,
    pub is_copy: bool,
}

/// The file a Launch Preview plays in place for `demo` (the highlights'
/// demo, or its trimmed copy): its converted copy for a protocol-47 demo, or
/// `demo`. Reports each step to the page (`copy_progress`), as the trimmed
/// copy does. `Err`: the preview must not start; the line
/// is logged. The caller pins a copy before the game is sent it
/// ([`pin_preview_copy`]), and says the preview plays it once it starts
/// ([`PREVIEW_PLAYS_CONVERTED_COPY`](crate::messages::PREVIEW_PLAYS_CONVERTED_COPY)),
/// or does both at once ([`preview_plays_copy`]).
pub fn for_preview(app: &tauri::AppHandle, demo: &Path) -> Result<PreviewFile, String> {
    let folders = Folders::studio();
    match playable_file(demo, &folders, |step| {
        emit_step(app, CopiesFor::Preview, DemoPlace::ONLY, step)
    }) {
        Ok((file, played)) => Ok(PreviewFile {
            file,
            is_copy: matches!(played, Playable::Copy { .. }),
        }),
        Err(line) => {
            native::log_markdown(&crate::messages::preview_start::preview_not_started(&line));
            Err(line)
        }
    }
}

/// The preview now plays the converted copy `file`: pins it until the next
/// preview or game request (Studio isn't told when the game is done with
/// it), prunes the older copies, and says so in a toast.
pub fn preview_plays_copy(app: &tauri::AppHandle, file: &Path) {
    pin_preview_copy(file);
    emit_preview_plays_copy(
        app,
        crate::messages::PREVIEW_PLAYS_CONVERTED_COPY.to_string(),
    );
}

/// [`preview_plays_copy`]'s pin and prune, before the game is sent `file`.
pub fn pin_preview_copy(file: &Path) {
    native::patch::protocol48_copies::pin_playing(file);
    prune(&Folders::studio().copies, KEEP_COPIES);
}

/// A batch's converted copies: the copy each demo plays from, keyed by the
/// original's path as the batch's jobs name it (protocol-48 demos aren't in
/// it), and the pins that keep them on disk. Hold `pins` until the batch's
/// game is done with them.
#[derive(Default)]
pub struct BatchCopies {
    pub copies: HashMap<String, PathBuf>,
    pub pins: Pins,
}

/// The converted copies a Seek Between Clips batch of `jobs` plays from:
/// each demo's, or its trimmed copy's (`trimmed`, keyed by the original),
/// when that is a protocol-47 demo. None when the hook DLL won't run the
/// batch (`config` says patch, or names no hook DLL): a patched batch
/// converts as it copies, and starts with `playdemo`, so a copy that can't be
/// made must not stop it. Reports each step on the Capture footer (`capture_status`).
/// Prunes the copies past [`KEEP_COPIES`] however it ends. `Err` is how the
/// batch ends: a copy that couldn't be made (`Failed`), or Cancel (`Cancelled`).
pub fn for_batch(
    app: &tauri::AppHandle,
    jobs: &[PatchJob],
    trimmed: &HashMap<String, PathBuf>,
    config: &PatcherConfig,
    cancel: &AtomicBool,
) -> Result<BatchCopies, PreGameEnd> {
    if !config.hook_runs_batch || config.goldsrc_hooks_dll().is_none() {
        return Ok(BatchCopies::default());
    }
    let folders = Folders::studio();
    let with_clips = jobs.iter().filter(|j| !j.blocks.is_empty());
    let played = played_demos(with_clips.map(|j| j.source_demo.as_str()), trimmed);
    let total = played.len() as u32;
    let made = batch_copies(
        &played,
        &folders,
        &|| cancel.load(Ordering::Relaxed),
        &mut |i, status| {
            let _ = app.emit(
                "capture_status",
                serde_json::json!({
                    "running": true,
                    "stage": "converting",
                    "index": i as u32,
                    "total": total,
                    "measured": false,
                    "status": status,
                }),
            );
        },
    );
    prune(&folders.copies, KEEP_COPIES);
    made
}

/// Each of `demos` (the batch's jobs' with clips), once, in order: the
/// original's path as the jobs name it, and the file the game would open for
/// it (the trimmed copy, else the original).
fn played_demos<'a>(
    demos: impl IntoIterator<Item = &'a str>,
    trimmed: &HashMap<String, PathBuf>,
) -> Vec<(String, PathBuf)> {
    let mut played: Vec<(String, PathBuf)> = Vec::new();
    for demo in demos {
        if played.iter().any(|(d, _)| d == demo) {
            continue;
        }
        let file = trimmed
            .get(demo)
            .cloned()
            .unwrap_or_else(|| PathBuf::from(demo));
        played.push((demo.to_string(), file));
    }
    played
}

/// [`for_batch`]'s copies of `played` under `folders`, pinning each as soon
/// as it is ready. `report` gets the demo's index and each step's line.
fn batch_copies(
    played: &[(String, PathBuf)],
    folders: &Folders,
    cancelled: &dyn Fn() -> bool,
    report: &mut dyn FnMut(usize, String),
) -> Result<BatchCopies, PreGameEnd> {
    let mut batch = BatchCopies::default();
    for (i, (demo, file)) in played.iter().enumerate() {
        // Between demos, so it can't say which step the Cancel came in (#1888).
        if cancelled() {
            return Err(PreGameEnd::Cancelled(
                crate::messages::CAPTURE_CANCELLED_BEFORE_THE_GAME.to_string(),
            ));
        }
        match playable_file(file, folders, |step| report(i, step.status)) {
            Ok((_, Playable::Original)) => {}
            Ok((copy, Playable::Copy { .. })) => {
                batch.pins.add(&copy);
                batch.copies.insert(demo.clone(), copy);
            }
            Err(line) => {
                native::log_markdown(&crate::messages::batch::batch_not_started(&line));
                return Err(PreGameEnd::Failed(line));
            }
        }
    }
    Ok(batch)
}

/// What a hook-run batch plays for each demo, keyed by the original: its
/// converted copy, else its trimmed copy (both absent: the original).
pub fn plays_from(
    trimmed: &HashMap<String, PathBuf>,
    converted: &HashMap<String, PathBuf>,
) -> HashMap<String, PathBuf> {
    let mut plays = trimmed.clone();
    plays.extend(converted.iter().map(|(k, v)| (k.clone(), v.clone())));
    plays
}

/// Protocol-47 test demos for this module's tests and `review_copies`'.
#[cfg(test)]
pub(crate) mod test_scratch {
    use super::Folders;
    use std::path::{Path, PathBuf};

    /// A scratch folder with the CI fixture (protocol 48) and the same demo
    /// made to say 47 in its header and server info, as a 2004 recording
    /// does. Removed when the test ends.
    pub(crate) struct Scratch {
        pub(crate) dir: PathBuf,
        pub(crate) old: PathBuf,
        pub(crate) new: PathBuf,
    }

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("dodstudio-p48-demos-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let fixture =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-fixtures/ci_fixture.dem");
            let p48 = std::fs::read(fixture).unwrap();
            let mut p47 = p48.clone();
            p47[12..16].copy_from_slice(&47i32.to_le_bytes());
            let server_info = [11u8, 48, 0, 0, 0];
            let mut flipped = 0;
            for at in 0..p47.len() - 40 {
                if p47[at..at + 5] == server_info && &p47[at + 32..at + 36] == b"dod\0" {
                    p47[at + 1] = 47;
                    flipped += 1;
                }
            }
            assert!(flipped >= 1, "the fixture has a server info");
            let old = dir.join("old.dem");
            let new = dir.join("new.dem");
            std::fs::write(&old, p47).unwrap();
            std::fs::write(&new, p48).unwrap();
            Self { dir, old, new }
        }

        pub(crate) fn folders(&self) -> Folders {
            Folders {
                copies: self.dir.join("copies"),
                analyzer: self.dir.join("cache"),
            }
        }

        pub(crate) fn old(&self) -> String {
            self.old.to_string_lossy().into_owned()
        }

        pub(crate) fn new_demo(&self) -> String {
            self.new.to_string_lossy().into_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_scratch::Scratch;
    use super::*;

    #[test]
    fn a_preview_of_a_protocol_47_demo_plays_its_copy_and_of_a_48_demo_the_demo() {
        let s = Scratch::new("preview");
        let mut lines = Vec::new();
        let (file, played) =
            playable_file(&s.old, &s.folders(), |step| lines.push(step.status)).unwrap();
        assert!(matches!(played, Playable::Copy { made: true, .. }));
        assert!(file.starts_with(s.dir.join("copies")), "{}", file.display());
        assert_eq!(
            std::fs::read(&file).unwrap(),
            std::fs::read(&s.new).unwrap()
        );
        assert!(lines.iter().all(|l| l.contains("old.dem")), "{lines:?}");

        let (file, played) = playable_file(&s.new, &s.folders(), |_| {}).unwrap();
        assert_eq!((file, played), (s.new.clone(), Playable::Original));
    }

    #[test]
    fn a_batch_plays_a_copy_only_for_its_protocol_47_demo() {
        let s = Scratch::new("batch");
        let played = vec![(s.old(), s.old.clone()), (s.new_demo(), s.new.clone())];
        let batch = batch_copies(&played, &s.folders(), &|| false, &mut |_, _| {}).unwrap();
        assert_eq!(batch.copies.len(), 1);
        let copy = &batch.copies[&s.old()];
        assert!(copy.starts_with(s.dir.join("copies")));
        assert!(!batch.copies.contains_key(&s.new_demo()));
    }

    #[test]
    fn a_batch_converts_the_trimmed_copy_it_plays() {
        let s = Scratch::new("batch_trimmed");
        let original = s
            .dir
            .join("over the limit.dem")
            .to_string_lossy()
            .into_owned();
        let trimmed = HashMap::from([(original.clone(), s.old.clone())]);
        let played = played_demos([original.as_str(), original.as_str()], &trimmed);
        assert_eq!(played, vec![(original.clone(), s.old.clone())], "once");
        let batch = batch_copies(&played, &s.folders(), &|| false, &mut |_, _| {}).unwrap();
        let plays = plays_from(&trimmed, &batch.copies);
        assert!(plays[&original].starts_with(s.dir.join("copies")));
    }

    #[test]
    fn a_cancelled_batch_makes_no_copy() {
        let s = Scratch::new("batch_cancel");
        let played = vec![(s.old(), s.old.clone())];
        let e = batch_copies(&played, &s.folders(), &|| true, &mut |_, _| {})
            .err()
            .unwrap();
        assert_eq!(
            e,
            PreGameEnd::Cancelled(crate::messages::CAPTURE_CANCELLED_BEFORE_THE_GAME.to_string())
        );
        assert!(!s.dir.join("copies").exists());
    }

    /// #1888: a copy that fails while Cancel is pressed (a conversion can't
    /// be interrupted) still ends the batch as that failure, not a cancel.
    #[test]
    fn a_copy_that_fails_during_a_cancel_is_a_failure() {
        let s = Scratch::new("batch_fail_cancel");
        // A protocol-47 header with nothing after it: the conversion fails.
        let broken = s.dir.join("cut short.dem");
        let bytes = std::fs::read(&s.old).unwrap();
        std::fs::write(&broken, &bytes[..bytes.len().min(600)]).unwrap();
        let played = vec![(broken.to_string_lossy().into_owned(), broken.clone())];
        let asked = std::cell::Cell::new(0);
        let cancel_after_first_check = || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        };
        let e = batch_copies(
            &played,
            &s.folders(),
            &cancel_after_first_check,
            &mut |_, _| {},
        )
        .err()
        .unwrap();
        assert!(matches!(e, PreGameEnd::Failed(_)), "{e:?}");
    }

    #[test]
    fn a_protocol_47_demo_that_cannot_be_converted_says_why() {
        let s = Scratch::new("refused");
        let bad = s.dir.join("header only.dem");
        let mut bytes = vec![0u8; 544];
        bytes[..8].copy_from_slice(b"HLDEMO\0\0");
        bytes[12..16].copy_from_slice(&47i32.to_le_bytes());
        std::fs::write(&bad, bytes).unwrap();
        let e = playable_file(&bad, &s.folders(), |_| {}).unwrap_err();
        assert!(
            e.starts_with("header only.dem is an older protocol-47 demo"),
            "{e}"
        );
        assert!(e.contains("no server info"), "{e}");
    }
}
