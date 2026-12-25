//! Gets a report ready to send (#2147): the same contents as a saved report,
//! with the logs' folder paths cut, in one envelope under the relay's size
//! limit. It waits in `%APPDATA%\dod-studio\reports\ready\`, where the user
//! can open what is in it, until they send it or don't. Nothing here sends.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::bundle::{
    BundleProgress, ReportBundle, ReportError, prepared_report_text, write_sent_zip,
};
use super::envelope::{
    self, Attachment, AttachmentKind, EventDetails, MAX_ENVELOPE_BYTES, ReportId, ReportKind,
    ReportPlace,
};
use super::files::{ReportFile, ReportFileKind};
use super::identity::Identity;
use super::mask;
use super::versions::ReportVersions;
use crate::messages::problem_report as msg;

/// The zip that goes with a report, and the name the user finds it under.
pub const ZIP_NAME: &str = "dodstudio-report.zip";

/// Room for the envelope's own lines: the event's JSON and each file's
/// header. Checked again once it is built.
const ENVELOPE_LINES_BYTES: u64 = 64 * 1024;

/// What the user wants to send.
pub struct OutgoingReport<'a> {
    /// What the user wrote, the versions and the file list.
    pub report_text: &'a str,
    pub kind: ReportKind,
    /// `None` for a suggestion.
    pub place: Option<ReportPlace>,
    pub versions: &'a ReportVersions,
    pub files: &'a [ReportFile],
    pub identity: &'a Identity,
}

/// A report that is ready to send, as the dialog shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadyReport {
    pub id: ReportId,
    /// Everything that would be sent.
    pub total_bytes: u64,
    /// The zip with the text and the logs exactly as they would be sent.
    pub zip_path: PathBuf,
    /// The names of the files that go, a log's or the dump's.
    pub files: Vec<String>,
    /// The crash dump that doesn't fit and stays on this PC.
    pub left_out: Option<LeftOutDump>,
}

/// A crash dump too large to send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeftOutDump {
    pub name: String,
    pub size_bytes: u64,
}

/// Why a report could not be got ready.
#[derive(Debug)]
pub enum OutgoingError {
    /// A picked file could not be read or the zip not written.
    Report(ReportError),
    /// The report is over [`MAX_ENVELOPE_BYTES`] even with no crash dump.
    TooLarge { bytes: u64 },
    /// The ready folder could not be made or emptied, or the report not
    /// written to it.
    Folder {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The report `id` is not the one that is ready.
    NotReady { id: ReportId },
}

impl std::fmt::Display for OutgoingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Report(e) => e.fmt(f),
            Self::TooLarge { bytes } => {
                f.write_str(&msg::too_large_to_send(*bytes, MAX_ENVELOPE_BYTES))
            }
            Self::Folder { path, source } => {
                f.write_str(&msg::cant_ready_report(path.display(), source))
            }
            Self::NotReady { id } => f.write_str(&msg::report_not_ready(id.short())),
        }
    }
}

impl std::error::Error for OutgoingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Report(e) => Some(e),
            Self::Folder { source, .. } => Some(source),
            Self::TooLarge { .. } | Self::NotReady { .. } => None,
        }
    }
}

impl From<ReportError> for OutgoingError {
    fn from(e: ReportError) -> Self {
        Self::Report(e)
    }
}

/// The folder the one report that is ready is in.
pub struct ReadyFolder {
    dir: PathBuf,
}

