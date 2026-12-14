//! The Render tab's passes that read a take's files while they run: its
//! pictures (#1069, the thumbnail and the contact sheet) and its checks
//! (#1084). Each one is listed here from before it looks at the take until it
//! ends, so a delete can stop every pass reading a take and wait for FFmpeg to
//! let go of its files first.
//!
//! Without it a take cleanup failed with "being used by another process": the
//! checks pass starts on the first finished take the moment a render batch
//! ends, which is the moment that batch's finished takes are deleted, and only
//! the pictures pass was ever stopped (#1438, #2013).
//!
//! A pass lists itself before it checks the take is still on the Render tab
//! ([`TakeReaders::start_listed`] is the only way in), and a delete takes the
//! take's rows out before it stops what reads it, so either the pass finds the
//! take gone or the delete finds the pass. A Scan for Takes that lists the
//! take again mid-delete is outside this (#2022).

use lock_recover::{read_or_recover, write_or_recover};
use native::hlcr::take_cleanup::folder_key;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// How long a delete waits for the passes reading a take to stop: FFmpeg is
/// killed within a poll of the cancel.
pub(crate) const STOP_WAIT: Duration = Duration::from_secs(5);

/// Which pass reads a take, for the activity log's line when a delete stops
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadKind {
    /// The row's thumbnail (the background pass).
    Thumbnail,
    /// The contact sheet a click on the thumbnail opens.
    ContactSheet,
    /// The take checks (#1084).
    Checks,
}

impl ReadKind {
    fn name(self) -> &'static str {
        match self {
            ReadKind::Thumbnail => "thumbnail",
            ReadKind::ContactSheet => "contact sheet",
            ReadKind::Checks => "take checks",
        }
    }
}

/// Every pass reading a take now.
#[derive(Default)]
pub struct TakeReaders {
    reading: Arc<RwLock<Vec<Reading>>>,
    next_id: AtomicU64,
}

struct Reading {
    id: u64,
    /// The take's `folder_key`.
    key: String,
    kind: ReadKind,
    cancel: Arc<AtomicBool>,
}

/// One pass on [`TakeReaders`] while this lives, so every way out of it
/// (done, failed, cancelled) takes it off again.
pub(crate) struct Reader {
    reading: Arc<RwLock<Vec<Reading>>>,
    id: u64,
}

impl Drop for Reader {
    fn drop(&mut self) {
        write_or_recover(&self.reading).retain(|r| r.id != self.id);
    }
}

/// What [`TakeReaders::stop_in`] did: the passes it stopped, and those of them
/// still reading when its wait ran out (the delete goes ahead anyway).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct StopOutcome {
    pub stopped: Vec<ReadKind>,
    pub still_reading: Vec<ReadKind>,
}

/// `kinds` as words for a log line, each kind once: "take checks and
/// thumbnail".
fn kinds_text(kinds: &[ReadKind]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for kind in kinds {
        if !names.contains(&kind.name()) {
            names.push(kind.name());
        }
    }
    names.join(" and ")
}

impl StopOutcome {
    /// Writes the activity-log lines for this stop: `stopped(passes)` when it
    /// stopped any, then `still_reading(passes)` when some outlived the wait.
    /// Each gets the passes as words. Nothing when no pass read the take.
    pub(crate) fn log(
        &self,
        stopped: impl FnOnce(&str) -> String,
        still_reading: impl FnOnce(&str) -> String,
    ) {
        if !self.stopped.is_empty() {
            native::log_markdown(&stopped(&kinds_text(&self.stopped)));
        }
        if !self.still_reading.is_empty() {
            native::log_markdown(&still_reading(&kinds_text(&self.still_reading)));
        }
    }
}

/// Whether the take `key` is `folder` itself or inside it (both
/// `folder_key`s), so a take is found by its capture block's folder too.
fn is_in(key: &str, folder: &str) -> bool {
    key == folder
        || key
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\'))
}

