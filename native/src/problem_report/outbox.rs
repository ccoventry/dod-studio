//! Reports the user pressed Send on that haven't arrived yet, each one file
//! in `%APPDATA%\dod-studio\reports\outbox\` (#2147). A report goes in right
//! before Studio first tries to send it and out once the relay says it has
//! it, so a lost connection, a closed Studio or a crash in between loses
//! nothing. What is in the file is exactly what is sent. When one goes out is
//! [`super::delivery`]'s to say.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::envelope::{ReportId, summary};
use crate::messages::problem_report as msg;

/// How long a report waits before it is dropped unsent, as for an unanswered
/// crash (`crash_notices::KEEP_DAYS`).
pub const KEEP_DAYS: i64 = 14;

/// Sentry takes no event older than this, so a report this old is not tried.
const MAX_SENTRY_DAYS: i64 = 30;
const SECS_PER_DAY: i64 = 24 * 60 * 60;

const EXTENSION: &str = "envelope";

/// Held open and locked while a report is sent ([`Outbox::take_turn`]).
const TURN_FILE_NAME: &str = "sending.lock";

/// How often a file that can't be removed is tried again, and how long after:
/// a virus scanner or a search index can hold a new file for a moment.
const REMOVE_RETRIES: u32 = 5;
const REMOVE_RETRY_AFTER: std::time::Duration = std::time::Duration::from_millis(100);

/// The most characters of a report's first line the list shows.
const MAX_TITLE_CHARS: usize = 80;

/// Why a waiting report could not be written, read or removed.
#[derive(Debug)]
pub enum OutboxError {
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    Remove {
        path: PathBuf,
        source: std::io::Error,
    },
    /// A report is being sent, which may be this one.
    Sending,
}

impl std::fmt::Display for OutboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Self::Write { path, source } => msg::cant_keep_report(path.display(), source),
            Self::Read { path, source } => msg::cant_read_waiting(path.display(), source),
            Self::Sending => msg::WAITING_ARE_BEING_SENT.to_string(),
            Self::Remove { path, source } => msg::cant_remove_waiting(path.display(), source),
        })
    }
}

impl std::error::Error for OutboxError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Write { source, .. }
            | Self::Read { source, .. }
            | Self::Remove { source, .. } => Some(source),
            Self::Sending => None,
        }
    }
}

/// A report waiting to be sent, as the dialog lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingReport {
    pub id: ReportId,
    /// The first line of what the user wrote, cut when it is long. The user's
    /// own words: they never go in the activity log.
    pub title: String,
    pub written_unix_secs: i64,
}

/// The folder the waiting reports are in.
pub struct Outbox {
    dir: PathBuf,
}

impl Outbox {
    /// `outbox\` in this PC's reports folder. A local build
    /// (`is_local_build`) has its own ([`super::sending_dir`]).
    pub fn for_this_pc(is_local_build: bool) -> Self {
        Self::at(super::sending_dir(is_local_build).join("outbox"))
    }

    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub(super) fn path(&self, id: &ReportId) -> PathBuf {
        self.dir.join(id.as_str()).with_extension(EXTENSION)
    }