impl ReadyFolder {
    /// `%APPDATA%\dod-studio\reports\ready\`.
    pub fn for_this_pc() -> Self {
        Self::at(super::reports_dir().join("ready"))
    }

    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Removes the report that is ready, if any. Its files are copies this
    /// module made.
    pub fn clear(&self) -> Result<(), OutgoingError> {
        match std::fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(self.failed(e)),
            _ => Ok(()),
        }
    }

    /// The envelope of the report `id`, when it is the one that is ready.
    pub fn envelope(&self, id: &ReportId) -> Result<Vec<u8>, OutgoingError> {
        std::fs::read(self.envelope_path(id)).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => OutgoingError::NotReady { id: id.clone() },
            _ => self.failed(e),
        })
    }

    /// Gets `report` ready, in place of the one that was. A crash dump that
    /// would take it over the size limit is left out, and the report's text
    /// says so. Calls `progress` as the logs are read and compressed.
    pub fn prepare(
        &self,
        report: &OutgoingReport<'_>,
        progress: &mut dyn FnMut(BundleProgress),
    ) -> Result<ReadyReport, OutgoingError> {
        self.clear()?;
        std::fs::create_dir_all(&self.dir).map_err(|e| self.failed(e))?;
        let result = self.build(report, progress);
        if result.is_err() {
            // What is left of a failed one is no use and holds the logs.
            let _ = self.clear();
        }
        result
    }

    fn build(
        &self,
        report: &OutgoingReport<'_>,
        progress: &mut dyn FnMut(BundleProgress),
    ) -> Result<ReadyReport, OutgoingError> {
        let (dumps, logs): (Vec<_>, Vec<_>) = report
            .files
            .iter()
            .cloned()
            .partition(|f| f.kind == ReportFileKind::CrashDump);
        // Only the newest dump is ever offered.
        let dump = dumps.first();
        let zip = self.zip(report, report.report_text, &logs, progress)?;
        let fits = |d: &ReportFile| {
            zip.len() as u64 + d.size_bytes + ENVELOPE_LINES_BYTES <= MAX_ENVELOPE_BYTES
        };
        match dump {
            Some(d) if !fits(d) => {
                let text = msg::with_dump_left_out(report.report_text, &d.name, d.size_bytes);
                let zip = self.zip(report, &text, &logs, progress)?;
                let left_out = LeftOutDump {
                    name: d.name.clone(),
                    size_bytes: d.size_bytes,
                };
                self.finish(report, &text, zip, &logs, None, Some(left_out))
            }
            _ => self.finish(report, report.report_text, zip, &logs, dump, None),
        }
    }

    /// Writes the zip with `text` and `logs` and returns its bytes.
    fn zip(
        &self,
        report: &OutgoingReport<'_>,
        text: &str,
        logs: &[ReportFile],
        progress: &mut dyn FnMut(BundleProgress),
    ) -> Result<Vec<u8>, OutgoingError> {
        let bundle = ReportBundle {
            report_text: text,
            files: logs,
            identity: report.identity,
        };
        write_sent_zip(&bundle, &self.zip_path(), progress)?;
        std::fs::read(self.zip_path()).map_err(|e| self.failed(e))
    }

    /// Writes the envelope and says what is in it.
    fn finish(
        &self,
        report: &OutgoingReport<'_>,
        text: &str,
        zip: Vec<u8>,
        logs: &[ReportFile],
        dump: Option<&ReportFile>,
        left_out: Option<LeftOutDump>,
    ) -> Result<ReadyReport, OutgoingError> {
        let mut attachments = vec![Attachment {
            name: ZIP_NAME.to_string(),
            bytes: zip,
            kind: AttachmentKind::File,
        }];
        if let Some(dump) = dump {
            attachments.push(masked_dump(dump, report.identity)?);
        }
        let id = ReportId::random();
        let details = EventDetails {
            text: &prepared_report_text(text, report.identity),
            kind: report.kind,
            place: report.place,
            versions: report.versions,
        };
        let envelope = envelope::build(&id, &details, &attachments, chrono::Utc::now());
        let total_bytes = envelope.len() as u64;
        if total_bytes > MAX_ENVELOPE_BYTES {
            return Err(OutgoingError::TooLarge { bytes: total_bytes });
        }
        std::fs::write(self.envelope_path(&id), &envelope).map_err(|e| self.failed(e))?;
        Ok(ReadyReport {
            id,
            total_bytes,
            zip_path: self.zip_path(),
            files: logs.iter().chain(dump).map(|f| f.name.clone()).collect(),
            left_out,
        })
    }

    fn zip_path(&self) -> PathBuf {
        self.dir.join(ZIP_NAME)
    }

    fn envelope_path(&self, id: &ReportId) -> PathBuf {
        self.dir.join(id.as_str()).with_extension("envelope")
    }

    fn failed(&self, source: std::io::Error) -> OutgoingError {
        OutgoingError::Folder {
            path: self.dir.clone(),
            source,
        }
    }
}

/// The crash dump with the account, the PC name and the Steam sign-ins
/// masked, as in a saved report.
fn masked_dump(dump: &ReportFile, identity: &Identity) -> Result<Attachment, OutgoingError> {
    let mut bytes = read_dump(&dump.path)?;
    mask::mask_bytes(&mut bytes, identity);
    Ok(Attachment {
        name: dump.name.clone(),
        bytes,
        kind: AttachmentKind::Minidump,
    })
}