impl TakeReaders {
    /// Lists a `kind` pass reading `take_folder` until the returned guard
    /// drops. Private: a command goes through [`Self::start_listed`].
    fn start(&self, take_folder: &str, kind: ReadKind, cancel: Arc<AtomicBool>) -> Reader {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        write_or_recover(&self.reading).push(Reading {
            id,
            key: folder_key(take_folder),
            kind,
            cancel,
        });
        Reader {
            reading: Arc::clone(&self.reading),
            id,
        }
    }

    /// Lists a `kind` pass reading `take_folder`, then asks `check_listed`
    /// whether the take is still a Render tab row (`take_preview_manager::
    /// check_listed`). In that order, so a delete that took the rows out
    /// either finds this pass or this pass finds the take gone (#2013).
    /// `cancel` is the flag that stops the pass: its FFmpeg is killed within a
    /// poll of it being set. Refused with `check_listed`'s error, and nothing
    /// left listed, when the take isn't a row.
    pub(crate) fn start_listed(
        &self,
        take_folder: &str,
        kind: ReadKind,
        cancel: Arc<AtomicBool>,
        check_listed: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Reader, String> {
        let reader = self.start(take_folder, kind, cancel);
        check_listed(take_folder)?;
        Ok(reader)
    }

    /// Stops every pass reading a take in `folder` (a take's folder or its
    /// capture block's) and waits up to `wait` for all of them to end. A pass
    /// that outlives the wait is left to end by itself, and named in the
    /// outcome's `still_reading`: the delete then still runs and reports what
    /// it couldn't remove.
    pub(crate) fn stop_in(&self, folder: &Path, wait: Duration) -> StopOutcome {
        let folder = folder_key(&folder.to_string_lossy());
        let stopping: Vec<(u64, ReadKind)> = read_or_recover(&self.reading)
            .iter()
            .filter(|r| is_in(&r.key, &folder))
            .map(|r| {
                r.cancel.store(true, Ordering::Relaxed);
                (r.id, r.kind)
            })
            .collect();
        if stopping.is_empty() {
            return StopOutcome::default();
        }
        let listed = |id: u64| read_or_recover(&self.reading).iter().any(|r| r.id == id);
        let end = Instant::now() + wait;
        while Instant::now() < end && stopping.iter().any(|&(id, _)| listed(id)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        StopOutcome {
            still_reading: stopping
                .iter()
                .filter(|&&(id, _)| listed(id))
                .map(|&(_, kind)| kind)
                .collect(),
            stopped: stopping.into_iter().map(|(_, kind)| kind).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: fn(&str) -> Result<(), String> = |_| Ok(());

    /// A pass that ends (as its FFmpeg is killed) a moment after its flag is
    /// set, like the real ones.
    fn pass_ending_on_cancel(
        readers: &Arc<TakeReaders>,
        take: &'static str,
        kind: ReadKind,
    ) -> (Arc<AtomicBool>, std::thread::JoinHandle<()>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let started = Arc::new(std::sync::Barrier::new(2));
        let thread = {
            let readers = Arc::clone(readers);
            let cancel = Arc::clone(&cancel);
            let started = Arc::clone(&started);
            std::thread::spawn(move || {
                let _reading = readers
                    .start_listed(take, kind, Arc::clone(&cancel), LISTED)
                    .unwrap();
                started.wait();
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(50));
            })
        };
        started.wait();
        (cancel, thread)
    }

    fn reading_count(readers: &TakeReaders) -> usize {
        readers.reading.read().unwrap().len()
    }

    /// #2013: the checks pass reading a take and a picture pass reading the
    /// same take are both stopped, and the delete waits until both let go.
    #[test]
    fn every_pass_reading_a_take_being_deleted_is_stopped_and_waited_for() {
        let readers = Arc::new(TakeReaders::default());
        let take = r"D:\Takes\s\b1\take0000";
        let (checks, checks_pass) = pass_ending_on_cancel(&readers, take, ReadKind::Checks);
        let (sheet, sheet_pass) = pass_ending_on_cancel(&readers, take, ReadKind::ContactSheet);
        // By its capture block's folder, spelled another way.
        let outcome = readers.stop_in(Path::new("d:/takes/s/b1"), Duration::from_secs(5));
        assert_eq!(
            outcome,
            StopOutcome {
                stopped: vec![ReadKind::Checks, ReadKind::ContactSheet],
                still_reading: vec![],
            }
        );
        assert!(checks.load(Ordering::Relaxed) && sheet.load(Ordering::Relaxed));
        assert_eq!(reading_count(&readers), 0, "both ended before the delete");
        checks_pass.join().unwrap();
        sheet_pass.join().unwrap();
    }

    #[test]
    fn a_pass_on_another_take_is_left_alone() {
        let readers = TakeReaders::default();
        let flag = Arc::new(AtomicBool::new(false));
        let _reading = readers.start(
            r"D:\takes\s\b10\take0000",
            ReadKind::Checks,
            Arc::clone(&flag),
        );
        assert_eq!(
            readers.stop_in(Path::new(r"D:\takes\s\b1"), Duration::from_secs(1)),
            StopOutcome::default()
        );
        assert!(!flag.load(Ordering::Relaxed));
    }

    #[test]
    fn a_finished_pass_leaves_nothing_to_stop() {
        let readers = TakeReaders::default();
        let flag = Arc::new(AtomicBool::new(false));
        drop(readers.start(
            r"D:\takes\s\b0\take0000",
            ReadKind::Thumbnail,
            Arc::clone(&flag),
        ));
        assert_eq!(reading_count(&readers), 0);
        assert_eq!(
            readers.stop_in(Path::new(r"D:\takes\s\b0"), Duration::from_secs(1)),
            StopOutcome::default()
        );
        assert!(!flag.load(Ordering::Relaxed));
    }

    /// A pass that won't end keeps the delete waiting only as long as asked,
    /// and the outcome says it is still reading (#2017 review).
    #[test]
    fn a_pass_that_does_not_end_is_waited_for_only_so_long() {
        let readers = TakeReaders::default();
        let _reading = readers.start(r"D:\takes\s\b0\take0000", ReadKind::Checks, Arc::default());
        let started = Instant::now();
        let outcome = readers.stop_in(Path::new(r"D:\takes\s\b0"), Duration::from_millis(100));
        assert_eq!(outcome.stopped, vec![ReadKind::Checks]);
        assert_eq!(outcome.still_reading, vec![ReadKind::Checks]);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    /// #2017 review: the order the fix rests on is the helper's, not the
    /// caller's. A take that isn't a row is refused with nothing left listed,
    /// and the check is asked only once the pass is listed.
    #[test]
    fn a_pass_lists_itself_before_the_take_is_checked_and_not_at_all_when_refused() {
        let readers = TakeReaders::default();
        let take = r"D:\takes\s\b0\take0000";
        let refused = readers.start_listed(take, ReadKind::Checks, Arc::default(), |_| {
            assert_eq!(reading_count(&readers), 1, "listed before the check");
            Err("not listed".to_string())
        });
        assert_eq!(refused.err().as_deref(), Some("not listed"));
        assert_eq!(reading_count(&readers), 0);

        let flag = Arc::new(AtomicBool::new(false));
        let _reading = readers
            .start_listed(take, ReadKind::Thumbnail, Arc::clone(&flag), LISTED)
            .unwrap();
        let outcome = readers.stop_in(Path::new(take), Duration::from_millis(50));
        assert_eq!(outcome.stopped, vec![ReadKind::Thumbnail]);
        assert!(flag.load(Ordering::Relaxed));
    }

    #[test]
    fn the_log_names_each_kind_of_pass_once() {
        assert_eq!(
            kinds_text(&[ReadKind::Checks, ReadKind::Thumbnail, ReadKind::Checks]),
            "take checks and thumbnail"
        );
        assert_eq!(kinds_text(&[ReadKind::ContactSheet]), "contact sheet");
    }

    #[test]
    fn a_take_is_in_its_own_folder_and_its_block_but_not_a_like_named_one() {
        assert!(is_in(r"d:\t\b1\take0000", r"d:\t\b1\take0000"));
        assert!(is_in(r"d:\t\b1\take0000", r"d:\t\b1"));
        assert!(!is_in(r"d:\t\b10\take0000", r"d:\t\b1"));
    }
}
