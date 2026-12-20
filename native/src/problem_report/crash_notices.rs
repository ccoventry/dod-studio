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
//! A crash dump whose game went on logging for [`KEPT_RUNNING_SECS`] after
//! it is not one either: the crash recorder sees faults before the game
//! does, and that fault was one the game handled.

use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

use super::files::{ReportSources, is_dump_of};

/// The state file's name, in the app data folder's `reports\`.
pub const STATE_FILE_NAME: &str = "crash_notices.json";

/// How long an unanswered notice is kept.
pub const KEEP_DAYS: i64 = 14;

/// How long the game must go on logging after a crash dump for the fault to
/// count as one it handled. Lines written while the game closes come within
/// a second or two.
pub const KEPT_RUNNING_SECS: i64 = 10;

const SECS_PER_DAY: i64 = 24 * 60 * 60;

/// The game's own crash dumps (`crash_dump.rs` in `goldsrc-hooks`).
const GAME_CRASH_DUMP_PREFIX: &str = "crash_";
/// The game's freeze dumps, never a notice.
const FREEZE_DUMP_PREFIX: &str = "hang_";
/// Windows' dumps of the game are `hl.exe.<pid>.dmp`; any other program's
/// is Studio's.
const GAME_WINDOWS_DUMP_PREFIX: &str = "hl.exe.";
/// The hook log's line that starts a game session.
const HOOK_SESSION_START: &str = "goldsrc-hooks worker thread started";
/// What starts a crash block's first line in the hook log, and its later ones.
const CRASH_MARK: &str = "CRASH: ";
const CRASH_CONTINUED: &str = "CRASH:   ";
const CRASH_DUMP_MARK: &str = "CRASH:   dump ";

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

/// Why the state file could not be written.
#[derive(Debug)]
pub enum CrashNoticeError {
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for CrashNoticeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Write { path, source } => f.write_str(
                &crate::messages::problem_report::cant_save_crash_notices(path.display(), source),
            ),
        }
    }
}

impl std::error::Error for CrashNoticeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Write { source, .. } => Some(source),
        }
    }
}

/// `%APPDATA%\dod-studio\reports\crash_notices.json`.
pub fn state_path() -> PathBuf {
    crate::shared::paths::get_appdata_dir()
        .join("reports")
        .join(STATE_FILE_NAME)
}

/// The state saved at `path`. A missing or unreadable file reads as a first
/// look (ask, nothing pending), which only notes the time.
pub fn load_state(path: &Path) -> CrashNoticeState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes `state` to `path`, creating its folder.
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
    std::fs::write(path, text).map_err(write)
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
/// freeze dumps, nor a crash the game went on from) and Studio's `PANIC:`
/// lines in the last two days' activity logs. Reads folder listings, the
/// hook log of each new game crash dump's day and the activity logs.
pub fn find_crashes(
    sources: &ReportSources,
    since_unix_secs: i64,
    today: NaiveDate,
) -> Vec<CrashNotice> {
    let mut found = new_dumps(sources, since_unix_secs);
    for date in [today - chrono::Duration::days(1), today] {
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

/// The crash dumps written after `since_unix_secs`, as notices.
fn new_dumps(sources: &ReportSources, since_unix_secs: i64) -> Vec<CrashNotice> {
    let mut found = Vec::new();
    for dir in &sources.dump_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for path in entries.flatten().map(|e| e.path()) {
            let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if lower.starts_with(FREEZE_DUMP_PREFIX) || !is_dump_of(&name, &sources.dump_programs) {
                continue;
            }
            let Some(at) = modified_unix_secs(&path) else {
                continue;
            };
            if at <= since_unix_secs {
                continue;
            }
            if let Some(notice) = dump_notice(sources, path, name, at) {
                found.push(notice);
            }
        }
    }
    found
}

/// The notice for one new dump, or `None` for a game crash the game went on
/// from.
fn dump_notice(
    sources: &ReportSources,
    path: PathBuf,
    name: String,
    at: i64,
) -> Option<CrashNotice> {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with(GAME_CRASH_DUMP_PREFIX) {
        let block = game_crash_log(&sources.logs_dir, &name)
            .and_then(|log| crash_block(&log, &name))
            .unwrap_or_default();
        if block.kept_running {
            return None;
        }
        return Some(CrashNotice {
            id: name,
            source: CrashSource::Game,
            at_unix_secs: at,
            detail: block.detail,
            dump: Some(path),
        });
    }
    let source = if lower.starts_with(GAME_WINDOWS_DUMP_PREFIX) {
        CrashSource::Game
    } else {
        CrashSource::Studio
    };
    Some(CrashNotice {
        id: name,
        source,
        at_unix_secs: at,
        detail: None,
        dump: Some(path),
    })
}

/// The hook log of the day a `crash_<YYYYMMDD>_...` dump names.
fn game_crash_log(logs_dir: &Path, dump_name: &str) -> Option<String> {
    let date = dump_name.get(GAME_CRASH_DUMP_PREFIX.len()..GAME_CRASH_DUMP_PREFIX.len() + 8)?;
    std::fs::read_to_string(logs_dir.join(format!("dodstudio_goldsrc_hooks_{date}.log"))).ok()
}

fn modified_unix_secs(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    i64::try_from(secs).ok()
}

/// What a hook log says about the crash block that names `dump_name`.
#[derive(Debug, Default, PartialEq, Eq)]
struct CrashBlock {
    /// The block's first line, after `CRASH: `.
    detail: Option<String>,
    /// Whether the same game session went on logging [`KEPT_RUNNING_SECS`]
    /// or more after the dump.
    kept_running: bool,
}

/// The message of a hook log line: what follows its last `] ` prefix
/// (`[time] [demo ...] [dodstudio_goldsrc_hooks] `), or the line itself.
fn hook_message(line: &str) -> &str {
    line.rfind("] ").map_or(line, |at| &line[at + 2..])
}

/// A hook log line's `[HH:MM:SS.mmm]` time, in seconds since midnight.
fn hook_line_secs(line: &str) -> Option<i64> {
    let time = line.strip_prefix('[')?.get(..8)?;
    let parsed = NaiveTime::parse_from_str(time, "%H:%M:%S").ok()?;
    Some(i64::from(parsed.num_seconds_from_midnight()))
}

/// The crash block whose `CRASH:   dump` line names `dump_name` in
/// `hook_log`, or `None` when no line does.
fn crash_block(hook_log: &str, dump_name: &str) -> Option<CrashBlock> {
    let lines: Vec<&str> = hook_log.lines().collect();
    let dump_at = lines.iter().position(|line| {
        let msg = hook_message(line);
        msg.starts_with(CRASH_DUMP_MARK) && msg.contains(dump_name)
    })?;
    let detail = lines[..dump_at].iter().rev().find_map(|line| {
        let msg = hook_message(line);
        (msg.starts_with(CRASH_MARK) && !msg.starts_with(CRASH_CONTINUED))
            .then(|| msg[CRASH_MARK.len()..].to_owned())
    });
    let dumped_secs = hook_line_secs(lines[dump_at]);
    let mut kept_running = false;
    for line in &lines[dump_at + 1..] {
        let msg = hook_message(line);
        if msg.starts_with(HOOK_SESSION_START) {
            break;
        }
        if msg.starts_with(CRASH_MARK) {
            continue;
        }
        if let (Some(dumped), Some(now)) = (dumped_secs, hook_line_secs(line))
            && now - dumped >= KEPT_RUNNING_SECS
        {
            kept_running = true;
            break;
        }
    }
    Some(CrashBlock {
        detail,
        kept_running,
    })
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
