//! The copies a review plays in place of its demos, and the answers that
//! name them. A demo over the configured engine's entity limit plays its
//! trimmed copy (#207, `trimmed_demos`), as a capture batch and a Launch
//! Preview do, since the game would stop at the first snapshot over it. The
//! game plays each highlight with `viewdemo`, which refuses a protocol-47
//! demo, so one (or its trimmed copy) plays its converted copy (#1549,
//! `protocol48_demos`): trimmed first, then converted, the order a batch and
//! a Launch Preview use. The queue names the file played; the game echoes it
//! in its answers and kill-range edits, and the page finds rows by the
//! original, so each answer is mapped back here before it is emitted.
//!
//! - [`prepare`] makes the copies before the queue is written; they come back
//!   pinned in a [`ReviewCopies`].
//! - [`sent`] makes them the latest review once the game has the queue: their
//!   pins replace the previous review's, the mapping keeps the previous
//!   reviews' pairs whose copies still exist (a review Studio restarted
//!   during has its answers read only once the next review starts its
//!   listener), and the pairs are written beside the queue.
//! - [`answered`] maps one event; [`ended`] lets the copies go when the review
//!   ends (pins dropped, the file cleared).
//! - [`keep_earlier_review`], at start, pins the last review's copies again,
//!   only while a game is running (it may still be reviewing).

use std::path::{Path, PathBuf};
use std::time::Instant;

use native::patch::copy_cache::{Pins, prune};
use native::patch::protocol48_copies::{self, Playable};
use native::patch::settled_demo::CheckedDemos;
use native::patch::trimmed_copies::{self, Engine};
use native::review_queue::{ReviewEvent, ReviewHighlight};

use crate::copy_progress::{CopiesFor, CopyStep, DemoPlace, emit_step};
use crate::messages::TrimmedFor;
use crate::protocol48_demos::{Folders, playable_file};

/// A review's copies: each `(copy played, original)` pair, and the pins that
/// keep the copies from being pruned while the review may still play them.
/// A trimmed copy the review plays converted is pinned too, so the next
/// review reuses it rather than trimming again. Two originals can share one
/// copy (identical files in two folders): both pairs are kept, and an answer
/// picks its original by the row key.
#[derive(Default)]
pub struct ReviewCopies {
    pins: Pins,
    pairs: Vec<(String, String)>,
}

impl ReviewCopies {
    /// Notes that the review plays `copy` for `original`, pinning it.
    fn add(&mut self, copy: &Path, original: &str) {
        let copy = copy.to_string_lossy().into_owned();
        if self.pairs.iter().any(|(c, o)| *c == copy && o == original) {
            return;
        }
        self.pins.add(Path::new(&copy));
        self.pairs.push((copy, original.to_string()));
    }

    /// Keeps `copy` while the review runs, though the game doesn't play it.
    fn hold(&mut self, copy: &Path) {
        self.pins.add(copy);
    }
}

/// Makes (or reuses) the trimmed copy a demo plays from on the review's
/// engine: `None` when the original is under its limit. The closure gets each
/// step, and none when the demo needn't be read. `Err` is the line saying why the demo can't play.
type Trim<'a> = dyn FnMut(&Path, &mut dyn FnMut(CopyStep)) -> Result<Option<PathBuf>, String> + 'a;

/// The latest review's copies, and the pairs of earlier ones still on disk.
static LATEST: std::sync::Mutex<Option<ReviewCopies>> = std::sync::Mutex::new(None);

fn latest() -> std::sync::MutexGuard<'static, Option<ReviewCopies>> {
    // Each change is one assignment, so the slot is whole after a panic.
    lock_recover::lock_or_recover(&LATEST)
}