    /// Keeps `envelope` as the report `id`. Written under a temporary name
    /// first and flushed to the disk, so a half-written report is never sent
    /// and a power cut doesn't leave an empty one.
    pub fn keep(&self, id: &ReportId, envelope: &[u8]) -> Result<(), OutboxError> {
        let path = self.path(id);
        let partial = path.with_extension("part");
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| write_to_disk(&partial, envelope))
            .and_then(|()| std::fs::rename(&partial, &path))
            .map_err(|source| {
                // Our own temporary file: removing it is cleanup.
                let _ = std::fs::remove_file(&partial);
                OutboxError::Write { path, source }
            })
    }

    /// The envelope of the report `id`, or `None` when it isn't waiting.
    pub fn read(&self, id: &ReportId) -> Result<Option<Vec<u8>>, OutboxError> {
        let path = self.path(id);
        match std::fs::read(&path) {
            Ok(envelope) => Ok(Some(envelope)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(OutboxError::Read { path, source }),
        }
    }

    /// Waits until no other report is being sent, by this Studio or another
    /// one that is open, and keeps the turn until the result is dropped. The
    /// system gives it back if Studio ends first.
    pub fn take_turn(&self) -> Result<std::fs::File, OutboxError> {
        let file = self.open_turn_file()?;
        file.lock().map_err(|source| self.turn_error(source))?;
        Ok(file)
    }

    /// Removes the report `id` because the user doesn't want it sent, unless
    /// a report is being sent: it may be this one, on its way already.
    pub fn delete(&self, id: &ReportId) -> Result<(), OutboxError> {
        let turn = self.open_turn_file()?;
        match turn.try_lock() {
            Ok(()) => self.remove(id),
            Err(std::fs::TryLockError::WouldBlock) => Err(OutboxError::Sending),
            Err(std::fs::TryLockError::Error(source)) => Err(self.turn_error(source)),
        }
    }

    fn turn_error(&self, source: std::io::Error) -> OutboxError {
        OutboxError::Write {
            path: self.dir.join(TURN_FILE_NAME),
            source,
        }
    }

    fn open_turn_file(&self) -> Result<std::fs::File, OutboxError> {
        let path = self.dir.join(TURN_FILE_NAME);
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(&path)
            })
            .map_err(|source| self.turn_error(source))
    }

    /// Takes the report `id` out. One that is already gone is fine.
    pub fn remove(&self, id: &ReportId) -> Result<(), OutboxError> {
        remove_if_there(&self.path(id)).map_err(|source| OutboxError::Remove {
            path: self.path(id),
            source,
        })
    }

    /// The reports waiting, oldest first. A file that isn't a report is left
    /// out.
    pub fn waiting(&self) -> Vec<WaitingReport> {
        let mut found: Vec<WaitingReport> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| waiting_report(&entry.path()))
            .collect();
        found.sort_by(|a, b| {
            (a.written_unix_secs, a.id.as_str()).cmp(&(b.written_unix_secs, b.id.as_str()))
        });
        found
    }

    /// Removes the reports written more than [`KEEP_DAYS`] days before
    /// `now_unix_secs` that are among `tried` or too old to be tried, and
    /// returns them, so the caller can say so, with any that could not be
    /// removed. A file that is no whole report (a crash
    /// while it was written) goes when it is that old too: it can hold logs,
    /// and nothing else would ever remove it.
    pub fn drop_old(
        &self,
        now_unix_secs: i64,
        tried: &[ReportId],
    ) -> (Vec<WaitingReport>, Vec<OutboxError>) {
        let oldest = now_unix_secs - KEEP_DAYS * SECS_PER_DAY;
        let waiting = self.waiting();
        let mut problems = self.remove_old_leftovers(&waiting, oldest);
        let mut dropped = Vec::new();
        for report in waiting {
            let had_its_try =
                tried.contains(&report.id) || is_too_old_to_send(&report, now_unix_secs);
            if report.written_unix_secs >= oldest || !had_its_try {
                continue;
            }
            match self.remove(&report.id) {
                Ok(()) => dropped.push(report),
                Err(e) => problems.push(e),
            }
        }
        (dropped, problems)
    }

    /// Removes the files last written before `oldest` that are none of
    /// `waiting`, and returns what could not be removed.
    fn remove_old_leftovers(&self, waiting: &[WaitingReport], oldest: i64) -> Vec<OutboxError> {
        let reports: Vec<PathBuf> = waiting.iter().map(|r| self.path(&r.id)).collect();
        std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| !reports.contains(path) && !path.ends_with(TURN_FILE_NAME))
            .filter(|path| super::modified_unix_secs(path).is_some_and(|at| at < oldest))
            .filter_map(|path| {
                let source = remove_if_there(&path).err()?;
                Some(OutboxError::Remove { path, source })
            })
            .collect()
    }
}

/// Whether Sentry would no longer take `report`.
pub fn is_too_old_to_send(report: &WaitingReport, now_unix_secs: i64) -> bool {
    report.written_unix_secs < now_unix_secs - MAX_SENTRY_DAYS * SECS_PER_DAY
}

fn write_to_disk(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn remove_if_there(path: &Path) -> std::io::Result<()> {
    let mut tries_left = REMOVE_RETRIES;
    loop {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if tries_left > 0 => {
                tries_left -= 1;
                std::thread::sleep(REMOVE_RETRY_AFTER);
            }
            result => return result,
        }
    }
}

/// A report's first line as the list shows it: someone can write a whole
/// report as one line.
fn shortened(title: &str) -> String {
    if title.chars().count() <= MAX_TITLE_CHARS {
        return title.to_string();
    }
    let start: String = title.chars().take(MAX_TITLE_CHARS - 1).collect();
    format!("{}…", start.trim_end())
}

