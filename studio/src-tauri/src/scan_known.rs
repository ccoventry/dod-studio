//! A scan's question about each file at a queued demo's path: is it still the
//! one the row was scanned from? And the file's end, which tells a copy
//! damaged after its start from the demo (#1972): kept on a row that has none
//! yet, and read beside a parse.

use std::path::Path;

use analysis::cache::{ReadStamp, read_stamp};
use native::moved_demos::KnownDemo;
use native::sys::cloud_file::CloudCheck;
use native::utils::demo_hasher::{DemoEnd, FileKey, is_same_recording};
use serde::Deserialize;

/// A demo in the queue, as the page hands it to a scan.
#[derive(Debug, Clone, Deserialize)]
pub struct QueuedDemo {
    #[serde(flatten)]
    pub demo: KnownDemo,
    /// The modified time its file had when it was scanned; `None` from a
    /// project saved before that was kept (#441).
    #[serde(default)]
    pub modified_unix_secs: Option<u64>,
    /// An older DoD Studio scanned it: read it again, changed or not.
    #[serde(default)]
    pub outdated: bool,
}

/// What the file at a queued demo's path is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueuedFile {
    /// The one that was scanned: nothing to read again. `end_to_save` is for a
    /// row that has no end yet, or an older project's for a file that ends in
    /// zeros.
    Unchanged { end_to_save: Option<String> },
    /// To be scanned. `past_cache` when it is another file of the same size,
    /// which the analyzer cache may not tell from the one it read.
    Scan { past_cache: bool },
}

impl QueuedDemo {
    /// Looks at the file at `path`, this demo's own, whose key is `key`: its
    /// first 64 KB again only when the key differs, its last 64 KB (or more of
    /// one that ends in zeros) only when the start fits.
    pub fn look_at(&self, path: &Path, key: Option<&str>) -> QueuedFile {
        let saved_end = self.demo.file_tail.as_deref();
        let starts_as_scanned = self.starts_as_scanned(path, key);
        // Read once: to compare with the saved one, and to save in its place.
        let end = saved_end
            .filter(|_| starts_as_scanned)
            .and_then(|_| DemoEnd::of(path));
        let ends_as_scanned = || match saved_end {
            Some(saved) => end.as_ref().is_some_and(|end| end.is(saved)),
            None => self.demo.ends_as(path) == Some(true),
        };
        if !starts_as_scanned || !ends_as_scanned() {
            return QueuedFile::Scan {
                past_cache: self.same_size(key),
            };
        }
        if self.outdated {
            return QueuedFile::Scan { past_cache: false };
        }
        QueuedFile::Unchanged {
            end_to_save: self.end_to_save(path, end),
        }
    }

    /// Whether the file starts as the one scanned did: with its end the same
    /// too, it is still that one. A demo converted in place from protocol 47
    /// (#1553), or put back by Undo, is: its highlights still hold. A whole
    /// demo over a copy cut off before its end isn't, by its end (#2059).
    fn starts_as_scanned(&self, path: &Path, key: Option<&str>) -> bool {
        let scanned = &self.demo.file_key;
        !scanned.is_empty()
            && (key == Some(scanned.as_str()) || is_same_recording(path, scanned) == Some(true))
    }

    /// Whether `key` is of a file as big as the one scanned.
    fn same_size(&self, key: Option<&str>) -> bool {
        let size = |text: &str| FileKey::from_text(text).map(|key| key.size);
        size(&self.demo.file_key).is_some_and(|scanned| key.and_then(size) == Some(scanned))
    }

    /// The end to put on a row that has none, from a project saved before
    /// ends were, or one that says only that the file ends in zeros (`end` is
    /// the file's, read where the row has one). Only when the file still has
    /// the modified time its scan saw: any other may have been damaged since,
    /// and that end would be saved as the right one.
    fn end_to_save(&self, path: &Path, end: Option<DemoEnd>) -> Option<String> {
        if !self.has_the_scanned_time(path) {
            return None;
        }
        let end = match self.demo.file_tail.as_deref() {
            Some(saved) => end.filter(|end| !end.is_surely(saved)),
            None => DemoEnd::of(path),
        };
        end.map(|end| end.text().to_owned())
    }

