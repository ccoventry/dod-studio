//! Which files a problem report can attach (#934): the last two days of
//! Studio's activity log and the hook DLL's log, what the last game Studio
//! started wrote to its console log (#2147), and the newest crash dump.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::Serialize;

use super::console_log::{self, ConsolePart};

/// How many calendar days of logs a report offers: today's and yesterday's.
pub const LOG_DAYS: i64 = 2;

/// A text log longer than this goes in as its last this-many bytes, at a line
/// start, with a note saying so. Before the hook log's daily cap (#2164) a day
/// of its debug logging reached 102 MB; a day now stops at 50 MB, past which
/// only the crash, session and map lines go in, up to 60 MB. An ordinary day
/// is 2-14 MB, and the end is where a problem is.
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

const ACTIVITY_PREFIX: &str = "activity_";
const ACTIVITY_SUFFIX: &str = ".md";
const HOOK_PREFIX: &str = "dodstudio_goldsrc_hooks_";
const HOOK_SUFFIX: &str = ".log";
const DUMP_SUFFIX: &str = ".dmp";
/// The hook's own freeze dumps (`hang_<date>_<time>_<pid>.dmp`, hang.rs).
const HANG_DUMP_PREFIX: &str = "hang_";
/// The hook's own crash dumps (`crash_<date>_<time>_<pid>.dmp`, crash_dump.rs).
const CRASH_DUMP_PREFIX: &str = "crash_";

/// Windows' own dump of the game, `hl.exe.<pid>.dmp`, written where a PC
/// has Windows Error Reporting's local dumps turned on. Any other program's
/// Windows dump a report offers is Studio's.
pub(super) const GAME_WINDOWS_DUMP_PREFIX: &str = "hl.exe.";

/// Windows' dump of a crash the hook also dumped comes a moment after the
/// hook's (about 2.4 s on the 25th Anniversary build, #2145's in-game test),
/// or before it when the hook's writer ran out of time. With the same
/// process id, one this close in time is that crash's second copy; the
/// window only guards against a process id used again later.
const SAME_CRASH_SECS: u64 = 60;

/// What a file in a report is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportFileKind {
    /// Studio's `activity_<date>.md`.
    ActivityLog,
    /// The hook DLL's `dodstudio_goldsrc_hooks_<date>.log` (the game).
    HookLog,
    /// The game's `qconsole.log`: only what the last game Studio started
    /// wrote ([`console_log`]).
    ConsoleLog,
    /// A minidump of the game or of Studio.
    CrashDump,
}

impl ReportFileKind {
    /// The folder the file goes in inside the zip.
    pub fn zip_folder(self) -> &'static str {
        match self {
            Self::ActivityLog | Self::HookLog | Self::ConsoleLog => "logs",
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
    /// The byte the report's part of the file starts at: 0 but for the
    /// console log, which can hold other games before it.
    pub from_byte: u64,
    /// The file's size, or its part's.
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
    /// What the last game Studio started wrote to its console log.
    pub console_log: Option<ConsolePart>,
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
            console_log: console_log::last_game_part(),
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

/// Whether `name` is a crash dump of one of `programs`, or, in the hook's
/// own dumps folder (`in_hook_dir`), a hook freeze or crash dump. Windows'
/// `CrashDumps` folder holds every program's dumps, so a `crash_` or
/// `hang_` name there is someone else's.
pub(super) fn is_dump_of(name: &str, programs: &[String], in_hook_dir: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(DUMP_SUFFIX) {
        return false;
    }
    (in_hook_dir && (lower.starts_with(HANG_DUMP_PREFIX) || lower.starts_with(CRASH_DUMP_PREFIX)))
        || programs.iter().any(|p| lower.starts_with(&format!("{p}.")))
}

/// Whether `dir` is the hook's own dumps folder, `<logs>\dumps`.
pub(super) fn is_hook_dump_dir(sources: &ReportSources, dir: &Path) -> bool {
    dir == sources.logs_dir.join("dumps")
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
        from_byte: 0,
        size_bytes,
        kept_bytes,
        modified_unix_secs,
    })
}

