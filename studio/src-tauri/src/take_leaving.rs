// studio/src-tauri/src/take_leaving.rs
//
// The takes leaving the Render tab: their rows are out (or about to go) and
// their folder is being deleted or moved to the Recycle Bin, by take cleanup
// or Delete Take. A Scan for Takes must not list such a take again (#2022),
// and it must not read the disk under the jobs lock to tell, so this module
// answers from memory: which takes are leaving now, and which have left since
// a scan's walk started. A take that left keeps a folder in some layouts (a
// recycle that leaves `dodstudio_take.json` behind, a permanent delete that
// failed partway), so "left since the walk" is what counts, not the disk.
//
// Kept apart from take cleanup's DELETING list (`take_cleanup_manager.rs`):
// that one holds a whole cleanup batch at once, for the room Render While
// Capturing counts on, while a take here is one whose rows are leaving.

use lock_recover::lock_or_recover;
use native::hlcr::take_cleanup::folder_key;
use std::path::Path;
use std::sync::Mutex;

struct Record {
    /// Takes leaving now (`folder_key`s).
    now: Vec<String>,
    /// Takes that stopped leaving while a scan was open, with the count at
    /// the time; pruned once no open scan started before them.
    left: Vec<(String, u64)>,
    /// Raised each time a take is added to `left`.
    count: u64,
    /// The `count` each open scan started at.
    scans: Vec<u64>,
}

/// One lock for all of it, held only for a push, a remove or a look: never
/// while the disk is read, and never while the jobs lock is taken (the merge
/// takes this one inside the jobs lock).
static RECORD: Mutex<Record> = Mutex::new(Record {
    now: Vec::new(),
    left: Vec::new(),
    count: 0,
    scans: Vec::new(),
});

/// A take on the leaving list while this lives. Dropping it records the take
/// as left for every scan open by then.
pub(crate) struct Leaving {
    key: String,
}

impl Leaving {
    /// Off the list without counting as left: its rows never left, or are back.
    /// Leaves the key empty, which tells `drop` there is nothing more to do.
    pub(crate) fn stays(mut self) {
        let key = std::mem::take(&mut self.key);
        remove_one(&mut lock_or_recover(&RECORD).now, &key);
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        if self.key.is_empty() {
            return;
        }
        let mut record = lock_or_recover(&RECORD);
        remove_one(&mut record.now, &self.key);
        if !record.scans.is_empty() {
            record.count += 1;
            let count = record.count;
            record.left.push((self.key.clone(), count));
        }
    }
}

fn remove_one(list: &mut Vec<String>, key: &str) {
    if let Some(i) = list.iter().position(|k| k == key) {
        list.swap_remove(i);
    }
}

/// Puts a take on the leaving list until the returned guard drops: call it
/// before the take's rows leave, and drop it once its folder is deleted or
/// moved, or the delete was given up.
pub(crate) fn leaving(take_folder: &Path) -> Leaving {
    let key = folder_key(&take_folder.to_string_lossy());
    lock_or_recover(&RECORD).now.push(key.clone());
    Leaving { key }
}

/// Marks every take in `folders` as leaving, then runs `remove_rows`, which
/// takes their rows out of the Render tab: a scan in between leaves them out,
/// since they are marked before a row goes. When `remove_rows` fails no row
/// left, so none stays marked or counts as left.
pub(crate) fn leave_then<'a, T>(
    folders: impl IntoIterator<Item = &'a Path>,
    remove_rows: impl FnOnce() -> Result<T, String>,
) -> Result<(Vec<Leaving>, T), String> {
    let marks: Vec<Leaving> = folders.into_iter().map(leaving).collect();
    match remove_rows() {
        Ok(value) => Ok((marks, value)),
        Err(e) => {
            marks.into_iter().for_each(Leaving::stays);
            Err(e)
        }
    }
}

/// Whether the take at `take_folder` is leaving now. The app asks only
/// through a [`ScanWindow`]; the tests ask this.
#[cfg(test)]
pub(crate) fn take_leaving(take_folder: &str) -> bool {
    let key = folder_key(take_folder);
    lock_or_recover(&RECORD).now.contains(&key)
}

