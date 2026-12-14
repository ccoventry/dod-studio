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
//! A pass lists itself before it checks the take is still on the Render tab,
//! and a delete takes the take's rows out before it stops what reads it, so
//! either the pass finds the take gone or the delete finds the pass.

use lock_recover::lock_or_recover;
use native::hlcr::take_cleanup::folder_key;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long a delete waits for the passes reading a take to stop: FFmpeg is
/// killed within a poll of the cancel.
pub(crate) const STOP_WAIT: Duration = Duration::from_secs(5);

/// Every pass reading a take now.
#[derive(Default)]
pub struct TakeReaders {
    reading: Arc<Mutex<Vec<Reading>>>,
    next_id: AtomicU64,
}

struct Reading {
    id: u64,
    /// The take's `folder_key`.
    key: String,
    cancel: Arc<AtomicBool>,
}

/// One pass on [`TakeReaders`] while this lives, so every way out of it
/// (done, failed, cancelled) takes it off again.
pub(crate) struct Reader {
    reading: Arc<Mutex<Vec<Reading>>>,
    id: u64,
}

impl Drop for Reader {
    fn drop(&mut self) {
        lock_or_recover(&self.reading).retain(|r| r.id != self.id);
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
    /// Lists a pass reading `take_folder` until the returned guard drops.
    /// `cancel` is the flag that stops it: the pass's FFmpeg is killed within
    /// a poll of it being set.
    pub(crate) fn start(&self, take_folder: &str, cancel: Arc<AtomicBool>) -> Reader {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        lock_or_recover(&self.reading).push(Reading {
            id,
            key: folder_key(take_folder),
            cancel,
        });
        Reader {
            reading: Arc::clone(&self.reading),
            id,
        }
    }

    /// Stops every pass reading a take in `folder` (a take's folder or its
    /// capture block's) and waits up to `wait` for all of them to end. Returns
    /// how many it stopped. A pass that outlives the wait is left to end by
    /// itself; the delete then still runs and reports what it couldn't remove.
    pub(crate) fn stop_in(&self, folder: &Path, wait: Duration) -> usize {
        let folder = folder_key(&folder.to_string_lossy());
        let stopping: Vec<u64> = lock_or_recover(&self.reading)
            .iter()
            .filter(|r| is_in(&r.key, &folder))
            .map(|r| {
                r.cancel.store(true, Ordering::Relaxed);
                r.id
            })
            .collect();
        if stopping.is_empty() {
            return 0;
        }
        let end = Instant::now() + wait;
        while Instant::now() < end
            && lock_or_recover(&self.reading)
                .iter()
                .any(|r| stopping.contains(&r.id))
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        stopping.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pass that ends (as its FFmpeg is killed) a moment after its flag is
    /// set, like the real ones.
    fn pass_ending_on_cancel(
        readers: &Arc<TakeReaders>,
        take: &'static str,
    ) -> (Arc<AtomicBool>, std::thread::JoinHandle<()>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let started = Arc::new(std::sync::Barrier::new(2));
        let thread = {
            let readers = Arc::clone(readers);
            let cancel = Arc::clone(&cancel);
            let started = Arc::clone(&started);
            std::thread::spawn(move || {
                let _reading = readers.start(take, Arc::clone(&cancel));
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
        readers.reading.lock().unwrap().len()
    }

    /// #2013: the checks pass reading a take and a picture pass reading the
    /// same take are both stopped, and the delete waits until both let go.
    #[test]
    fn every_pass_reading_a_take_being_deleted_is_stopped_and_waited_for() {
        let readers = Arc::new(TakeReaders::default());
        let (checks, checks_pass) = pass_ending_on_cancel(&readers, r"D:\Takes\s\b1\take0000");
        let (sheet, sheet_pass) = pass_ending_on_cancel(&readers, r"D:\Takes\s\b1\take0000");
        // By its capture block's folder, spelled another way.
        assert_eq!(
            readers.stop_in(Path::new("d:/takes/s/b1"), Duration::from_secs(5)),
            2
        );
        assert!(checks.load(Ordering::Relaxed) && sheet.load(Ordering::Relaxed));
        assert_eq!(reading_count(&readers), 0, "both ended before the delete");
        checks_pass.join().unwrap();
        sheet_pass.join().unwrap();
    }

    #[test]
    fn a_pass_on_another_take_is_left_alone() {
        let readers = Arc::new(TakeReaders::default());
        let flag = Arc::new(AtomicBool::new(false));
        let _reading = readers.start(r"D:\takes\s\b10\take0000", Arc::clone(&flag));
        assert_eq!(
            readers.stop_in(Path::new(r"D:\takes\s\b1"), Duration::from_secs(1)),
            0
        );
        assert!(!flag.load(Ordering::Relaxed));
    }

    #[test]
    fn a_finished_pass_leaves_nothing_to_stop() {
        let readers = TakeReaders::default();
        let flag = Arc::new(AtomicBool::new(false));
        drop(readers.start(r"D:\takes\s\b0\take0000", Arc::clone(&flag)));
        assert_eq!(reading_count(&readers), 0);
        assert_eq!(
            readers.stop_in(Path::new(r"D:\takes\s\b0"), Duration::from_secs(1)),
            0
        );
        assert!(!flag.load(Ordering::Relaxed));
    }

    /// A pass that won't end keeps the delete waiting only as long as asked.
    #[test]
    fn a_pass_that_does_not_end_is_waited_for_only_so_long() {
        let readers = TakeReaders::default();
        let _reading = readers.start(r"D:\takes\s\b0\take0000", Arc::default());
        let started = Instant::now();
        assert_eq!(
            readers.stop_in(Path::new(r"D:\takes\s\b0"), Duration::from_millis(100)),
            1
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_take_is_in_its_own_folder_and_its_block_but_not_a_like_named_one() {
        assert!(is_in(r"d:\t\b1\take0000", r"d:\t\b1\take0000"));
        assert!(is_in(r"d:\t\b1\take0000", r"d:\t\b1"));
        assert!(!is_in(r"d:\t\b10\take0000", r"d:\t\b1"));
    }
}