/// The console log, cut to the last game's part, when that game closed on
/// `oldest` or later or still runs.
fn console_log_file(sources: &ReportSources, oldest: NaiveDate) -> Option<ReportFile> {
    let part = sources.console_log.as_ref()?;
    let whole = report_file(part.path.clone(), ReportFileKind::ConsoleLog)?;
    let written = chrono::DateTime::from_timestamp(part.written_unix_secs, 0)?;
    if written.with_timezone(&chrono::Local).date_naive() < oldest {
        return None;
    }
    let size_bytes = part.to - part.from;
    Some(ReportFile {
        from_byte: part.from,
        size_bytes,
        kept_bytes: (size_bytes > MAX_LOG_BYTES).then_some(MAX_LOG_BYTES),
        modified_unix_secs: u64::try_from(part.written_unix_secs).ok()?,
        ..whole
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

/// The newest crash dump in `sources`' dump folders, by modified time,
/// leaving out Windows' copy of a crash the hook dumped.
fn newest_dump(sources: &ReportSources) -> Option<ReportFile> {
    let crashes = hook_crashes(sources);
    sources
        .dump_dirs
        .iter()
        .flat_map(|dir| entries(dir).map(move |path| (is_hook_dump_dir(sources, dir), path)))
        .filter(|(in_hook_dir, path)| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| is_dump_of(n, &sources.dump_programs, *in_hook_dir))
        })
        .filter_map(|(in_hook_dir, path)| {
            report_file(path, ReportFileKind::CrashDump).map(|f| (in_hook_dir, f))
        })
        .filter(|(in_hook_dir, f)| {
            *in_hook_dir || !is_windows_copy(&f.name, f.modified_unix_secs, &crashes)
        })
        .map(|(_, f)| f)
        .max_by_key(|f| f.modified_unix_secs)
}

/// One of the hook's crash dumps: the game's process id from its name and
/// when it was written (Unix seconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HookCrash {
    pub(super) pid: u32,
    pub(super) at: u64,
}

/// Every crash dump in the hook's dumps folder, old ones too: Windows' copy
/// of a crash can be new while the hook's dump of it was seen before.
pub(super) fn hook_crashes(sources: &ReportSources) -> Vec<HookCrash> {
    sources
        .dump_dirs
        .iter()
        .filter(|dir| is_hook_dump_dir(sources, dir))
        .flat_map(|dir| entries(dir))
        .filter_map(|path| {
            let pid = hook_crash_pid(path.file_name()?.to_str()?)?;
            let at = report_file(path, ReportFileKind::CrashDump)?.modified_unix_secs;
            Some(HookCrash { pid, at })
        })
        .collect()
}

/// The process id in a hook crash dump's name, `crash_<date>_<time>_<pid>.dmp`,
/// or `None` for any other name.
fn hook_crash_pid(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let stem = lower
        .strip_prefix(CRASH_DUMP_PREFIX)?
        .strip_suffix(DUMP_SUFFIX)?;
    stem.rsplit('_').next()?.parse().ok()
}

/// The process id in Windows' dump of the game, `hl.exe.<pid>.dmp`, or
/// `None` for any other name.
fn windows_dump_pid(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    lower
        .strip_prefix(GAME_WINDOWS_DUMP_PREFIX)?
        .strip_suffix(DUMP_SUFFIX)?
        .parse()
        .ok()
}

/// Whether Windows' dump `name`, written at `at` (Unix seconds), is the
/// second copy of a crash in `crashes`: the same process, within
/// [`SAME_CRASH_SECS`] either way. The hook's dump is the one to offer: its
/// log line names the fault, and it is the size the report expects.
pub(super) fn is_windows_copy(name: &str, at: u64, crashes: &[HookCrash]) -> bool {
    windows_dump_pid(name).is_some_and(|pid| {
        crashes
            .iter()
            .any(|c| c.pid == pid && c.at.abs_diff(at) <= SAME_CRASH_SECS)
    })
}

/// Every file a report on `today` can attach: the last [`LOG_DAYS`] days'
/// logs, the last game's console log when it is from those days, and the
/// newest crash dump. Reads folder listings and file sizes only; a folder that is missing adds nothing.
pub fn list_report_files(sources: &ReportSources, today: NaiveDate) -> Vec<ReportFile> {
    let mut files = recent_logs(&sources.logs_dir, today);
    let oldest = today - chrono::Duration::days(LOG_DAYS - 1);
    files.extend(console_log_file(sources, oldest));
    files.extend(newest_dump(sources));
    files
}