/// `highlights` with each demo swapped for the copy the game plays of it on
/// the engine beside `game_path` (see the module doc), and those copies,
/// pinned. Reports each demo being read and each copy being made to the page
/// (`copy_progress`), which shows them on the queue's status line. Prunes both kinds of copy past their
/// `KEEP_COPIES` however it ends. Nothing changes for the running review
/// until [`sent`]. The [`CheckedDemos`] are the originals under the limit, for
/// `trimmed_demos::check_originals` just before the queue is sent. `Err` is
/// the line saying which demo can't play, and why.
pub fn prepare(
    app: &tauri::AppHandle,
    highlights: Vec<ReviewHighlight>,
    game_path: &str,
) -> Result<(Vec<ReviewHighlight>, ReviewCopies, CheckedDemos), String> {
    let started = Instant::now();
    let engine = Engine::of(Path::new(game_path));
    let demos = demo_count(&highlights);
    native::log_markdown(&crate::messages::review::checking_demos(
        demos,
        engine.name(),
        engine.limit,
    ));
    let folders = Folders::studio();
    let mut read = 0;
    let mut originals = CheckedDemos::default();
    let prepared = review_highlights(
        highlights,
        &folders,
        &mut |demo, report| {
            let mut was_read = false;
            let trimmed = crate::trimmed_demos::playable(
                demo,
                &engine,
                TrimmedFor::Review,
                &mut originals,
                |step| {
                    was_read = true;
                    report(step);
                },
            );
            read += usize::from(was_read);
            trimmed
        },
        &mut |place, step| emit_step(app, CopiesFor::Review, place, step),
    );
    // The new copies are pinned in `prepared`, so they stay.
    prune(&folders.copies, protocol48_copies::KEEP_COPIES);
    prune(&trimmed_copies::copies_root(), trimmed_copies::KEEP_COPIES);
    let took = started.elapsed();
    match &prepared {
        Ok((_, copies)) => native::log_markdown(&crate::messages::review::demos_checked(
            demos,
            read,
            copies.pairs.len(),
            took,
        )),
        Err(line) => native::log_markdown(&crate::messages::review::not_started(line, took)),
    }
    prepared.map(|(highlights, copies)| (highlights, copies, originals))
}

/// How many demos `highlights` come from.
fn demo_count(highlights: &[ReviewHighlight]) -> usize {
    let mut demos: Vec<&str> = highlights.iter().map(|h| h.demo.as_str()).collect();
    demos.sort_unstable();
    demos.dedup();
    demos.len()
}

/// [`prepare`] with converted copies under `folders` and trimmed ones from
/// `trim`: each demo is looked at once, trimmed first, then the file it plays
/// from (the trimmed copy, else the demo) converted when it is protocol 47.
/// `report` gets each step with its demo's place among the review's demos.
fn review_highlights(
    mut highlights: Vec<ReviewHighlight>,
    folders: &Folders,
    trim: &mut Trim<'_>,
    report: &mut dyn FnMut(DemoPlace, CopyStep),
) -> Result<(Vec<ReviewHighlight>, ReviewCopies), String> {
    let total = demo_count(&highlights);
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut copies = ReviewCopies::default();
    for highlight in &mut highlights {
        if let Some((_, file)) = seen.iter().find(|(demo, _)| *demo == highlight.demo) {
            highlight.demo = file.clone();
            continue;
        }
        let original = PathBuf::from(&highlight.demo);
        let place = DemoPlace {
            index: seen.len(),
            total,
        };
        let mut report_step = |step| report(place, step);
        let trimmed = trim(&original, &mut report_step)?;
        let source = trimmed.as_deref().unwrap_or(&original);
        let (file, played) = playable_file(source, folders, &mut report_step)?;
        if file != original {
            copies.add(&file, &highlight.demo);
        }
        if let (Some(trimmed), Playable::Copy { .. }) = (&trimmed, played) {
            copies.hold(trimmed);
        }
        let file = file.to_string_lossy().into_owned();
        seen.push((highlight.demo.clone(), file.clone()));
        highlight.demo = file;
    }
    Ok((highlights, copies))
}

/// The game has the review of `copies`: they become the latest review (see
/// the module doc), and the pairs are written beside the queue.
pub fn sent(copies: ReviewCopies) {
    let mut slot = latest();
    let merged = with_earlier_pairs(copies, slot.take(), |copy| Path::new(copy).is_file());
    // Best-effort: without the file, only a Studio started again during
    // this review loses track of its copies.
    let _ = std::fs::write(review_copies_file(), pairs_text(&merged.pairs));
    *slot = Some(merged);
}