/// One Scan for Takes, open from before its walk until its merge is over.
pub(crate) struct ScanWindow {
    start: u64,
}

/// Opens a scan: from now on a take that stops leaving is remembered until
/// this drops, so the merge can leave out a take the walk found before its
/// delete ended.
pub(crate) fn scan_window() -> ScanWindow {
    let mut record = lock_or_recover(&RECORD);
    let start = record.count;
    record.scans.push(start);
    ScanWindow { start }
}

impl ScanWindow {
    /// Whether this scan leaves out the take at `take_folder`: it is leaving
    /// now, or it left since this scan started, whatever is on disk (the
    /// next scan reads it fresh). Memory only, so it is asked under the jobs
    /// lock.
    pub(crate) fn leaves_out(&self, take_folder: &str) -> bool {
        let key = folder_key(take_folder);
        let record = lock_or_recover(&RECORD);
        record.now.contains(&key)
            || record
                .left
                .iter()
                .any(|(k, count)| *count > self.start && *k == key)
    }
}

impl Drop for ScanWindow {
    fn drop(&mut self) {
        let mut record = lock_or_recover(&RECORD);
        if let Some(i) = record.scans.iter().position(|s| *s == self.start) {
            record.scans.swap_remove(i);
        }
        match record.scans.iter().min().copied() {
            Some(oldest) => record.left.retain(|(_, count)| *count > oldest),
            None => record.left.clear(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn take(name: &str) -> (PathBuf, String) {
        let path = PathBuf::from("dod_test_leaving_2022").join(name);
        let text = path.to_string_lossy().into_owned();
        (path, text)
    }

    /// #2022: a take is leaving from its mark until its guard drops, and only
    /// that take.
    #[test]
    fn a_take_reads_as_leaving_while_its_guard_lives() {
        let (path, name) = take("now");
        assert!(!take_leaving(&name));
        {
            let _leaving = leaving(&path);
            assert!(take_leaving(&name));
            assert!(!take_leaving(&format!("{name}_other")));
        }
        assert!(!take_leaving(&name));
    }

    /// #2022 (review 2, findings 8 and 9): a take whose delete ends while a
    /// scan is open stays left out of that scan whatever is on disk (here
    /// nothing is checked at all), and a scan opened after the delete ended
    /// lists it.
    #[test]
    fn a_take_that_left_since_the_walk_started_gets_no_row() {
        let (path, name) = take("left_since");
        let scan = scan_window();
        let mark = leaving(&path);
        assert!(scan.leaves_out(&name));
        drop(mark);
        assert!(!take_leaving(&name));
        assert!(scan.leaves_out(&name), "left since the walk started");
        let later = scan_window();
        assert!(!later.leaves_out(&name), "a later scan reads it fresh");
        drop(scan);
        drop(later);
        assert!(!scan_window().leaves_out(&name));
    }

    /// A take that left before a scan opened is not left out of it.
    #[test]
    fn a_take_that_left_before_the_scan_is_listed() {
        let (path, name) = take("left_before");
        let other = scan_window();
        drop(leaving(&path));
        let scan = scan_window();
        assert!(!scan.leaves_out(&name));
        assert!(other.leaves_out(&name));
    }

    /// #2022 (review 2, finding 11): the rows are taken out with every take
    /// already marked, and a failed removal leaves none marked or counted as
    /// left.
    #[test]
    fn rows_leave_only_with_their_takes_marked() {
        let (a, a_name) = take("mark_a");
        let (b, b_name) = take("mark_b");
        let scan = scan_window();
        let (marks, ()) = leave_then([a.as_path(), b.as_path()], || {
            assert!(take_leaving(&a_name) && take_leaving(&b_name));
            Ok(())
        })
        .expect("rows out");
        assert!(take_leaving(&a_name) && take_leaving(&b_name));
        drop(marks);
        assert!(scan.leaves_out(&a_name) && scan.leaves_out(&b_name));

        let (c, c_name) = take("mark_c");
        let refused = leave_then([c.as_path()], || {
            assert!(take_leaving(&c_name));
            Err::<(), _>("refused".to_string())
        });
        assert!(refused.is_err());
        assert!(!take_leaving(&c_name));
        assert!(!scan.leaves_out(&c_name), "its rows never left");
    }
}