/// Whether `path` is a file a report on `today` may attach: a log in the
/// logs folder dated within [`LOG_DAYS`] days, with one more day so a
/// dialog left open over midnight still saves what it showed, or a crash
/// dump of the game or Studio in a dump folder. Reads nothing.
fn is_offered(sources: &ReportSources, path: &Path, today: NaiveDate) -> Option<ReportFileKind> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?;
    if parent == sources.logs_dir
        && let Some((kind, date)) = log_date(name)
    {
        let oldest = today - chrono::Duration::days(LOG_DAYS);
        return (date >= oldest && date <= today).then_some(kind);
    }
    let in_dump_dir = sources.dump_dirs.iter().any(|d| d == parent);
    (in_dump_dir
        && is_dump_of(
            name,
            &sources.dump_programs,
            is_hook_dump_dir(sources, parent),
        ))
    .then_some(ReportFileKind::CrashDump)
}

/// The files a dialog showed, checked again just before a save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckedFiles {
    /// The ones still there, with their sizes now.
    pub files: Vec<ReportFile>,
    /// The names of the ones gone, or no longer a file a report may attach.
    pub missing: Vec<String>,
}

/// Checks the files at `paths` (from a listing shown earlier) again on
/// `today`: each one still there and still a file a report may attach goes
/// in `files`, in the order given, with its size read now; the rest are
/// named in `missing`, so a save never drops one without saying so.
pub fn check_report_files(
    sources: &ReportSources,
    paths: &[PathBuf],
    today: NaiveDate,
) -> CheckedFiles {
    let mut checked = CheckedFiles {
        files: Vec::new(),
        missing: Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    // A path given twice goes in once: two zip entries with one name fail.
    for path in paths.iter().filter(|p| seen.insert(p.as_path())) {
        let is_console_log = sources
            .console_log
            .as_ref()
            .is_some_and(|c| c.path == *path);
        let file = if is_console_log {
            console_log_file(sources, today - chrono::Duration::days(LOG_DAYS))
        } else {
            is_offered(sources, path, today).and_then(|kind| report_file(path.clone(), kind))
        };
        match file {
            Some(f) => checked.files.push(f),
            None => checked.missing.push(
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().to_string()),
            ),
        }
    }
    checked
}

