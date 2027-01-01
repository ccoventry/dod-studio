//! Trimmed copies of demos the game's engine can't play (#207), the Studio
//! half: before a capture batch, a Launch Preview or a review
//! (`review_copies`), each demo over the engine's `MAX_PACKET_ENTITIES` is
//! swapped for a trimmed copy (`native::patch::trimmed_copies`), with a
//! status line while one is made. The original is never written.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use native::patch::PatchJob;
use native::patch::copy_cache::{Pins, prune};
use native::patch::entity_trim::TrimError;
use native::patch::settled_demo::CheckedDemos;
use native::patch::trimmed_copies::{
    self, Engine, KEEP_COPIES, Playable, Progress, prepare_playable,
};
use native::patch::zero_tail_copies;
use tauri::Emitter;

use crate::capture_batch_end::PreGameEnd;
use crate::copy_progress::{CopiesFor, CopyStep, DemoPlace, emit_step};
use crate::messages::TrimmedFor;

/// The least time between two progress reports (CLAUDE.md's ~33 ms).
const REPORT_EVERY: Duration = Duration::from_millis(33);

fn file_name(demo: &Path) -> String {
    demo.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| demo.display().to_string())
}

/// How far through its demo `step` is. A copy is the read and then, about as
/// long, its check; a count is most often all there is, and a damaged demo's
/// second read follows it.
fn fraction_of(step: Progress) -> f32 {
    const COUNT_SHARE: f32 = 0.8;
    const READ_SHARE: f32 = 0.5;
    match step {
        Progress::Counting(f) => f * COUNT_SHARE,
        Progress::CountingReadable(f) => COUNT_SHARE + f * (1.0 - COUNT_SHARE),
        Progress::Reading(f) => f * READ_SHARE,
        Progress::Writing => READ_SHARE,
        Progress::Checking(f) => READ_SHARE + f * (1.0 - READ_SHARE),
    }
}

/// Calls `report` with each step, at most every [`REPORT_EVERY`]
/// (a step change always reports).
fn throttled(name: String, mut report: impl FnMut(CopyStep)) -> impl FnMut(Progress) {
    let mut last: Option<(Instant, std::mem::Discriminant<Progress>)> = None;
    move |step: Progress| {
        let kind = std::mem::discriminant(&step);
        if last.is_some_and(|(at, k)| k == kind && at.elapsed() < REPORT_EVERY) {
            return;
        }
        last = Some((Instant::now(), kind));
        report(CopyStep {
            status: crate::messages::trimming_demo(&name, step),
            fraction: fraction_of(step),
        });
    }
}

/// Why `demo` can't play after [`prepare_playable`] failed with `e`: a file
/// that isn't there any more, or one that couldn't be read, says so rather
/// than claiming an entity problem nobody measured (a demo with no cached
/// peak is read before anything is known about its entities).
fn cannot_play_line(
    demo: &Path,
    engine: &Engine,
    e: &TrimError,
    trimmed_for: TrimmedFor,
) -> String {
    if !demo.is_file() {
        return crate::messages::demo_file_missing(demo);
    }
    match e {
        TrimError::Unreadable(why) => {
            crate::messages::demo_could_not_be_read(&file_name(demo), why)
        }
        TrimError::NoFrames => crate::messages::demo_could_not_be_read(&file_name(demo), e),
        TrimError::NotSettled(why) => crate::messages::demo_not_settled(&file_name(demo), *why),
        TrimError::ZerosNotLeftOut(why) => {
            crate::messages::demo_zeros_not_left_out(&file_name(demo), why)
        }
        _ => crate::messages::demo_cannot_be_trimmed(&file_name(demo), engine, e, trimmed_for),
    }
}

/// `Err` when one of `originals` isn't the file that was checked any more, or
/// is being written: the line saying which (logged by the caller in its own
/// words). Asked just before the game is told to play them: the checks of a
/// long review, a conversion or the game's start come in between (#1962).
pub fn check_originals(originals: &CheckedDemos) -> Result<(), String> {
    originals.check_settled().map_err(|(demo, why)| {
        if demo.is_file() {
            crate::messages::demo_not_settled(&file_name(demo), why)
        } else {
            crate::messages::demo_file_missing(demo)
        }
    })
}

/// A batch's trimmed copies: the copy each demo plays from, keyed by the
/// original's path (demos under the limit aren't in it), and the pins that
/// keep them on disk. Hold `pins` until the batch's game is done with them.
/// `originals`: the demos under the limit, for [`check_originals`].
pub struct BatchCopies {
    pub copies: HashMap<String, PathBuf>,
    pub pins: Pins,
    pub originals: CheckedDemos,
}

