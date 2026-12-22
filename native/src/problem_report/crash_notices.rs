//! Crashes Studio asks the user to report: the game's crash dumps, Windows'
//! dumps of the game or Studio, and Studio's own `PANIC:` lines, found since
//! Studio last looked and kept until the user reviews or dismisses them.
//!
//! Nothing here sends anything. The list lives in
//! `%APPDATA%\dod-studio\reports\crash_notices.json` with the user's choice
//! of whether to be asked at all ([`CrashPrompt`]). The first look ever
//! only notes the time, so an install's old dumps never turn into notices,
//! and with the prompt off nothing is kept. A notice older than
//! [`KEEP_DAYS`] is dropped unasked.
//!
//! A freeze dump (`hang_`) is not a notice: most freezes end on their own.
//! The game's crash dumps are written only for a fault nothing handled
//! (`goldsrc-hooks`' `crash_dump.rs`), so each one is a game that closed.

use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

use super::files::{
    ReportSources, is_dump_of, is_hook_crash_dump, is_hook_dump_dir, is_windows_copy,
};

/// The state file's name, in the app data folder's `reports\`.
pub const STATE_FILE_NAME: &str = "crash_notices.json";

/// How long an unanswered notice is kept.
pub const KEEP_DAYS: i64 = 14;

const SECS_PER_DAY: i64 = 24 * 60 * 60;

/// The game's own crash dumps (`crash_dump.rs` in `goldsrc-hooks`).
const GAME_CRASH_DUMP_PREFIX: &str = "crash_";
/// The game's freeze dumps, never a notice.
const FREEZE_DUMP_PREFIX: &str = "hang_";
/// Windows' dumps of the game are `hl.exe.<pid>.dmp`; any other program's
/// is Studio's.
const GAME_WINDOWS_DUMP_PREFIX: &str = "hl.exe.";
/// What comes before every hook log line's message.
const HOOK_LOG_TAG: &str = "[dodstudio_goldsrc_hooks] ";
/// What starts a crash block's first line in the hook log, and its later ones.
const CRASH_MARK: &str = "CRASH: ";
const CRASH_CONTINUED: &str = "CRASH:   ";
const CRASH_DUMP_MARK: &str = "CRASH:   dump ";
/// What comes before the fault at the end of a `CRASH:   dump` line
/// (`goldsrc-hooks`' `crash_dump::with_fault`).
const DUMP_FAULT_MARK: &str = "; fault ";

/// Whether to ask about crashes at all: the user's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashPrompt {
    #[default]
    Ask,
    Off,
}

/// What crashed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashSource {
    Game,
    Studio,
}

/// One crash the user may report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashNotice {
    /// The dump's file name, or `panic-<date>-<time>` for a Studio panic.
    pub id: String,
    pub source: CrashSource,
    /// When it happened, in Unix seconds.
    pub at_unix_secs: i64,
    /// The crash's own line: what faulted where, or the panic's message.
    pub detail: Option<String>,
    /// The dump, when there is one.
    pub dump: Option<PathBuf>,
}

/// What the state file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashNoticeState {
    #[serde(default)]
    pub prompt: CrashPrompt,
    /// The last look, in Unix seconds; `None` before the first.
    #[serde(default)]
    pub last_scan_unix_secs: Option<i64>,
    /// Notices not yet reviewed or dismissed, oldest first.
    #[serde(default)]
    pub pending: Vec<CrashNotice>,
}

/// Why the state file could not be read or written.
#[derive(Debug)]
pub enum CrashNoticeError {
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Read, but not a state file this version understands.
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for CrashNoticeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::messages::problem_report as msg;
        match self {
            Self::Read { path, source } => {
                f.write_str(&msg::cant_read_crash_notices(path.display(), source))
            }
            Self::Parse { path, source } => {
                f.write_str(&msg::cant_read_crash_notices(path.display(), source))
            }
            Self::Write { path, source } => {
                f.write_str(&msg::cant_save_crash_notices(path.display(), source))
            }
        }
    }
}