/// `new` with the pairs of `earlier` whose copy `exists` added after its
/// own; `earlier`'s pins are dropped.
fn with_earlier_pairs(
    mut new: ReviewCopies,
    earlier: Option<ReviewCopies>,
    exists: impl Fn(&str) -> bool,
) -> ReviewCopies {
    for pair in earlier.map(|e| e.pairs).unwrap_or_default() {
        if exists(&pair.0) && !new.pairs.contains(&pair) {
            new.pairs.push(pair);
        }
    }
    new
}

/// The review has ended: its copies are no longer pinned, and a Studio
/// started later doesn't pin them again. The pairs stay, for an answer
/// still on its way.
pub fn ended() {
    if let Some(review) = latest().as_mut() {
        review.pins = Pins::default();
    }
    // Our own file: when it can't be removed, the next start only pins
    // copies a little longer.
    let _ = std::fs::remove_file(review_copies_file());
}

/// `event` as the page needs it: an answer, a kill-range edit or a review
/// ended by a slow load (#1994) for a copy (trimmed, converted, or both)
/// names the copy's original, the demo the page's rows are keyed by. Any
/// other event is unchanged.
pub fn answered(event: ReviewEvent) -> ReviewEvent {
    let slot = latest();
    let pairs = slot.as_ref().map(|r| r.pairs.as_slice()).unwrap_or(&[]);
    original_named(event, pairs)
}

/// [`answered`]'s rule for `pairs`: the original of the event's copy; with
/// two for one copy, the one the row key starts with (Studio's keys begin
/// with the demo's path), else the first. A key that starts with the copy's
/// own path is the copy's own Master Demo Queue row (a From here on a
/// trimmed copy added one before reviews trimmed), so its event stays.
fn original_named(mut event: ReviewEvent, pairs: &[(String, String)]) -> ReviewEvent {
    // A review ended on a copy's slow load names the original (#1994).
    if let ReviewEvent::Ended {
        demo: Some(demo), ..
    } = &mut event
        && let Some((_, original)) = pairs.iter().find(|(c, _)| c == demo)
    {
        *demo = original.clone();
        return event;
    }
    if let ReviewEvent::Answer { demo, key, .. } | ReviewEvent::Edit { demo, key, .. } = &mut event
    {
        if key.starts_with(demo.as_str()) {
            return event;
        }
        let mut originals = pairs.iter().filter(|(c, _)| c == demo).map(|(_, o)| o);
        let first = originals.clone().next();
        let by_key = originals.find(|o| key.starts_with(o.as_str()));
        if let Some(original) = by_key.or(first) {
            *demo = original.clone();
        }
    }
    event
}

/// Beside the review queue: the latest review's pairs, one
/// `copy<TAB>original` per line, for [`keep_earlier_review`].
const REVIEW_COPIES_FILE: &str = "review_copies.tsv";

fn review_copies_file() -> PathBuf {
    native::shared::paths::get_appdata_dir().join(REVIEW_COPIES_FILE)
}

fn pairs_text(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(copy, original)| format!("{copy}\t{original}\n"))
        .collect()
}

fn parse_pairs_text(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(copy, original)| (copy.to_string(), original.to_string()))
        .collect()
}

/// At start, while a game is running (it may still be reviewing): pins the
/// copies of the review Studio last sent and restores their pairs, so the
/// copies aren't pruned under it and its answers, read once the next review
/// starts a listener, find their rows. Copies already gone are left out.
/// With no game running the review is over, and nothing is pinned.
pub fn keep_earlier_review() {
    if native::sys::process::game_pids().is_empty() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(review_copies_file()) else {
        return;
    };
    let roots = [Folders::studio().copies, trimmed_copies::copies_root()];
    let restored = restored_copies(&text, &roots);
    let mut slot = latest();
    if slot.is_none() && !restored.pairs.is_empty() {
        *slot = Some(restored);
    }
}

