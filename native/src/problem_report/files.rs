//! Which files a problem report can attach (#934): the last two days of
//! Studio's activity log and the hook DLL's log, and the newest crash dump.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::Serialize;

/// How many calendar days of logs a report offers: today's and yesterday's.
pub const LOG_DAYS: i64 = 2;

/// A text log longer than this goes in as its last this-many bytes, at a line
/// start, with a note saying so. A day of the hook's debug logging has reached
/// 102 MB; an ordinary day is 2-14 MB, and the end is where a problem is.
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

const ACTIVITY_PREFIX: &str = "activity_";
const ACTIVITY_SUFFIX: &str = ".md";
const HOOK_PREFIX: &str = "dodstudio_goldsrc_hooks_";
const HOOK_SUFFIX: &str = ".log";
const DUMP_SUFFIX: &str = ".dmp";
/// The hook's own freeze dumps (`hang_<date>_<time>_<pid>.dmp`, hang.rs).
const HANG_DUMP_PREFIX: &str = "hang_";

/// What a file in a report is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportFileKind {
    /// Studio's `activity_<date>.md`.
    ActivityLog,
    /// The hook DLL's `dodstudio_goldsrc_hooks_<date>.log` (the game).
    HookLog,
    /// A minidump of the game or of Studio.
    CrashDump,
}

impl ReportFileKind {
    /// The folder the file goes in inside the zip.
    pub fn zip_folder(self) -> &'static str {
        match self {
            Self::ActivityLog | Self::HookLog => "logs",
            Self::CrashDump => "crash dump",
        }
    }
}

/// A file a report can attach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportFile {
    pub path: PathBuf,
    /// The file name, as it goes in the zip.
    pub name: String,
    pub kind: ReportFileKind,
    pub size_bytes: u64,
    /// For a log longer than [`MAX_LOG_BYTES`]: how much of its end goes in.
    pub kept_bytes: Option<u64>,
    pub modified_unix_secs: u64,
}

/// Where the files a report offers are looked for.
#[derive(Debug, Clone)]
pub struct ReportSources {
    /// `%APPDATA%\dod-studio\logs`, both logs' folder.
    pub logs_dir: PathBuf,
    /// Folders a crash dump may be in: Windows' `%LOCALAPPDATA%\CrashDumps`
    /// and the hook's `logs\dumps`.
    pub dump_dirs: Vec<PathBuf>,
    /// The programs whose Windows crash dumps count (`hl.exe`, Studio's
    /// exe), lower case. Windows names a dump `<program>.<pid>.dmp`.
    pub dump_programs: Vec<String>,
}

/// The programs whose Windows crash dumps a report offers besides Studio's
/// own running exe: the game and the installed Studio.
const DUMP_PROGRAMS: [&str; 2] = ["hl.exe", "dod-studio.exe"];

impl ReportSources {
    /// This PC's folders: the logs folder, Windows' `CrashDumps` and the
    /// hook's `logs\dumps`; the game's and Studio's dumps, `studio_exe`
    /// (the running exe's file name) included, since a local build is named
    /// differently from the installed one.
    pub fn for_this_pc(studio_exe: Option<&str>) -> Self {
        let logs_dir = crate::activity_log_dir();
        let mut dump_dirs = Vec::new();
        if let Some(local) = dirs::data_local_dir() {
            dump_dirs.push(local.join("CrashDumps"));
        }
        dump_dirs.push(logs_dir.join("dumps"));
        let mut dump_programs: Vec<String> = DUMP_PROGRAMS.iter().map(|p| p.to_string()).collect();
        if let Some(exe) = studio_exe.map(str::to_ascii_lowercase)
            && !dump_programs.contains(&exe)
        {
            dump_programs.push(exe);
        }
        Self {
            logs_dir,
            dump_dirs,
            dump_programs,
        }
    }
}

/// The `YYYYMMDD` in a dated log's name, when it is a log of `kind`.
fn log_date(name: &str) -> Option<(ReportFileKind, NaiveDate)> {
    let (kind, middle) = if let Some(rest) = name.strip_prefix(ACTIVITY_PREFIX) {
        (
            ReportFileKind::ActivityLog,
            rest.strip_suffix(ACTIVITY_SUFFIX)?,
        )
    } else {
        let rest = name.strip_prefix(HOOK_PREFIX)?;
        (ReportFileKind::HookLog, rest.strip_suffix(HOOK_SUFFIX)?)
    };
    NaiveDate::parse_from_str(middle, "%Y%m%d")
        .ok()
        .map(|d| (kind, d))
}

/// Whether `name` is a crash dump of one of `programs`, or a hook freeze dump.
fn is_dump_of(name: &str, programs: &[String]) -> bool {
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(DUMP_SUFFIX) {
        return false;
    }
    lower.starts_with(HANG_DUMP_PREFIX)
        || programs.iter().any(|p| lower.starts_with(&format!("{p}.")))
}

fn report_file(path: PathBuf, kind: ReportFileKind) -> Option<ReportFile> {
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().to_string();
    let size_bytes = meta.len();
    let kept_bytes =
        (kind != ReportFileKind::CrashDump && size_bytes > MAX_LOG_BYTES).then_some(MAX_LOG_BYTES);
    let modified_unix_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some(ReportFile {
        path,
        name,
        kind,
        size_bytes,
        kept_bytes,
        modified_unix_secs,
    })
}

fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}