impl std::error::Error for CrashNoticeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } | Self::Write { source, .. } => Some(source),
            Self::Parse { source, .. } => Some(source),
        }
    }
}

/// `%APPDATA%\dod-studio\reports\crash_notices.json`.
pub fn state_path() -> PathBuf {
    crate::shared::paths::get_appdata_dir()
        .join("reports")
        .join(STATE_FILE_NAME)
}

/// The state saved at `path`. No file yet is a first look (ask, nothing
/// pending), which only notes the time. A file that can't be read or isn't
/// a state file is an error; the caller logs it and goes on as a first
/// look.
pub fn load_state(path: &Path) -> Result<CrashNoticeState, CrashNoticeError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(source) => {
            return Err(CrashNoticeError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    serde_json::from_str(&text).map_err(|source| CrashNoticeError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

/// The saved state for a command about to change and save it. A file this
/// version can't make sense of (`Parse`) starts afresh, and the error comes
/// back beside the fresh state to be logged. A file that couldn't be read at
/// all stays an error: it may be whole and only held for a moment by another
/// program (a virus scan, a cloud sync), and starting afresh would save over
/// the user's choice and the crashes waiting.
pub fn load_or_start_afresh(
    path: &Path,
) -> Result<(CrashNoticeState, Option<CrashNoticeError>), CrashNoticeError> {
    match load_state(path) {
        Ok(state) => Ok((state, None)),
        Err(e @ CrashNoticeError::Parse { .. }) => Ok((CrashNoticeState::default(), Some(e))),
        Err(e) => Err(e),
    }
}

/// Writes `state` to `path`, creating its folder: to a `.part` file first,
/// renamed over the old one, so a write cut off part way leaves the old
/// state whole.
pub fn save_state(path: &Path, state: &CrashNoticeState) -> Result<(), CrashNoticeError> {
    let write = |source| CrashNoticeError::Write {
        path: path.to_path_buf(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(write)?;
    }
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| write(std::io::Error::other(e.to_string())))?;
    let part = path.with_extension("json.part");
    std::fs::write(&part, text).map_err(write)?;
    std::fs::rename(&part, path).map_err(write)
}

/// Takes the crashes `found` since the last look into `state` at `now`:
/// new ones join the pending list, old ones drop off, and the look's time
/// is kept. The first look ever, and any look with the prompt off, keeps
/// none.
pub fn take_found(state: &mut CrashNoticeState, found: Vec<CrashNotice>, now_unix_secs: i64) {
    let Some(since) = state.last_scan_unix_secs else {
        state.last_scan_unix_secs = Some(now_unix_secs);
        return;
    };
    state.last_scan_unix_secs = Some(now_unix_secs);
    if state.prompt == CrashPrompt::Off {
        state.pending.clear();
        return;
    }
    for notice in found {
        if notice.at_unix_secs > since && !state.pending.iter().any(|p| p.id == notice.id) {
            state.pending.push(notice);
        }
    }
    let oldest = now_unix_secs - KEEP_DAYS * SECS_PER_DAY;
    state.pending.retain(|n| n.at_unix_secs >= oldest);
    state.pending.sort_by_key(|n| n.at_unix_secs);
}

/// One look, now, by this PC's clock: finds the crashes since the last
/// look in `sources` (none on the first look, or with the prompt off) and
/// takes them into `state`. Returns how many joined the pending list.
pub fn look_now(state: &mut CrashNoticeState, sources: &ReportSources) -> usize {
    let now = Local::now();
    let found = match (state.prompt, state.last_scan_unix_secs) {
        (CrashPrompt::Ask, Some(since)) => find_crashes(sources, since, now.date_naive()),
        _ => Vec::new(),
    };
    let before = state.pending.len();
    take_found(state, found, now.timestamp());
    state.pending.len().saturating_sub(before)
}

/// Removes the notice `id`, if pending. Returns whether it was.
pub fn dismiss(state: &mut CrashNoticeState, id: &str) -> bool {
    let before = state.pending.len();
    state.pending.retain(|n| n.id != id);
    state.pending.len() != before
}

/// Sets whether to ask; turning it off drops what is pending.
pub fn set_prompt(state: &mut CrashNoticeState, prompt: CrashPrompt) {
    state.prompt = prompt;
    if prompt == CrashPrompt::Off {
        state.pending.clear();
    }
}

/// Every crash in `sources` from after `since_unix_secs`: crash dumps (not
/// freeze dumps) and Studio's `PANIC:` lines in the activity logs of the
/// days since then. Reads folder listings, the hook log of each new game
/// crash dump's day and those activity logs.
/// When each of the hook's crash dumps was written (Unix seconds), old ones
/// too: a Windows copy can be new while the hook's dump of that crash was
/// seen at the last look.
fn hook_crash_times(sources: &ReportSources) -> Vec<u64> {
    sources
        .dump_dirs
        .iter()
        .filter(|dir| is_hook_dump_dir(sources, dir))
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flat_map(|entries| entries.flatten().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_hook_crash_dump)
        })
        .filter_map(|path| modified_unix_secs(&path))
        .filter_map(|at| u64::try_from(at).ok())
        .collect()
}

pub fn find_crashes(
    sources: &ReportSources,
    since_unix_secs: i64,
    today: NaiveDate,
) -> Vec<CrashNotice> {
    let mut found = new_dumps(sources, since_unix_secs);
    for date in days_since(since_unix_secs, today) {
        let name = format!("activity_{}.md", date.format("%Y%m%d"));
        let Ok(text) = std::fs::read_to_string(sources.logs_dir.join(&name)) else {
            continue;
        };
        found.extend(
            studio_panics(&text, date)
                .into_iter()
                .filter(|n| n.at_unix_secs > since_unix_secs),
        );
    }
    found
}

/// The days from the one holding `since_unix_secs` to `today`, local time,
/// at most [`KEEP_DAYS`] of them (an older crash would drop off at once).
fn days_since(since_unix_secs: i64, today: NaiveDate) -> Vec<NaiveDate> {
    let oldest = today - chrono::Duration::days(KEEP_DAYS - 1);
    let since = Local
        .timestamp_opt(since_unix_secs, 0)
        .earliest()
        .map_or(oldest, |t| t.date_naive())
        .max(oldest);
    since.iter_days().take_while(|d| *d <= today).collect()
}

/// The crash dumps written after `since_unix_secs`, as notices.
fn new_dumps(sources: &ReportSources, since_unix_secs: i64) -> Vec<CrashNotice> {
    let mut found = Vec::new();
    let hook_crashes = hook_crash_times(sources);
    for dir in &sources.dump_dirs {
        let in_hook_dir = is_hook_dump_dir(sources, dir);
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if lower.starts_with(FREEZE_DUMP_PREFIX)
                || !is_dump_of(&name, &sources.dump_programs, in_hook_dir)
            {
                continue;
            }
            let Some(at) = modified_unix_secs(&path) else {
                continue;
            };
            if at <= since_unix_secs {
                continue;
            }
            // Windows' copy of a crash the hook dumped: one crash, one notice.
            if !in_hook_dir
                && u64::try_from(at).is_ok_and(|at| is_windows_copy(&name, at, &hook_crashes))
            {
                continue;
            }
            found.push(dump_notice(sources, path, name, at));
        }
    }
    found
}