fn read_dump(path: &Path) -> Result<Vec<u8>, ReportError> {
    std::fs::read(path).map_err(|source| ReportError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use std::io::Read;

    const PROFILE: &str = r"D:\Users\Name";

    fn file(dir: &Path, name: &str, kind: ReportFileKind, bytes: &[u8]) -> ReportFile {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        ReportFile {
            path,
            name: name.to_string(),
            kind,
            size_bytes: bytes.len() as u64,
            kept_bytes: None,
            modified_unix_secs: 1_798_189_200,
        }
    }

    fn versions() -> ReportVersions {
        ReportVersions {
            studio: "0.2.1".into(),
            channel: "stable".into(),
            engine: "25th Anniversary".into(),
            hlae: "2.194.0".into(),
            windows: "Windows 11".into(),
        }
    }

    fn prepare(ready: &ReadyFolder, files: &[ReportFile]) -> Result<ReadyReport, OutgoingError> {
        ready.prepare(
            &OutgoingReport {
                report_text: r"It froze in D:\Users\Name\Videos",
                kind: ReportKind::Problem,
                place: Some(ReportPlace::Game),
                versions: &versions(),
                files,
                identity: &Identity::from_profile(PROFILE),
            },
            &mut |_| {},
        )
    }

    fn in_zip(zip: &Path, name: &str) -> String {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
        let mut text = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    fn holds(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    /// Bytes that don't compress, so a zip of them stays as large.
    fn noise(len: usize) -> Vec<u8> {
        let mut state = 1u64;
        std::iter::repeat_with(|| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            // Printable, so a log's text stays as long as it is.
            33 + ((state >> 33) % 94) as u8
        })
        .take(len)
        .collect()
    }

    #[test]
    fn what_the_user_can_open_is_what_is_sent() {
        let dir = Scratch::new("outgoing_same");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let files = [
            file(
                dir.path(),
                "activity_20261225.md",
                ReportFileKind::ActivityLog,
                br"* Saved D:\Users\Name\Jane clips\a.mp4",
            ),
            file(
                dir.path(),
                "crash_1.dmp",
                ReportFileKind::CrashDump,
                b"MDMP\x00D:\\Users\\Name\\hl.exe\x00",
            ),
        ];
        let report = prepare(&ready, &files).unwrap();
        assert_eq!(report.files, ["activity_20261225.md", "crash_1.dmp"]);
        assert_eq!(report.left_out, None);
        assert_eq!(
            in_zip(&report.zip_path, "logs/activity_20261225.md"),
            "* Saved a.mp4"
        );
        let envelope = ready.envelope(&report.id).unwrap();
        assert_eq!(envelope.len() as u64, report.total_bytes);
        assert!(holds(&envelope, &std::fs::read(&report.zip_path).unwrap()));
        assert!(holds(&envelope, b"MDMP\x00D:\\Users\\xxxx\\hl.exe\x00"));
        assert!(holds(&envelope, br"It froze in %USERPROFILE%\\Videos"));
        assert!(!holds(&envelope, b"Name"));
    }

    #[test]
    fn a_dump_that_does_not_fit_stays_and_the_report_says_so() {
        let dir = Scratch::new("outgoing_big_dump");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let big = vec![b'd'; MAX_ENVELOPE_BYTES as usize];
        let files = [file(
            dir.path(),
            "hl.exe.1.dmp",
            ReportFileKind::CrashDump,
            &big,
        )];
        let report = prepare(&ready, &files).unwrap();
        assert!(report.files.is_empty());
        assert_eq!(
            report.left_out,
            Some(LeftOutDump {
                name: "hl.exe.1.dmp".into(),
                size_bytes: MAX_ENVELOPE_BYTES,
            })
        );
        assert!(report.total_bytes < 10_000);
        let text = in_zip(&report.zip_path, "report.txt");
        assert!(text.contains("hl.exe.1.dmp"), "{text}");
    }

    #[test]
    fn a_dump_that_just_fits_goes() {
        let dir = Scratch::new("outgoing_fits");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let size = (MAX_ENVELOPE_BYTES - ENVELOPE_LINES_BYTES - 2_000) as usize;
        let files = [file(
            dir.path(),
            "crash_1.dmp",
            ReportFileKind::CrashDump,
            &vec![b'd'; size],
        )];
        let report = prepare(&ready, &files).unwrap();
        assert_eq!(report.files, ["crash_1.dmp"]);
        assert!(report.total_bytes <= MAX_ENVELOPE_BYTES);
    }

    #[test]
    fn logs_over_the_limit_are_an_error_and_leave_nothing_ready() {
        let dir = Scratch::new("outgoing_too_large");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let files = [file(
            dir.path(),
            "activity_20261225.md",
            ReportFileKind::ActivityLog,
            &noise(14 * 1024 * 1024),
        )];
        assert!(matches!(
            prepare(&ready, &files),
            Err(OutgoingError::TooLarge { .. })
        ));
        assert!(!dir.path().join("ready").exists());
    }

    #[test]
    fn only_the_last_report_got_ready_can_be_sent() {
        let dir = Scratch::new("outgoing_last");
        let ready = ReadyFolder::at(dir.path().join("ready"));
        let first = prepare(&ready, &[]).unwrap();
        let second = prepare(&ready, &[]).unwrap();
        assert!(matches!(
            ready.envelope(&first.id),
            Err(OutgoingError::NotReady { .. })
        ));
        assert!(ready.envelope(&second.id).is_ok());
        ready.clear().unwrap();
        ready.clear().unwrap();
        assert!(matches!(
            ready.envelope(&second.id),
            Err(OutgoingError::NotReady { .. })
        ));
    }
}