/// [`check_report_files`] for today, by this PC's clock.
pub fn check_report_files_today(sources: &ReportSources, paths: &[PathBuf]) -> CheckedFiles {
    check_report_files(sources, paths, chrono::Local::now().date_naive())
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
            console_log: None,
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
    fn a_hook_freeze_or_crash_dump_counts_as_a_crash_dump() {
        assert!(is_dump_of("hang_20261128_024953_28116.dmp", &[], true));
        assert!(is_dump_of("crash_20261220_090507_42.dmp", &[], true));
        assert!(!is_dump_of("hang_notes.txt", &[], true));
    }

    #[test]
    fn a_hook_style_name_in_windows_crash_dumps_is_another_programs() {
        assert!(!is_dump_of("crash_20261220_090507_42.dmp", &[], false));
        assert!(!is_dump_of("hang_20261128_024953_28116.dmp", &[], false));
        assert!(is_dump_of("hl.exe.5328.dmp", &["hl.exe".into()], false));
    }

    #[test]
    fn a_crash_dump_name_is_offered_only_from_the_hooks_own_folder() {
        let logs = Scratch::new("report_files_hook_dumps");
        let hook_dumps = logs.path().join("dumps");
        let windows = Scratch::new("report_files_windows_dumps");
        std::fs::create_dir_all(&hook_dumps).unwrap();
        let ours = hook_dumps.join("crash_20261220_090507_42.dmp");
        let theirs = windows.path().join("crash_20261220_100000_7.dmp");
        std::fs::write(&ours, "MDMP").unwrap();
        std::fs::write(&theirs, "MDMP").unwrap();
        // Another program's, and newer, so a scan that took it would pick it.
        let now = std::time::SystemTime::now();
        filetime::set_file_mtime(
            &ours,
            filetime::FileTime::from_system_time(now - std::time::Duration::from_secs(100)),
        )
        .unwrap();
        let sources = ReportSources {
            logs_dir: logs.path().to_path_buf(),
            dump_dirs: vec![windows.path().to_path_buf(), hook_dumps.clone()],
            dump_programs: vec!["hl.exe".into()],
            console_log: None,
        };
        let files = list_report_files(&sources, day(2026, 12, 20));
        assert_eq!(names(&files), ["crash_20261220_090507_42.dmp"]);
        let checked = check_report_files(&sources, &[ours, theirs], day(2026, 12, 20));
        assert_eq!(names(&checked.files), ["crash_20261220_090507_42.dmp"]);
        assert_eq!(checked.missing, ["crash_20261220_100000_7.dmp"]);
    }

    #[test]
    fn windows_copy_of_a_hooked_crash_gives_way_to_the_hooks_dump() {
        let logs = Scratch::new("report_files_windows_copy");
        let hook_dumps = logs.path().join("dumps");
        let windows = Scratch::new("report_files_windows_copy_wer");
        std::fs::create_dir_all(&hook_dumps).unwrap();
        let ours = hook_dumps.join("crash_20261222_110400_42.dmp");
        let copy = windows.path().join("hl.exe.42.dmp");
        std::fs::write(&ours, "MDMP").unwrap();
        std::fs::write(&copy, "MDMP").unwrap();
        let now = std::time::SystemTime::now();
        let at = |secs_ago: u64| {
            filetime::FileTime::from_system_time(now - std::time::Duration::from_secs(secs_ago))
        };
        // Windows writes its copy a moment after the hook's dump.
        filetime::set_file_mtime(&ours, at(10)).unwrap();
        filetime::set_file_mtime(&copy, at(8)).unwrap();
        let sources = ReportSources {
            logs_dir: logs.path().to_path_buf(),
            dump_dirs: vec![windows.path().to_path_buf(), hook_dumps.clone()],
            dump_programs: vec!["hl.exe".into()],
            console_log: None,
        };
        let files = list_report_files(&sources, day(2026, 12, 22));
        assert_eq!(names(&files), ["crash_20261222_110400_42.dmp"]);
    }

    #[test]
    fn a_windows_dump_of_the_same_process_near_the_hooks_is_its_copy() {
        let crashes = [HookCrash { pid: 42, at: 1_000 }];
        assert!(is_windows_copy("hl.exe.42.dmp", 1_002, &crashes));
        assert!(is_windows_copy("HL.EXE.42.dmp", 1_002, &crashes));
    }

    #[test]
    fn a_windows_dump_written_before_the_hooks_is_still_its_copy() {
        // The hook's writer can finish after Windows' when it ran out of time.
        let crashes = [HookCrash { pid: 42, at: 1_000 }];
        assert!(is_windows_copy("hl.exe.42.dmp", 995, &crashes));
    }

    #[test]
    fn a_windows_dump_of_another_process_is_another_crash() {
        let crashes = [HookCrash { pid: 42, at: 1_000 }];
        assert!(!is_windows_copy("hl.exe.43.dmp", 1_002, &crashes));
    }

    #[test]
    fn a_windows_dump_long_before_or_after_the_hooks_is_another_crash() {
        let crashes = [HookCrash { pid: 42, at: 1_000 }];
        assert!(is_windows_copy("hl.exe.42.dmp", 1_060, &crashes));
        assert!(!is_windows_copy("hl.exe.42.dmp", 1_061, &crashes));
        assert!(!is_windows_copy("hl.exe.42.dmp", 939, &crashes));
    }

    #[test]
    fn only_a_game_dump_can_be_a_copy() {
        let crashes = [HookCrash { pid: 42, at: 1_000 }];
        assert!(!is_windows_copy("dod-studio.exe.42.dmp", 1_002, &crashes));
        assert!(!is_windows_copy("hl.exe.42.dmp", 1_002, &[]));
    }

    #[test]
    fn a_hook_crash_dumps_name_gives_its_process_id() {
        assert_eq!(hook_crash_pid("crash_20261222_110400_42.dmp"), Some(42));
        assert_eq!(hook_crash_pid("hang_20261222_110400_42.dmp"), None);
        assert_eq!(hook_crash_pid("crash_notes.dmp"), None);
    }

    #[test]
    fn a_check_keeps_what_is_still_there_and_names_what_is_gone() {
        let logs = Scratch::new("report_check_logs");
        let dumps = Scratch::new("report_check_dumps");
        let kept = logs.path().join("activity_20261130.md");
        let gone = logs.path().join("activity_20261129.md");
        let dump = dumps.path().join("hl.exe.100.dmp");
        std::fs::write(&kept, "abc").unwrap();
        std::fs::write(&dump, "MDMP").unwrap();
        let checked = check_report_files(
            &sources(logs.path(), dumps.path()),
            &[kept.clone(), gone, dump.clone()],
            day(2026, 11, 30),
        );
        assert_eq!(
            names(&checked.files),
            ["activity_20261130.md", "hl.exe.100.dmp"]
        );
        assert_eq!(checked.files[0].size_bytes, 3);
        assert_eq!(checked.missing, ["activity_20261129.md"]);
    }

    #[test]
    fn a_path_given_twice_is_checked_once() {
        let logs = Scratch::new("report_check_twice");
        let log = logs.path().join("activity_20261130.md");
        std::fs::write(&log, "x").unwrap();
        let none = logs.path().join("none");
        let checked = check_report_files(
            &sources(logs.path(), &none),
            &[log.clone(), log],
            day(2026, 11, 30),
        );
        assert_eq!(names(&checked.files), ["activity_20261130.md"]);
    }

    #[test]
    fn a_check_after_midnight_still_takes_the_log_the_dialog_showed() {
        let logs = Scratch::new("report_check_midnight");
        let shown = logs.path().join("dodstudio_goldsrc_hooks_20261129.log");
        std::fs::write(&shown, "x").unwrap();
        let none = logs.path().join("none");
        let checked = check_report_files(&sources(logs.path(), &none), &[shown], day(2026, 12, 1));
        assert!(checked.missing.is_empty());
        assert_eq!(checked.files.len(), 1);
    }

    #[test]
    fn a_check_refuses_a_file_a_report_never_offers() {
        let logs = Scratch::new("report_check_refuse");
        let other = logs.path().join("settings.json");
        let old_log = logs.path().join("activity_20261120.md");
        std::fs::write(&other, "{}").unwrap();
        std::fs::write(&old_log, "x").unwrap();
        let none = logs.path().join("none");
        let checked = check_report_files(
            &sources(logs.path(), &none),
            &[other, old_log],
            day(2026, 11, 30),
        );
        assert!(checked.files.is_empty());
        assert_eq!(checked.missing, ["settings.json", "activity_20261120.md"]);
    }

    #[test]
    fn missing_folders_offer_nothing() {
        let dir = Scratch::new("report_files_missing");
        let gone = dir.path().join("gone");
        assert!(list_report_files(&sources(&gone, &gone), day(2026, 11, 30)).is_empty());
    }

    /// A listing whose console log holds an online game before and after the
    /// last game's `ours`, which closed at `closed`.
    fn with_console_log(dir: &Path, ours: &str, closed: i64) -> ReportSources {
        let (before, after) = ("] password online\nchat\n", "more chat\n");
        let log = dir.join("qconsole.log");
        std::fs::write(&log, format!("{before}{ours}{after}")).unwrap();
        ReportSources {
            console_log: Some(ConsolePart {
                path: log,
                from: before.len() as u64,
                to: (before.len() + ours.len()) as u64,
                written_unix_secs: closed,
            }),
            ..sources(dir, &dir.join("none"))
        }
    }

    fn noon(day: NaiveDate) -> i64 {
        day.and_hms_opt(12, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .unwrap()
            .timestamp()
    }

    #[test]
    fn the_console_log_is_the_last_games_part_of_it() {
        let dir = Scratch::new("report_files_console");
        let today = day(2026, 12, 26);
        let sources = with_console_log(dir.path(), "our game\n", noon(today));
        let files = list_report_files(&sources, today);
        assert_eq!(names(&files), ["qconsole.log"]);
        assert_eq!(files[0].kind, ReportFileKind::ConsoleLog);
        assert_eq!(files[0].size_bytes, 9);
        assert_eq!(files[0].modified_unix_secs, noon(today) as u64);

        let checked = check_report_files(&sources, &[files[0].path.clone()], today);
        assert_eq!(checked.files, files);
    }

    #[test]
    fn a_console_log_from_before_yesterday_is_not_offered() {
        // The file is new (written just now, by another game); its part isn't.
        let dir = Scratch::new("report_files_console_old");
        let today = day(2026, 12, 26);
        let sources = with_console_log(dir.path(), "our game\n", noon(day(2026, 12, 23)));
        assert_eq!(list_report_files(&sources, today), []);
        let log = dir.path().join("qconsole.log");
        assert_eq!(
            check_report_files(&sources, &[log], today).missing,
            ["qconsole.log"]
        );
    }

    #[test]
    fn a_console_log_whose_part_is_not_known_is_never_attached() {
        let dir = Scratch::new("report_files_console_unknown");
        let log = dir.path().join("qconsole.log");
        std::fs::write(&log, "an online game\n").unwrap();
        let sources = sources(dir.path(), &dir.path().join("none"));
        let today = day(2026, 12, 26);
        assert_eq!(list_report_files(&sources, today), []);
        assert_eq!(
            check_report_files(&sources, &[log], today).missing,
            ["qconsole.log"]
        );
    }
}