/// The pairs in `text` whose copy is a file under one of `roots` (the
/// converted and the trimmed copies' folders), pinned.
fn restored_copies(text: &str, roots: &[PathBuf]) -> ReviewCopies {
    let mut copies = ReviewCopies::default();
    for (copy, original) in parse_pairs_text(text) {
        let path = Path::new(&copy);
        if roots.iter().any(|root| path.starts_with(root)) && path.is_file() {
            copies.add(path, &original);
        }
    }
    copies
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol48_demos::test_scratch::Scratch;
    use native::review_queue::{format_queue, parse_event};

    fn highlight(demo: String, key: &str) -> ReviewHighlight {
        ReviewHighlight {
            demo,
            key: key.to_string(),
            player: String::new(),
            kill_times: vec![1.0],
            from: 1,
            to: 1,
            answered: None,
            note: String::new(),
            spectate: None,
            kills: Vec::new(),
            kill_seconds: Vec::new(),
        }
    }

    /// A review on an engine every demo is under the limit of.
    fn no_trim(_: &Path, _: &mut dyn FnMut(CopyStep)) -> Result<Option<PathBuf>, String> {
        Ok(None)
    }

    /// Makes `folder`'s copy look last used a day ago.
    fn backdate(folder: &Path) {
        let marker = std::fs::File::options()
            .write(true)
            .open(folder.join(native::patch::copy_cache::USED_MARKER))
            .unwrap();
        marker
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(86_400))
            .unwrap();
    }

    #[test]
    fn a_review_swaps_each_protocol_47_demo_for_its_copy_and_keeps_the_keys() {
        let s = Scratch::new("review");
        let (reviewed, copies) = review_highlights(
            vec![
                highlight(s.old(), "a"),
                highlight(s.new_demo(), "b"),
                highlight(s.old(), "c"),
            ],
            &s.folders(),
            &mut no_trim,
            &mut |_, _| {},
        )
        .unwrap();
        assert!(Path::new(&reviewed[0].demo).starts_with(s.dir.join("copies")));
        assert_eq!(reviewed[1].demo, s.new_demo());
        assert_eq!(reviewed[2].demo, reviewed[0].demo);
        let keys: Vec<&str> = reviewed.iter().map(|h| h.key.as_str()).collect();
        assert_eq!(keys, ["a", "b", "c"]);

        // The review's copy outlives a prune to nothing until its pins go
        // (made long ago, so only the pin keeps it).
        let folder = Path::new(&reviewed[0].demo).parent().unwrap().to_path_buf();
        backdate(&folder);
        assert_eq!(prune(&s.dir.join("copies"), 0), 0);
        assert!(Path::new(&reviewed[0].demo).is_file());
        drop(copies);
        assert_eq!(prune(&s.dir.join("copies"), 0), 1);
    }

    /// The answer the game sends for `file`, row `key`, mapped by `copies`.
    fn answer_for(file: &str, key: &str, copies: &ReviewCopies) -> String {
        let line = format!("[dod-studio] REVIEW\t{file}\t{key}\tyes\t1\t1\t");
        match original_named(parse_event(&line).unwrap(), &copies.pairs) {
            ReviewEvent::Answer { demo, .. } => demo,
            other => panic!("{other:?}"),
        }
    }

    /// A demo over the limit whose trimmed copy is protocol 47 (a 2004
    /// recording): the trimmed copy is converted, never the original, and the
    /// game's answer for the converted copy lands on the original's row.
    #[test]
    fn a_trimmed_copy_is_made_first_and_then_converted() {
        let s = Scratch::new("review_trim_convert");
        let original = s
            .dir
            .join("over the limit.dem")
            .to_string_lossy()
            .into_owned();
        // Stands in for the trimmed copy: a protocol-47 file. The original
        // isn't there at all, so converting it would fail.
        let trimmed = s.old.clone();
        let mut asked: Vec<PathBuf> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let (reviewed, copies) = review_highlights(
            vec![
                highlight(original.clone(), "row-1"),
                highlight(original.clone(), "row-2"),
            ],
            &s.folders(),
            &mut |demo, report| {
                asked.push(demo.to_path_buf());
                report(CopyStep {
                    status: format!("trimming {}", demo.display()),
                    fraction: 0.5,
                });
                Ok(Some(trimmed.clone()))
            },
            &mut |place, step| {
                assert_eq!(place, DemoPlace { index: 0, total: 1 });
                lines.push(step.status);
            },
        )
        .unwrap();
        assert_eq!(asked, vec![PathBuf::from(&original)], "trimmed once");
        let played = &reviewed[0].demo;
        assert!(
            Path::new(played).starts_with(s.dir.join("copies")),
            "{played}"
        );
        assert_eq!(reviewed[1].demo, *played);
        // Converted from the trimmed copy: the same bytes as the 48 fixture.
        assert_eq!(
            std::fs::read(played).unwrap(),
            std::fs::read(&s.new).unwrap()
        );
        assert!(lines[0].starts_with("trimming"), "{lines:?}");
        assert!(
            lines[1..].iter().all(|l| l.contains("old.dem")),
            "{lines:?}"
        );
        // Only the file the game plays is paired.
        assert_eq!(copies.pairs, vec![(played.clone(), original.clone())]);
        assert_eq!(answer_for(played, "row-2", &copies), original);
    }

    /// A trimmed copy that is protocol 48 plays as it is, and answers naming
    /// it land on the original's row.
    #[test]
    fn a_trimmed_copy_under_protocol_48_plays_itself() {
        let s = Scratch::new("review_trim_only");
        let original = s
            .dir
            .join("lennon2_hltv.dem")
            .to_string_lossy()
            .into_owned();
        let trimmed = s.new.clone();
        let (reviewed, copies) = review_highlights(
            vec![
                highlight(original.clone(), "row-1"),
                highlight(s.new_demo(), "row-2"),
            ],
            &s.folders(),
            &mut |demo, _| Ok((demo == Path::new(&original)).then(|| trimmed.clone())),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(reviewed[0].demo, s.new_demo());
        assert!(!s.dir.join("copies").exists(), "nothing converted");
        assert_eq!(copies.pairs, vec![(s.new_demo(), original.clone())]);
        assert_eq!(answer_for(&s.new_demo(), "row-1", &copies), original);
    }

    #[test]
    fn a_demo_that_cannot_be_trimmed_stops_the_review_with_its_line() {
        let s = Scratch::new("review_trim_refused");
        let e = review_highlights(
            vec![highlight(s.new_demo(), "row-1")],
            &s.folders(),
            &mut |_, _| Err("new.dem has more entities than the game takes".to_string()),
            &mut |_, _| {},
        )
        .err()
        .unwrap();
        assert_eq!(e, "new.dem has more entities than the game takes");
    }

    #[test]
    fn each_step_says_which_of_the_reviews_demos_it_is_on() {
        let s = Scratch::new("review_places");
        let mut places = Vec::new();
        let other = s.dir.join("other.dem");
        std::fs::copy(&s.new, &other).unwrap();
        let other = other.to_string_lossy().into_owned();
        review_highlights(
            vec![
                highlight(s.new_demo(), "a"),
                highlight(s.new_demo(), "b"),
                highlight(other, "c"),
            ],
            &s.folders(),
            &mut |_, report| {
                report(CopyStep {
                    status: String::new(),
                    fraction: 0.0,
                });
                Ok(None)
            },
            &mut |place, _| places.push((place.index, place.total)),
        )
        .unwrap();
        assert_eq!(places, [(0, 2), (1, 2)]);
    }

    #[test]
    fn a_review_counts_each_demo_once() {
        let demos = [
            highlight("D:/a.dem".to_string(), "1"),
            highlight("D:/b.dem".to_string(), "2"),
            highlight("D:/a.dem".to_string(), "3"),
        ];
        assert_eq!(demo_count(&demos), 2);
        assert_eq!(demo_count(&[]), 0);
    }

    #[test]
    fn an_answer_for_a_reviewed_copy_names_the_original_again() {
        let s = Scratch::new("review_answer");
        let (reviewed, copies) = review_highlights(
            vec![highlight(s.old(), "row-1")],
            &s.folders(),
            &mut no_trim,
            &mut |_, _| {},
        )
        .unwrap();
        let copy = reviewed[0].demo.clone();
        assert_ne!(copy, s.old());
        // The queue the game reads names the copy...
        let queue = format_queue(&reviewed, None, None);
        assert!(queue.lines().nth(1).unwrap().starts_with(&copy));
        // ...and the game echoes it back, as goldsrc-hooks review.rs writes
        // its answer and form lines.
        for line in [
            format!("[dod-studio] REVIEW\t{copy}\trow-1\tyes\t1\t1\t"),
            format!("[dod-studio] REVIEW_EDIT\t{copy}\trow-1\t1\t1\tnice"),
        ] {
            let event = original_named(parse_event(&line).expect(&line), &copies.pairs);
            match event {
                ReviewEvent::Answer { demo, key, .. } | ReviewEvent::Edit { demo, key, .. } => {
                    assert_eq!(demo, s.old(), "{line}");
                    assert_eq!(key, "row-1");
                }
                other => panic!("{other:?}"),
            }
        }
        // A protocol-48 demo's answer is left alone.
        let line = format!("[dod-studio] REVIEW\t{}\trow-2\tno\t1\t1\t", s.new_demo());
        let event = original_named(parse_event(&line).unwrap(), &copies.pairs);
        assert!(matches!(event, ReviewEvent::Answer { demo, .. } if demo == s.new_demo()));
    }

    #[test]
    fn two_originals_sharing_one_copy_each_get_their_own_answers() {
        let pairs = vec![
            (
                "C:/copies/k/a_p48.dem".to_string(),
                "D:/one/a.dem".to_string(),
            ),
            (
                "C:/copies/k/a_p48.dem".to_string(),
                "E:/two/a.dem".to_string(),
            ),
        ];
        let answer = |key: &str| ReviewEvent::Answer {
            demo: "C:/copies/k/a_p48.dem".to_string(),
            key: key.to_string(),
            verdict: "yes".to_string(),
            from: 1,
            to: 1,
            note: String::new(),
        };
        for (key, original) in [
            ("D:/one/a.dem#8#100#200", "D:/one/a.dem"),
            ("E:/two/a.dem#8#100#200", "E:/two/a.dem"),
            ("some other key", "D:/one/a.dem"),
        ] {
            let ReviewEvent::Answer { demo, .. } = original_named(answer(key), &pairs) else {
                panic!("not an answer");
            };
            assert_eq!(demo, original, "{key}");
        }
        // Both pairs are kept when they are added.
        let mut copies = ReviewCopies::default();
        copies.add(Path::new("C:/copies/k/a_p48.dem"), "D:/one/a.dem");
        copies.add(Path::new("C:/copies/k/a_p48.dem"), "E:/two/a.dem");
        copies.add(Path::new("C:/copies/k/a_p48.dem"), "E:/two/a.dem");
        assert_eq!(copies.pairs.len(), 2);
    }

    /// The queue holds the original and, as a row of its own, its trimmed
    /// copy: the copy row's answers stay on the copy row.
    #[test]
    fn a_copy_with_its_own_queue_row_keeps_its_answers() {
        let copy = "C:/trimmed_demos/v1-246-k/a_trimmed.dem";
        let pairs = vec![(copy.to_string(), "D:/demos/a.dem".to_string())];
        let event = |key: &str| ReviewEvent::Edit {
            demo: copy.to_string(),
            key: key.to_string(),
            from: 1,
            to: 2,
            note: "n".to_string(),
        };
        for (key, row) in [
            (format!("{copy}#3#100#200"), copy),
            ("D:/demos/a.dem#3#100#200".to_string(), "D:/demos/a.dem"),
        ] {
            let ReviewEvent::Edit { demo, .. } = original_named(event(&key), &pairs) else {
                panic!("not an edit");
            };
            assert_eq!(demo, row, "{key}");
        }
    }

    #[test]
    fn a_review_ended_on_a_copys_slow_load_names_the_original() {
        let copy = "C:/trimmed_demos/v1-246-k/a_trimmed.dem";
        let pairs = vec![(copy.to_string(), "D:/demos/a.dem".to_string())];
        let ended = |demo: Option<&str>| ReviewEvent::Ended {
            reason: native::review_queue::LOAD_TIMEOUT_REASON.to_string(),
            demo: demo.map(str::to_string),
            id: None,
        };
        assert_eq!(
            original_named(ended(Some(copy)), &pairs),
            ended(Some("D:/demos/a.dem"))
        );
        // Not a copy, or no demo named: unchanged.
        assert_eq!(
            original_named(ended(Some("G:/b.dem")), &pairs),
            ended(Some("G:/b.dem"))
        );
        assert_eq!(original_named(ended(None), &pairs), ended(None));
    }

    #[test]
    fn a_new_review_keeps_the_earlier_pairs_whose_copies_still_exist() {
        let pair = |c: &str, o: &str| (c.to_string(), o.to_string());
        let earlier = ReviewCopies {
            pins: Pins::default(),
            pairs: vec![pair("kept_p48.dem", "a.dem"), pair("gone_p48.dem", "b.dem")],
        };
        let new = ReviewCopies {
            pins: Pins::default(),
            pairs: vec![pair("new_p48.dem", "c.dem")],
        };
        let merged = with_earlier_pairs(new, Some(earlier), |c| c != "gone_p48.dem");
        assert_eq!(
            merged.pairs,
            vec![pair("new_p48.dem", "c.dem"), pair("kept_p48.dem", "a.dem")]
        );
    }

    #[test]
    fn the_review_copies_file_reads_back_what_was_written() {
        let pairs = vec![
            (
                "C:/copies/v1-1-2/a_p48.dem".to_string(),
                "D:/demos/a b.dem".to_string(),
            ),
            (
                "C:/copies/v1-1-2/a_p48.dem".to_string(),
                "E:/x/a b.dem".to_string(),
            ),
            (
                "C:/copies/v1-3-4/c_p48.dem".to_string(),
                "D:/demos/c.dem".to_string(),
            ),
        ];
        assert_eq!(parse_pairs_text(&pairs_text(&pairs)), pairs);
        assert!(parse_pairs_text("no tab here\n").is_empty());
    }

    #[test]
    fn only_copies_still_under_the_root_are_restored() {
        let s = Scratch::new("review_restore");
        let (reviewed, _held) = review_highlights(
            vec![highlight(s.old(), "a")],
            &s.folders(),
            &mut no_trim,
            &mut |_, _| {},
        )
        .unwrap();
        let copy = reviewed[0].demo.clone();
        let text = format!(
            "{copy}\t{}\n{}\tx.dem\nC:/elsewhere/y_p48.dem\ty.dem\n",
            s.old(),
            s.dir
                .join("copies")
                .join("gone")
                .join("z_p48.dem")
                .display()
        );
        let restored = restored_copies(&text, &[s.dir.join("copies")]);
        assert_eq!(restored.pairs, vec![(copy.clone(), s.old())]);

        // A trimmed copy under the trimmed-copies folder is restored too,
        // beside the converted one.
        let trimmed = s.dir.join("trimmed").join("v1-246-k").join("a_trimmed.dem");
        std::fs::create_dir_all(trimmed.parent().unwrap()).unwrap();
        std::fs::write(&trimmed, b"HLDEMO").unwrap();
        let trimmed = trimmed.to_string_lossy().into_owned();
        let text = format!("{copy}\t{}\n{trimmed}\ta.dem\n", s.old());
        let roots = [s.dir.join("copies"), s.dir.join("trimmed")];
        assert_eq!(
            restored_copies(&text, &roots).pairs,
            vec![(copy, s.old()), (trimmed, "a.dem".to_string())]
        );
    }
}