/// The logs dated `today` or the day before ([`LOG_DAYS`]), activity logs
/// first, each kind newest first.
fn recent_logs(logs_dir: &Path, today: NaiveDate) -> Vec<ReportFile> {
    let oldest = today - chrono::Duration::days(LOG_DAYS - 1);
    let mut logs: Vec<(ReportFileKind, NaiveDate, ReportFile)> = entries(logs_dir)
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_string();
            let (kind, date) = log_date(&name)?;
            if date < oldest || date > today {
                return None;
            }
            Some((kind, date, report_file(path, kind)?))
        })
        .collect();
    logs.sort_by(|a, b| {
        let rank = |k: ReportFileKind| k != ReportFileKind::ActivityLog;
        rank(a.0).cmp(&rank(b.0)).then(b.1.cmp(&a.1))
    });
    logs.into_iter().map(|(_, _, f)| f).collect()
}

/// The newest crash dump in `sources`' dump folders, by modified time.
fn newest_dump(sources: &ReportSources) -> Option<ReportFile> {
    sources
        .dump_dirs
        .iter()
        .flat_map(|dir| entries(dir))
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| is_dump_of(n, &sources.dump_programs))
        })
        .filter_map(|path| report_file(path, ReportFileKind::CrashDump))
        .max_by_key(|f| f.modified_unix_secs)
}

/// Every file a report on `today` can attach: the last [`LOG_DAYS`] days'
/// logs and the newest crash dump. Reads folder listings and file sizes
/// only; a folder that is missing adds nothing.
pub fn list_report_files(sources: &ReportSources, today: NaiveDate) -> Vec<ReportFile> {
    let mut files = recent_logs(&sources.logs_dir, today);
    files.extend(newest_dump(sources));
    files
}

/// [`list_report_files`] for today, by this PC's clock.
pub fn list_report_files_today(sources: &ReportSources) -> Vec<ReportFile> {
    list_report_files(sources, chrono::Local::now().date_naive())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn names(files: &[ReportFile]) -> Vec<&str> {
        files.iter().map(|f| f.name.as_str()).collect()
    }

    fn sources(logs: &Path, dumps: &Path) -> ReportSources {
        ReportSources {
            logs_dir: logs.to_path_buf(),
            dump_dirs: vec![dumps.to_path_buf()],
            dump_programs: vec!["hl.exe".into(), "dod-studio.exe".into()],
        }
    }

    #[test]
    fn only_todays_and_yesterdays_logs_are_offered() {
        let dir = Scratch::new("report_files_days");
        for name in [
            "activity_20261128.md",
            "activity_20261129.md",
            "activity_20261130.md",
            "dodstudio_goldsrc_hooks_20261128.log",
            "dodstudio_goldsrc_hooks_20261130.log",
            "activity_notadate.md",
            "settings.json",
        ] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        let files = list_report_files(
            &sources(dir.path(), &dir.path().join("none")),
            day(2026, 11, 30),
        );
        assert_eq!(
            names(&files),
            [
                "activity_20261130.md",
                "activity_20261129.md",
                "dodstudio_goldsrc_hooks_20261130.log"
            ]
        );
    }

    #[test]
    fn a_log_over_the_cap_says_how_much_of_it_goes_in() {
        let dir = Scratch::new("report_files_cap");
        let big = dir.path().join("dodstudio_goldsrc_hooks_20261130.log");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_LOG_BYTES + 1)
            .unwrap();
        std::fs::write(dir.path().join("activity_20261130.md"), "small").unwrap();
        let files = list_report_files(
            &sources(dir.path(), &dir.path().join("none")),
            day(2026, 11, 30),
        );
        assert_eq!(files[0].kept_bytes, None);
        assert_eq!(files[1].kept_bytes, Some(MAX_LOG_BYTES));
    }

    #[test]
    fn only_the_newest_dump_of_the_game_or_studio_is_offered() {
        let logs = Scratch::new("report_files_dump_logs");
        let dumps = Scratch::new("report_files_dumps");
        let old = dumps.path().join("hl.exe.100.dmp");
        let new = dumps.path().join("HL.EXE.200.dmp");
        let other = dumps.path().join("player_path.exe.300.dmp");
        for p in [&old, &new, &other] {
            std::fs::write(p, "MDMP").unwrap();
        }
        let now = std::time::SystemTime::now();
        let at = |secs_ago: u64| {
            filetime::FileTime::from_system_time(now - std::time::Duration::from_secs(secs_ago))
        };
        filetime::set_file_mtime(&old, at(100)).unwrap();
        filetime::set_file_mtime(&new, at(50)).unwrap();
        filetime::set_file_mtime(&other, at(0)).unwrap();
        let files = list_report_files(&sources(logs.path(), dumps.path()), day(2026, 11, 30));
        assert_eq!(names(&files), ["HL.EXE.200.dmp"]);
        assert_eq!(files[0].kind, ReportFileKind::CrashDump);
        assert_eq!(files[0].kept_bytes, None);
    }

    #[test]
    fn a_hook_freeze_dump_counts_as_a_crash_dump() {
        assert!(is_dump_of("hang_20261128_024953_28116.dmp", &[]));
        assert!(!is_dump_of("hang_notes.txt", &[]));
    }

    #[test]
    fn missing_folders_offer_nothing() {
        let dir = Scratch::new("report_files_missing");
        let gone = dir.path().join("gone");
        assert!(list_report_files(&sources(&gone, &gone), day(2026, 11, 30)).is_empty());
    }
}