/// The trimmed copies `jobs`' demos play from ([`BatchCopies`]). Reports each
/// step on the Capture footer (`capture_status`). Prunes the copies past
/// [`KEEP_COPIES`] however it ends, a failed or cancelled batch too, so they
/// can't pile up. `Err` is how the batch ends: a demo that isn't there,
/// can't be read or can't be trimmed safely, or a copy with no room
/// (`Failed`), or Cancel (`Cancelled`).
pub fn for_batch(
    app: &tauri::AppHandle,
    jobs: &[PatchJob],
    game_path: &str,
    cancel: &AtomicBool,
) -> Result<BatchCopies, PreGameEnd> {
    let engine = Engine::of(Path::new(game_path));
    let mut batch = BatchCopies {
        copies: HashMap::new(),
        pins: Pins::default(),
        originals: CheckedDemos::default(),
    };
    let made = make_batch_copies(app, jobs, &engine, cancel, &mut batch);
    prune(&trimmed_copies::copies_root(), KEEP_COPIES);
    made.map(|()| batch)
}

/// Fills `batch` with the copy of each of `jobs`' demos over the engine's
/// limit, pinning each as soon as it is ready.
fn make_batch_copies(
    app: &tauri::AppHandle,
    jobs: &[PatchJob],
    engine: &Engine,
    cancel: &AtomicBool,
    batch: &mut BatchCopies,
) -> Result<(), PreGameEnd> {
    let mut demos: Vec<&str> = Vec::new();
    for job in jobs.iter().filter(|j| !j.blocks.is_empty()) {
        if !demos.contains(&job.source_demo.as_str()) {
            demos.push(&job.source_demo);
        }
    }
    let total = demos.len() as u32;
    for (i, demo) in demos.iter().enumerate() {
        let path = Path::new(demo);
        let mut progress = throttled(file_name(path), |step| {
            let _ = app.emit(
                "capture_status",
                serde_json::json!({
                    "running": true,
                    "stage": "trimming",
                    "index": i as u32,
                    "total": total,
                    "measured": false,
                    "status": step.status,
                }),
            );
        });
        let is_cancelled = || cancel.load(Ordering::Relaxed);
        let originals = &mut batch.originals;
        match prepare_playable(path, engine, originals, &is_cancelled, &mut progress) {
            Ok(Playable::Original) => {}
            Ok(Playable::Copy { path: copy, .. }) => {
                batch.pins.add(&copy);
                batch.copies.insert(demo.to_string(), copy);
            }
            Err(e) => return Err(batch_end(path, engine, &e)),
        }
    }
    Ok(())
}

/// How a batch ends when `demo`'s trimmed copy couldn't be made (#1888):
/// Cancel is a cancel, anything else the line saying why it can't play.
fn batch_end(demo: &Path, engine: &Engine, e: &TrimError) -> PreGameEnd {
    if matches!(e, TrimError::Cancelled) {
        return PreGameEnd::Cancelled(
            crate::messages::CAPTURE_CANCELLED_WHILE_TRIMMING.to_string(),
        );
    }
    let line = cannot_play_line(demo, engine, e, TrimmedFor::Capture);
    native::log_markdown(&crate::messages::batch::batch_not_started(&line));
    PreGameEnd::Failed(line)
}

/// The trimmed copy `demo` plays from on `engine`, or `None` when the
/// original plays. `report` gets each step while the demo is read or a copy
/// made, throttled; nothing when neither is needed. An original that plays is
/// added to `originals`, for [`check_originals`]. `Err` is the line saying why the demo can't play
/// ([`cannot_play_line`], with the way out for `trimmed_for`); the caller
/// logs it in its own words.
pub(crate) fn playable(
    demo: &Path,
    engine: &Engine,
    trimmed_for: TrimmedFor,
    originals: &mut CheckedDemos,
    report: impl FnMut(CopyStep),
) -> Result<Option<PathBuf>, String> {
    let mut progress = throttled(file_name(demo), report);
    match prepare_playable(demo, engine, originals, &|| false, &mut progress) {
        Ok(Playable::Original) => Ok(None),
        Ok(Playable::Copy { path, .. }) => Ok(Some(path)),
        Err(e) => Err(cannot_play_line(demo, engine, &e, trimmed_for)),
    }
}