    /// Whether the file at `path` has the modified time its scan saw.
    fn has_the_scanned_time(&self, path: &Path) -> bool {
        self.modified_unix_secs.is_some() && self.modified_unix_secs == modified_unix_secs(path)
    }

    /// Whether this row's own file, still the one scanned, ends as `end` does.
    /// Asked where the saved end is an older project's for every file that
    /// ends in zeros and so can't say. Reads the file, but never one that is
    /// only in the cloud.
    pub fn own_file_ends_as(&self, end: &DemoEnd) -> bool {
        let path = Path::new(&self.demo.path);
        let may_be = |saved| end.is(saved);
        self.demo.file_tail.as_deref().is_some_and(may_be)
            && self.has_the_scanned_time(path)
            && !CloudCheck::new().is_online_only(path)
            && DemoEnd::of(path).is_some_and(|own| own.is_surely(end.text()))
    }
}

/// `path`'s modified time in whole seconds since 1970, as a row keeps it.
pub fn modified_unix_secs(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let since_1970 = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since_1970.as_secs())
}

/// A file's end, read before the file is parsed.
pub struct EndBeforeParse {
    stamp: Option<ReadStamp>,
    end: Option<DemoEnd>,
}

impl EndBeforeParse {
    pub fn read(path: &Path) -> Self {
        Self {
            stamp: read_stamp(path),
            end: DemoEnd::of(path),
        }
    }

    /// The end for the row of the demo parsed since, or `None` when the file
    /// was written meanwhile: a copy still under way has its size and start
    /// first and its end last, so the end read then isn't the demo's.
    pub fn after_parse(self, path: &Path) -> Option<String> {
        let untouched = self.stamp.is_some() && self.stamp == read_stamp(path);
        self.end
            .filter(|_| untouched)
            .map(|end| end.text().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::utils::demo_hasher::{demo_key_text, fnv1a_hash};
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    const UNCHANGED: QueuedFile = QueuedFile::Unchanged { end_to_save: None };

    /// Writes 100,000 bytes, the last one `last`, modified at `secs`.
    fn write(path: &Path, last: u8, secs: u64) {
        let mut bytes = vec![7u8; 100_000];
        bytes[99_999] = last;
        std::fs::write(path, bytes).unwrap();
        set_modified(path, secs);
    }

    fn set_modified(path: &Path, secs: u64) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(UNIX_EPOCH + Duration::from_secs(secs)))
            .unwrap();
    }

    /// `a.dem` as [`write`] makes it, and its row as a scan now makes it.
    fn scanned(dir: &Scratch) -> (PathBuf, QueuedDemo) {
        let path = dir.path().join("a.dem");
        write(&path, 7, 1000);
        let row = QueuedDemo {
            demo: KnownDemo {
                cut_off: false,
                path: path.to_string_lossy().into_owned(),
                file_key: demo_key_text(&path).unwrap(),
                file_tail: DemoEnd::of(&path).map(|end| end.text().to_owned()),
            },
            modified_unix_secs: Some(1000),
            outdated: false,
        };
        (path, row)
    }

    fn look(row: &QueuedDemo, path: &Path) -> QueuedFile {
        row.look_at(path, demo_key_text(path).as_deref())
    }

    /// A damaged copy keeps the size, the start and, on Windows, the modified
    /// time, all the analyzer cache goes by.
    #[test]
    fn a_damaged_copy_over_a_demo_is_read_past_the_cache() {
        let dir = Scratch::new("known_damaged");
        let (path, row) = scanned(&dir);
        assert_eq!(look(&row, &path), UNCHANGED);
        write(&path, 8, 1000);
        let past_cache = QueuedFile::Scan { past_cache: true };
        assert_eq!(look(&row, &path), past_cache);
        // Also in a row to be read again whatever the file is.
        let outdated = QueuedDemo {
            outdated: true,
            ..row.clone()
        };
        assert_eq!(look(&outdated, &path), past_cache);
        write(&path, 7, 1000);
        let through_cache = QueuedFile::Scan { past_cache: false };
        assert_eq!(look(&outdated, &path), through_cache);
        // Another size, which the cache tells by itself.
        std::fs::write(&path, b"HLDEMO").unwrap();
        assert_eq!(look(&row, &path), through_cache);
    }