fn waiting_report(path: &Path) -> Option<WaitingReport> {
    if path.extension()? != EXTENSION {
        return None;
    }
    let id = ReportId::parse(path.file_stem()?.to_str()?)?;
    let summary = summary(&std::fs::read(path).ok()?)?;
    Some(WaitingReport {
        id,
        title: shortened(&summary.title),
        written_unix_secs: summary.written_unix_secs,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::test_support::Scratch;

    pub(in super::super) const DAY: i64 = SECS_PER_DAY;

    /// The lines of an envelope the outbox reads.
    pub(in super::super) fn envelope(title: &str, at: i64) -> Vec<u8> {
        format!(
            "{{}}\n{{}}\n{}\n",
            serde_json::json!({ "message": { "formatted": title }, "timestamp": at })
        )
        .into_bytes()
    }

    pub(in super::super) fn titles(reports: &[WaitingReport]) -> Vec<&str> {
        reports.iter().map(|r| r.title.as_str()).collect()
    }

    #[test]
    fn a_kept_report_waits_until_it_is_removed() {
        let dir = Scratch::new("outbox_keep");
        let outbox = Outbox::at(dir.path().join("reports").join("outbox"));
        assert!(outbox.waiting().is_empty());
        let (first, second) = (ReportId::random(), ReportId::random());
        outbox.keep(&second, &envelope("second", 20)).unwrap();
        outbox.keep(&first, &envelope("first", 10)).unwrap();
        assert_eq!(titles(&outbox.waiting()), ["first", "second"]);
        assert_eq!(outbox.read(&first).unwrap(), Some(envelope("first", 10)));
        outbox.remove(&first).unwrap();
        outbox.remove(&first).unwrap();
        assert_eq!(titles(&outbox.waiting()), ["second"]);
        assert_eq!(outbox.read(&first).unwrap(), None);
    }

    #[test]
    fn files_that_are_no_report_are_left_out() {
        let dir = Scratch::new("outbox_other_files");
        let outbox = Outbox::at(dir.path().to_path_buf());
        let id = ReportId::random();
        for name in [
            "notes.txt".to_string(),
            "x.envelope".to_string(),
            format!("{}.part", id.as_str()),
        ] {
            std::fs::write(dir.path().join(name), envelope("no", 1)).unwrap();
        }
        outbox.keep(&ReportId::random(), b"broken").unwrap();
        assert!(outbox.waiting().is_empty());
    }

    #[test]
    fn a_report_is_dropped_only_after_14_days() {
        let dir = Scratch::new("outbox_old");
        let outbox = Outbox::at(dir.path().to_path_buf());
        let now = 100 * SECS_PER_DAY;
        let limit = now - KEEP_DAYS * SECS_PER_DAY;
        let id = ReportId::random();
        outbox.keep(&id, &envelope("old", limit - 1)).unwrap();
        assert!(outbox.drop_old(now, &[]).0.is_empty());
        outbox
            .keep(&ReportId::random(), &envelope("kept", limit))
            .unwrap();
        let (dropped, problems) = outbox.drop_old(now, &[id]);
        assert_eq!(titles(&dropped), ["old"]);
        assert!(problems.is_empty());
        assert_eq!(titles(&outbox.waiting()), ["kept"]);
    }

    #[test]
    fn a_leftover_that_is_no_report_goes_once_it_is_old() {
        let dir = Scratch::new("outbox_leftovers");
        let outbox = Outbox::at(dir.path().to_path_buf());
        let _turn = outbox.take_turn().unwrap();
        let now = 1_798_189_200;
        let file = |name: &str, age_days: i64| {
            let path = dir.path().join(name);
            std::fs::write(&path, "half a repo").unwrap();
            let at = filetime::FileTime::from_unix_time(now - age_days * SECS_PER_DAY, 0);
            filetime::set_file_mtime(&path, at).unwrap();
            path
        };
        let old = [file("a.part", 15), file("b.envelope", 15)];
        let new = file("c.part", 1);
        assert!(outbox.drop_old(now, &[]).1.is_empty());
        assert!(old.iter().all(|path| !path.exists()));
        assert!(new.exists());
        assert!(dir.path().join(TURN_FILE_NAME).exists());
    }

    #[test]
    fn a_report_is_not_deleted_while_one_is_being_sent() {
        let dir = Scratch::new("outbox_delete");
        let outbox = Outbox::at(dir.path().to_path_buf());
        let id = ReportId::random();
        outbox.keep(&id, &envelope("a", 1)).unwrap();
        let turn = outbox.take_turn().unwrap();
        assert!(matches!(outbox.delete(&id), Err(OutboxError::Sending)));
        assert_eq!(titles(&outbox.waiting()), ["a"]);
        drop(turn);
        outbox.delete(&id).unwrap();
        assert!(outbox.waiting().is_empty());
    }

    #[test]
    fn a_long_first_line_is_cut_in_the_list() {
        let dir = Scratch::new("outbox_title");
        let outbox = Outbox::at(dir.path().to_path_buf());
        outbox
            .keep(&ReportId::random(), &envelope(&"é".repeat(500), 1))
            .unwrap();
        let title = &outbox.waiting()[0].title;
        assert_eq!(title.chars().count(), MAX_TITLE_CHARS);
        assert!(title.ends_with('…'));
    }

    #[test]
    fn a_local_builds_reports_are_kept_apart_from_the_installed_studios() {
        assert_ne!(
            Outbox::for_this_pc(true).dir,
            Outbox::for_this_pc(false).dir
        );
    }
}