/// What a Launch Preview plays: the trimmed copy, or `None` for the original,
/// which is then in `originals`, for [`check_originals`].
#[derive(Default)]
pub struct PreviewSource {
    pub trimmed: Option<PathBuf>,
    pub originals: CheckedDemos,
    /// The line saying the preview plays a trimmed copy, which the page shows
    /// once the preview has started (`demo_preview`), so a refused one says
    /// only why (#2269).
    pub copy_line: Option<String>,
}

impl PreviewSource {
    /// The checked originals, for the game's last check before it plays
    /// them. Leaves this source's list empty, so take it once, as the demo
    /// goes to the game.
    pub fn take_originals(&mut self) -> CheckedDemos {
        std::mem::take(&mut self.originals)
    }
}

/// What a Launch Preview of `demo` plays. Reports each step to the page
/// (`copy_progress`); the line saying the preview plays a copy is
/// [`PreviewSource::copy_line`]. `Err` when the demo isn't there or can't
/// be read, can't be trimmed safely or its copy has no room
/// ([`cannot_play_line`]): the preview must not start then.
pub fn for_preview(
    app: &tauri::AppHandle,
    demo: &Path,
    game_path: &str,
) -> Result<PreviewSource, String> {
    let engine = Engine::of(Path::new(game_path));
    let mut originals = CheckedDemos::default();
    let report = |step| emit_step(app, CopiesFor::Preview, DemoPlace::ONLY, step);
    match playable(demo, &engine, TrimmedFor::Capture, &mut originals, report) {
        Ok(None) => Ok(PreviewSource {
            trimmed: None,
            originals,
            copy_line: None,
        }),
        Ok(Some(path)) => {
            // The copy was just stamped used, so it is the newest and stays;
            // a running batch's copies are pinned.
            prune(&trimmed_copies::copies_root(), KEEP_COPIES);
            let copy_line = if zero_tail_copies::is_one(&path) {
                crate::messages::PREVIEW_PLAYS_WITHOUT_ZEROS.to_string()
            } else {
                crate::messages::preview_plays_trimmed_copy(&engine)
            };
            Ok(PreviewSource {
                trimmed: Some(path),
                originals,
                copy_line: Some(copy_line),
            })
        }
        Err(line) => {
            native::log_markdown(&crate::messages::preview_start::preview_not_started(&line));
            Err(line)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native::sys::packet_limit::{ANNIVERSARY_PACKET_ENTITIES, PRE_ANNIVERSARY_PACKET_ENTITIES};

    fn engine(limit: u32) -> Engine {
        Engine {
            limit,
            maps_dir: None,
        }
    }

    fn not_enough() -> TrimError {
        TrimError::NotEnough {
            peak: 1100,
            target: 1000,
            available: 10,
            without_map: false,
        }
    }

    /// A demo file that is there, its folder removed when the test ends
    /// (removing only the file left one folder per run behind, #1595).
    struct TempDemo {
        path: PathBuf,
        _dir: crate::test_support::Scratch,
    }

    impl TempDemo {
        fn new(name: &str) -> Self {
            let dir = crate::test_support::Scratch::new(format_args!("trimmed_demos_{name}"));
            let path = dir.join(name);
            std::fs::write(&path, b"HLDEMO").unwrap();
            Self { path, _dir: dir }
        }
    }

    #[test]
    fn a_copy_fills_its_demos_share_of_the_bar_from_start_to_end() {
        let steps = [
            Progress::Reading(0.0),
            Progress::Reading(1.0),
            Progress::Writing,
            Progress::Checking(0.0),
            Progress::Checking(1.0),
        ];
        let fractions: Vec<f32> = steps.into_iter().map(fraction_of).collect();
        assert!(fractions.is_sorted(), "{fractions:?}");
        assert_eq!((fractions[0], fractions[4]), (0.0, 1.0));
    }

    /// Its second read goes on from the first: neither the bar nor the line's
    /// words start over.
    #[test]
    fn a_damaged_demos_second_read_goes_on_from_the_first() {
        let first = Progress::Counting(1.0);
        let second = [
            Progress::CountingReadable(0.0),
            Progress::CountingReadable(1.0),
        ];
        assert!(fraction_of(first) <= fraction_of(second[0]));
        assert_eq!(fraction_of(second[1]), 1.0);
        assert_eq!(
            crate::messages::trimming_demo("a.dem", second[0]),
            "a.dem is damaged: checking the part that can be read (0%)"
        );
    }

    /// #1962: a demo replaced after its check, before the game is told.
    #[test]
    fn an_original_replaced_after_its_check_is_not_handed_to_the_game() {
        let demo = crate::test_support::CheckedDemo::new("replaced_after_check");
        assert_eq!(check_originals(&demo.originals), Ok(()));
        demo.replace();
        let line = check_originals(&demo.originals).unwrap_err();
        assert!(
            line.starts_with("a.dem could not be read")
                && line.contains("it changed while it was being checked"),
            "{line}"
        );
        std::fs::remove_file(&demo.path).unwrap();
        let line = check_originals(&demo.originals).unwrap_err();
        assert!(line.contains("isn't there any more"), "{line}");
    }

    /// None of them is said to have too many entities. A program that only
    /// holds the demo open never lets go by itself, so that line has a second
    /// way out.
    #[test]
    fn a_demo_refused_unread_says_whether_waiting_helps() {
        use native::patch::settled_demo::NotSettled;
        let demo = TempDemo::new("unsettled.dem");
        let line = |e| {
            cannot_play_line(
                &demo.path,
                &engine(PRE_ANNIVERSARY_PACKET_ENTITIES),
                &e,
                TrimmedFor::Review,
            )
        };
        for e in [
            TrimError::NoFrames,
            TrimError::NotSettled(NotSettled::Changed),
            TrimError::NotSettled(NotSettled::BeingWritten),
        ] {
            let line = line(e);
            assert!(line.contains("wait and try again"), "{line}");
            assert!(!line.contains("more entities in one snapshot"), "{line}");
        }
        let way_out = "If not, close the program that has it open.";
        let open_elsewhere = line(TrimError::NotSettled(NotSettled::BeingWritten));
        assert!(
            open_elsewhere.contains("another program has it open and may be writing to it")
                && open_elsewhere.ends_with(way_out),
            "{open_elsewhere}"
        );
        assert!(!line(TrimError::NotSettled(NotSettled::Changed)).contains(way_out));
    }

    /// #1888: only Cancel ends the batch as a cancel; a trim that failed
    /// ends it as that failure, with the line saying why.
    #[test]
    fn a_failed_trim_ends_the_batch_as_a_failure_and_cancel_as_a_cancel() {
        let demo = TempDemo::new("cut.dem");
        let engine = engine(PRE_ANNIVERSARY_PACKET_ENTITIES);
        assert_eq!(
            batch_end(&demo.path, &engine, &TrimError::Cancelled),
            PreGameEnd::Cancelled(crate::messages::CAPTURE_CANCELLED_WHILE_TRIMMING.to_string())
        );
        for e in [not_enough(), TrimError::Unreadable("bad".into())] {
            let end = batch_end(&demo.path, &engine, &e);
            assert_eq!(
                end,
                PreGameEnd::Failed(cannot_play_line(
                    &demo.path,
                    &engine,
                    &e,
                    TrimmedFor::Capture
                ))
            );
        }
    }

    #[test]
    fn a_demo_renamed_away_says_it_is_missing_not_that_it_has_too_many_entities() {
        let gone = std::env::temp_dir()
            .join("dodstudio-no-such-dir")
            .join("split1_harrington.dem");
        let e = TrimError::Unreadable(format!("{} could not be opened", gone.display()));
        let line = cannot_play_line(
            &gone,
            &engine(ANNIVERSARY_PACKET_ENTITIES),
            &e,
            TrimmedFor::Capture,
        );
        assert!(line.contains(&gone.display().to_string()), "{line}");
        assert!(line.contains("isn't there any more"), "{line}");
        assert!(line.contains("Locate"), "{line}");
        assert!(!line.contains("entities"), "{line}");
        assert!(!line.contains("25th Anniversary install"), "{line}");
    }

    #[test]
    fn a_demo_that_is_there_but_unreadable_says_it_could_not_be_read() {
        let demo = TempDemo::new("unreadable.dem");
        let e = TrimError::Unreadable("bad header".to_string());
        let line = cannot_play_line(
            &demo.path,
            &engine(ANNIVERSARY_PACKET_ENTITIES),
            &e,
            TrimmedFor::Capture,
        );
        assert!(
            line.starts_with("unreadable.dem could not be read"),
            "{line}"
        );
        assert!(line.contains("bad header"), "{line}");
        assert!(!line.contains("more entities in one snapshot"), "{line}");
    }

    #[test]
    fn an_untrimmable_demo_on_pre_anniversary_is_told_to_use_the_anniversary_install() {
        let demo = TempDemo::new("big_pre.dem");
        let line = cannot_play_line(
            &demo.path,
            &engine(PRE_ANNIVERSARY_PACKET_ENTITIES),
            &not_enough(),
            TrimmedFor::Capture,
        );
        assert!(
            line.contains("more entities in one snapshot than the pre-Anniversary engine"),
            "{line}"
        );
        assert!(
            line.contains("Play it with the 25th Anniversary install instead"),
            "{line}"
        );
    }

    #[test]
    fn an_untrimmable_demo_on_anniversary_is_never_told_to_switch_to_anniversary() {
        let demo = TempDemo::new("big_post.dem");
        let line = cannot_play_line(
            &demo.path,
            &engine(ANNIVERSARY_PACKET_ENTITIES),
            &not_enough(),
            TrimmedFor::Capture,
        );
        assert!(
            line.contains("than the 25th Anniversary engine takes (1024)"),
            "{line}"
        );
        assert!(!line.contains("25th Anniversary install"), "{line}");
        assert!(line.contains("untick its highlights"), "{line}");
    }

    #[test]
    fn a_review_says_to_review_without_the_demo_not_to_untick_highlights() {
        let demo = TempDemo::new("big_review.dem");
        for limit in [PRE_ANNIVERSARY_PACKET_ENTITIES, ANNIVERSARY_PACKET_ENTITIES] {
            let line = cannot_play_line(
                &demo.path,
                &engine(limit),
                &not_enough(),
                TrimmedFor::Review,
            );
            assert!(line.contains("review without it"), "{line}");
            assert!(!line.contains("untick its highlights"), "{line}");
        }
    }

    #[test]
    fn a_damaged_demo_over_the_limit_points_at_repair_only_when_it_can_help() {
        let demo = TempDemo::new("damaged_over.dem");
        let line = |limit, repairable| {
            let e = TrimError::DamagedOver {
                peak: 1100,
                repairable,
            };
            cannot_play_line(&demo.path, &engine(limit), &e, TrimmedFor::Review)
        };
        for limit in [PRE_ANNIVERSARY_PACKET_ENTITIES, ANNIVERSARY_PACKET_ENTITIES] {
            assert!(line(limit, true).contains("Damaged · Repair"));
            assert!(line(limit, false).contains("Repair can't fix this damage"));
        }
        let repairable = line(ANNIVERSARY_PACKET_ENTITIES, true);
        assert!(!repairable.contains("can't be played"), "{repairable}");
    }

    /// A demo that ends in zeros (#2059) isn't over any limit, so a copy of it
    /// that couldn't be made says nothing of entities or other installs.
    #[test]
    fn no_room_for_a_copy_without_zeros_says_nothing_of_entities() {
        let demo = TempDemo::new("no_room_zeros.dem");
        let e = TrimError::ZerosNotLeftOut(Box::new(TrimError::NoRoom {
            folder: PathBuf::from("X:/copies"),
            free_bytes: 0,
            needed_bytes: 1,
        }));
        for limit in [PRE_ANNIVERSARY_PACKET_ENTITIES, ANNIVERSARY_PACKET_ENTITIES] {
            let line = cannot_play_line(&demo.path, &engine(limit), &e, TrimmedFor::Capture);
            assert!(line.contains("free some space there"), "{line}");
            assert!(line.contains("Damaged · Repair"), "{line}");
            for wrong in ["entities", "install", "trimmed"] {
                assert!(!line.contains(wrong), "{line}");
            }
        }
        let e = TrimError::ZerosNotLeftOut(Box::new(TrimError::NotSaved("not saved".into())));
        let engine = engine(PRE_ANNIVERSARY_PACKET_ENTITIES);
        let line = cannot_play_line(&demo.path, &engine, &e, TrimmedFor::Capture);
        assert!(
            line.contains("could be made: not saved. Or repair"),
            "{line}"
        );
    }

    #[test]
    fn no_room_for_a_copy_on_anniversary_only_says_to_free_space() {
        let demo = TempDemo::new("no_room.dem");
        let e = TrimError::NoRoom {
            folder: PathBuf::from("X:/copies"),
            free_bytes: 0,
            needed_bytes: 1,
        };
        let line = cannot_play_line(
            &demo.path,
            &engine(ANNIVERSARY_PACKET_ENTITIES),
            &e,
            TrimmedFor::Capture,
        );
        assert!(line.contains("free some space there"), "{line}");
        assert!(!line.contains("can't be played"), "{line}");
        assert!(!line.contains("25th Anniversary install"), "{line}");
    }
}