/// The notice for one new dump.
fn dump_notice(sources: &ReportSources, path: PathBuf, name: String, at: i64) -> CrashNotice {
    let lower = name.to_ascii_lowercase();
    let (source, detail) = if lower.starts_with(GAME_CRASH_DUMP_PREFIX) {
        let detail =
            game_crash_log(&sources.logs_dir, &name).and_then(|log| crash_detail(&log, &name));
        (CrashSource::Game, detail)
    } else if lower.starts_with(GAME_WINDOWS_DUMP_PREFIX) {
        (CrashSource::Game, None)
    } else {
        (CrashSource::Studio, None)
    };
    CrashNotice {
        id: name,
        source,
        at_unix_secs: at,
        detail,
        dump: Some(path),
    }
}

/// The hook log of the day a `crash_<YYYYMMDD>_...` dump names.
fn game_crash_log(logs_dir: &Path, dump_name: &str) -> Option<String> {
    let date = dump_name.get(GAME_CRASH_DUMP_PREFIX.len()..GAME_CRASH_DUMP_PREFIX.len() + 8)?;
    // Read as bytes: a log line can hold a demo name in another code page,
    // and one bad byte shouldn't lose the crash's line.
    let bytes = std::fs::read(logs_dir.join(format!("dodstudio_goldsrc_hooks_{date}.log"))).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn modified_unix_secs(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    i64::try_from(secs).ok()
}

/// The message of a hook log line: what follows its tag, or `None` for a
/// line that isn't one of the hook's.
fn hook_message(line: &str) -> Option<&str> {
    line.split_once(HOOK_LOG_TAG).map(|(_, message)| message)
}

/// What the crash whose `CRASH:   dump` line names `dump_name` in
/// `hook_log` was, or `None` when no line names it.
///
/// The dump line ends with `; fault (<code>) at <place>`. The `CRASH:` block
/// above it describes the same fault only when its first line has that code
/// and place: the hook logs a block only for some codes and only for its
/// first few faults, so the nearest block may be an earlier fault's. Then
/// that first line, after `CRASH: `, is the answer; otherwise the dump
/// line's own fault, as `exception <code> at <place>`. A dump line without
/// the fault (an older hook) takes the nearest block.
fn crash_detail(hook_log: &str, dump_name: &str) -> Option<String> {
    let lines: Vec<&str> = hook_log.lines().collect();
    let (dump_at, dump_line) = lines.iter().enumerate().find_map(|(at, line)| {
        let message = hook_message(line)?;
        (message.starts_with(CRASH_DUMP_MARK) && message.contains(dump_name))
            .then_some((at, message))
    })?;
    let fault = dump_line
        .rsplit_once(DUMP_FAULT_MARK)
        .map(|(_, fault)| fault.trim());
    let block = lines[..dump_at].iter().rev().find_map(|line| {
        let message = hook_message(line)?;
        (message.starts_with(CRASH_MARK) && !message.starts_with(CRASH_CONTINUED))
            .then(|| message[CRASH_MARK.len()..].to_owned())
    });
    match fault {
        None => block,
        Some(fault) => match block {
            Some(block) if block.contains(fault) => Some(block),
            _ => Some(fault_text(fault)),
        },
    }
}

/// `(0xe06d7363) at x.dll+0x1 (0x2)` as `exception 0xe06d7363 at x.dll+0x1
/// (0x2)`, for a dump with no block of its own.
fn fault_text(fault: &str) -> String {
    match fault
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(") at "))
    {
        Some((code, place)) => format!("exception {code} at {place}"),
        None => format!("exception {fault}"),
    }
}

/// Studio's `PANIC:` lines in one day's activity log (`date`), as notices.
/// A line reads `* [HH:MM:SS] <mark><message>` (`STUDIO_PANIC_MARK`).
fn studio_panics(activity_log: &str, date: NaiveDate) -> Vec<CrashNotice> {
    let mark = crate::messages::problem_report::STUDIO_PANIC_MARK;
    activity_log
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("* [")?;
            let time = NaiveTime::parse_from_str(rest.get(..8)?, "%H:%M:%S").ok()?;
            let (_, message) = rest.split_once(mark)?;
            let local = Local
                .from_local_datetime(&NaiveDateTime::new(date, time))
                .earliest()?;
            Some(CrashNotice {
                id: format!("panic-{}-{}", date.format("%Y%m%d"), time.format("%H%M%S")),
                source: CrashSource::Studio,
                at_unix_secs: local.timestamp(),
                detail: Some(message.to_owned()),
                dump: None,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "crash_notices_tests.rs"]
mod tests;