    #[test]
    fn an_older_row_gets_its_end_only_from_the_file_it_was_scanned_from() {
        let dir = Scratch::new("known_older");
        let (path, row) = scanned(&dir);
        let end = row.demo.file_tail.clone();
        assert!(end.is_some());
        let older = QueuedDemo {
            demo: KnownDemo {
                file_tail: None,
                ..row.demo
            },
            ..row
        };
        assert_eq!(
            look(&older, &path),
            QueuedFile::Unchanged { end_to_save: end }
        );
        // Replaced since: unchanged by its key, as before, and no end kept.
        write(&path, 8, 2000);
        assert_eq!(look(&older, &path), UNCHANGED);
        // A row that doesn't say when its file was from.
        write(&path, 7, 1000);
        let undated = QueuedDemo {
            modified_unix_secs: None,
            ..older
        };
        assert_eq!(look(&undated, &path), UNCHANGED);
    }

    /// An older project has one text for every file that ends in zeros.
    #[test]
    fn an_end_that_is_only_zeros_is_replaced_by_where_they_begin() {
        let dir = Scratch::new("known_zeros");
        let (path, row) = scanned(&dir);
        let stop_at = |from: usize, secs: u64| {
            let mut bytes = vec![7u8; 300_000];
            bytes[from..].fill(0);
            std::fs::write(&path, bytes).unwrap();
            set_modified(&path, secs);
            DemoEnd::of(&path).map(|end| end.text().to_owned())
        };
        let end_to_save = stop_at(100_000, 1000);
        let older = QueuedDemo {
            demo: KnownDemo {
                file_key: demo_key_text(&path).unwrap(),
                file_tail: Some(format!("{:016x}", fnv1a_hash(&[0; 65_536]))),
                ..row.demo
            },
            ..row
        };
        assert!(end_to_save.is_some());
        let unchanged = QueuedFile::Unchanged { end_to_save };
        assert_eq!(look(&older, &path), unchanged);
        // Replaced since by one that stopped later: the old text still fits.
        stop_at(200_000, 2000);
        assert_eq!(look(&older, &path), UNCHANGED);
    }

    #[test]
    fn an_end_read_while_the_file_was_still_written_is_not_kept() {
        let dir = Scratch::new("known_end_before");
        let (path, row) = scanned(&dir);
        let end = EndBeforeParse::read(&path);
        assert_eq!(end.after_parse(&path), row.demo.file_tail);
        let end = EndBeforeParse::read(&path);
        write(&path, 7, 1001);
        assert_eq!(end.after_parse(&path), None);
        let gone = dir.path().join("gone.dem");
        assert_eq!(EndBeforeParse::read(&gone).after_parse(&gone), None);
    }

    /// What queue_scan.js sends (demo_identity.js's `queuedDemo`); a row from
    /// an older project has less.
    #[test]
    fn a_queued_demo_reads_what_the_page_sends() {
        let row: QueuedDemo = serde_json::from_str(
            r#"{"path":"a.dem","file_key":"1-0","file_tail":"e1","cut_off":true,"modified_unix_secs":5,"outdated":true}"#,
        )
        .unwrap();
        assert_eq!(row.demo.path, "a.dem");
        assert_eq!(row.demo.file_tail.as_deref(), Some("e1"));
        assert!(row.demo.cut_off);
        assert_eq!((row.modified_unix_secs, row.outdated), (Some(5), true));
        let older: QueuedDemo =
            serde_json::from_str(r#"{"path":"a.dem","file_key":"1-0"}"#).unwrap();
        assert_eq!((older.demo.file_tail, older.demo.cut_off), (None, false));
        assert_eq!((older.modified_unix_secs, older.outdated), (None, false));
    }
}
