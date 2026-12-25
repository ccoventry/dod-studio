//! Reports the user pressed Send on that haven't arrived yet, each one file
//! in `%APPDATA%\dod-studio\reports\outbox\` (#2147). A report goes in right
//! before Studio first tries to send it and out once the relay says it has
//! it, so a lost connection, a closed Studio or a crash in between loses
//! nothing. What is in the file is exactly what is sent.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::envelope::{ReportId, summary};
use crate::messages::problem_report as msg;

/// How long a report waits before it is dropped unsent, as for an unanswered
/// crash (`crash_notices::KEEP_DAYS`). Sentry refuses an event over 30 days
/// old.
pub const KEEP_DAYS: i64 = 14;
const SECS_PER_DAY: i64 = 24 * 60 * 60;

const EXTENSION: &str = "envelope";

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
}

impl std::fmt::Display for OutboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Self::Write { path, source } => msg::cant_keep_report(path.display(), source),
            Self::Read { path, source } => msg::cant_read_waiting(path.display(), source),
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
        }
    }
}

/// A report waiting to be sent, as the dialog lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingReport {
    pub id: ReportId,
    /// The first line of what the user wrote.
    pub title: String,
    pub written_unix_secs: i64,
}

/// The folder the waiting reports are in.
pub struct Outbox {
    dir: PathBuf,
}

impl Outbox {
    /// `%APPDATA%\dod-studio\reports\outbox\`.
    pub fn for_this_pc() -> Self {
        Self::at(super::reports_dir().join("outbox"))
    }

    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path(&self, id: &ReportId) -> PathBuf {
        self.dir.join(id.as_str()).with_extension(EXTENSION)
    }

    /// Keeps `envelope` as the report `id`. Written under a temporary name
    /// first, so a half-written report is never sent.
    pub fn keep(&self, id: &ReportId, envelope: &[u8]) -> Result<(), OutboxError> {
        let path = self.path(id);
        let partial = path.with_extension("part");
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| std::fs::write(&partial, envelope))
            .and_then(|()| std::fs::rename(&partial, &path))
            .map_err(|source| {
                // Our own temporary file: removing it is cleanup.
                let _ = std::fs::remove_file(&partial);
                OutboxError::Write { path, source }
            })
    }

    /// Whether the report `id` is waiting.
    pub fn holds(&self, id: &ReportId) -> bool {
        self.path(id).is_file()
    }

    /// The envelope of the report `id`.
    pub fn read(&self, id: &ReportId) -> Result<Vec<u8>, OutboxError> {
        let path = self.path(id);
        std::fs::read(&path).map_err(|source| OutboxError::Read { path, source })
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
    /// `now_unix_secs` and returns them, so the caller can say so.
    pub fn drop_old(&self, now_unix_secs: i64) -> Result<Vec<WaitingReport>, OutboxError> {
        let oldest = now_unix_secs - KEEP_DAYS * SECS_PER_DAY;
        let old: Vec<WaitingReport> = self
            .waiting()
            .into_iter()
            .filter(|r| r.written_unix_secs < oldest)
            .collect();
        for report in &old {
            self.remove(&report.id)?;
        }
        Ok(old)
    }

    /// [`Self::drop_old`] by this PC's clock.
    pub fn drop_old_now(&self) -> Result<Vec<WaitingReport>, OutboxError> {
        self.drop_old(chrono::Utc::now().timestamp())
    }
}

fn remove_if_there(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn waiting_report(path: &Path) -> Option<WaitingReport> {
    if path.extension()? != EXTENSION {
        return None;
    }
    let id = ReportId::parse(path.file_stem()?.to_str()?)?;
    let summary = summary(&std::fs::read(path).ok()?)?;
    Some(WaitingReport {
        id,
        title: summary.title,
        written_unix_secs: summary.written_unix_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn envelope(title: &str, at: i64) -> Vec<u8> {
        format!(
            "{{}}\n{{}}\n{}\n",
            serde_json::json!({ "message": { "formatted": title }, "timestamp": at })
        )
        .into_bytes()
    }

    fn titles(reports: &[WaitingReport]) -> Vec<&str> {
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
        assert_eq!(outbox.read(&first).unwrap(), envelope("first", 10));
        assert!(outbox.holds(&first));
        outbox.remove(&first).unwrap();
        assert!(!outbox.holds(&first));
        outbox.remove(&first).unwrap();
        assert_eq!(titles(&outbox.waiting()), ["second"]);
        assert!(matches!(outbox.read(&first), Err(OutboxError::Read { .. })));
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
        outbox
            .keep(&ReportId::random(), &envelope("old", limit - 1))
            .unwrap();
        outbox
            .keep(&ReportId::random(), &envelope("kept", limit))
            .unwrap();
        assert_eq!(titles(&outbox.drop_old(now).unwrap()), ["old"]);
        assert_eq!(titles(&outbox.waiting()), ["kept"]);
    }
}
