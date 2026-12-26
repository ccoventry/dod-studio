//! Which part of the game's console log a report may attach (#2147): what
//! the last game Studio started wrote.
//!
//! The engine appends to one `qconsole.log` for good, so the file can hold
//! months of games, online ones Studio never started among them, with their
//! chat and server passwords. So each launch notes where the file ended
//! before its game started ([`ConsoleMark`]), and a thread that watches the
//! game notes where the file ended when the game closed. A report takes what
//! is between the two, and nothing at all when it can't tell:
//!
//! - no launch was noted (the game was started before this Studio version);
//! - the game closed while no Studio watched it, so a later game may have
//!   written after it;
//! - the bytes just before a noted place aren't the ones that were there,
//!   so the file has been deleted and written afresh.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::messages::problem_report as msg;
use crate::shared::paths::console_log_path;
use crate::sys::process::{GameProcess, games, running_games};
use crate::sys::studio_pipe::{instance_name, pipe_on_command_line};

/// How often the watch looks at the game and the log.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// How long a launch has to start its game before the watch gives up. HLAE
/// starts it within seconds; a Steam or antivirus prompt can hold it.
const GAME_START_WAIT: Duration = Duration::from_secs(180);

/// How many bytes before a noted place are compared later, to tell that the
/// file is still the one it was noted in.
const PRINT_BYTES: u64 = 4096;

/// The game this Studio's newest watch is on, until it has noted its end.
static WATCHED: Mutex<Option<MarkedGame>> = Mutex::new(None);

/// A place in the console log: how long the file was, and the SHA-256 of the
/// last [`PRINT_BYTES`] before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    at: u64,
    print: String,
}

impl Place {
    /// The start of a file that is empty or not there yet.
    fn file_start() -> Self {
        Self {
            at: 0,
            print: print_of(&[]),
        }
    }

    /// The end of the file at `log` now; its start when there is no file.
    fn end_of(log: &Path) -> std::io::Result<Self> {
        let mut file = match std::fs::File::open(log) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::file_start()),
            Err(e) => return Err(e),
        };
        let at = file.metadata()?.len();
        Ok(Self {
            at,
            print: print_before(&mut file, at)?,
        })
    }

    /// Whether the file at `log` still holds the bytes this was noted after.
    fn is_in(&self, log: &Path) -> bool {
        std::fs::File::open(log)
            .and_then(|mut file| print_before(&mut file, self.at))
            .is_ok_and(|print| print == self.print)
    }
}

/// The SHA-256 of `bytes` in hex.
fn print_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// [`print_of`] the last [`PRINT_BYTES`] of `file` before `at`. Fails when
/// the file is shorter than `at`.
fn print_before(file: &mut std::fs::File, at: u64) -> std::io::Result<String> {
    let len = at.min(PRINT_BYTES);
    file.seek(SeekFrom::Start(at - len))?;
    let mut bytes = vec![0; usize::try_from(len).unwrap_or(0)];
    file.read_exact(&mut bytes)?;
    Ok(print_of(&bytes))
}

/// The process a mark is about, to tell it from a later one with its pid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct MarkedGame {
    pid: u32,
    started: u64,
}

impl MarkedGame {
    fn of(game: GameProcess) -> Self {
        Self {
            pid: game.pid,
            started: game.started,
        }
    }

    fn is_in(self, games: &[GameProcess]) -> bool {
        games.iter().any(|&g| Self::of(g) == self)
    }
}

/// Where the last game Studio started wrote in its console log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ConsoleMark {
    log: PathBuf,
    game: MarkedGame,
    /// Where the log ended before the game started.
    start: Place,
    /// Where it ended when the game closed; `None` while the game runs, and
    /// for good when no Studio saw it close.
    #[serde(default)]
    end: Option<Place>,
    /// When it closed, in Unix seconds.
    #[serde(default)]
    closed_unix_secs: Option<i64>,
}

/// The part of a console log that a report may attach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsolePart {
    pub path: PathBuf,
    /// The byte the game's first line starts at.
    pub from: u64,
    /// The byte after its last one.
    pub to: u64,
    /// When the game closed, or now while it runs, in Unix seconds. Not the
    /// file's own date: a later game may have written to it since.
    pub written_unix_secs: i64,
}

fn now_unix_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

/// `%APPDATA%\dod-studio\reports\console_log.json`: the last launch's mark.
fn mark_path() -> PathBuf {
    super::reports_dir().join("console_log.json")
}

fn load_mark(path: &Path) -> Option<ConsoleMark> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Writes `mark` to `path` by way of a `.part` file, so a write cut off part
/// way leaves the old one whole.
fn save_mark(path: &Path, mark: &ConsoleMark) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(mark).map_err(std::io::Error::other)?;
    let part = path.with_extension("json.part");
    std::fs::write(&part, text)?;
    std::fs::rename(&part, path)
}

/// The part `mark`'s game wrote, or `None` when that can't be told (see the
/// module's comment) or it wrote nothing. `ends_now` says that a game with no
/// end noted still runs, or closed so lately that its watch hasn't noted it.
fn part_of(mark: &ConsoleMark, ends_now: bool, now: i64) -> Option<ConsolePart> {
    if !mark.start.is_in(&mark.log) {
        return None;
    }
    let to = match &mark.end {
        Some(end) => end.is_in(&mark.log).then_some(end.at)?,
        None => {
            let len = std::fs::metadata(&mark.log).ok()?.len();
            ends_now.then_some(len)?
        }
    };
    (to > mark.start.at).then(|| ConsolePart {
        path: mark.log.clone(),
        from: mark.start.at,
        to,
        written_unix_secs: mark.closed_unix_secs.unwrap_or(now),
    })
}

/// The part of the console log that the last game Studio started wrote, or
/// `None` when there is none or it can't be told.
pub fn last_game_part() -> Option<ConsolePart> {
    let mark = load_mark(&mark_path())?;
    // The process list is read only when the answer hangs on it.
    let ends_now = mark.end.is_none() && (is_watched(mark.game) || mark.game.is_in(&games()));
    part_of(&mark, ends_now, now_unix_secs())
}

/// A launch being watched: from before its game starts until it has closed.
struct Watch {
    log: PathBuf,
    start: Place,
    /// The games running before the launch.
    before: Vec<GameProcess>,
    game: Option<MarkedGame>,
    /// The log's length at the last look.
    len: u64,
}

/// What a look at the games found.
#[derive(Debug, PartialEq, Eq)]
enum Look {
    /// Nothing to write down.
    Same,
    /// The launch's game is running: its mark.
    Started(ConsoleMark),
    /// The log was deleted and starts over: the mark from its new start.
    StartedOver(ConsoleMark),
    /// The game has closed: the mark with its end.
    Closed(ConsoleMark),
}

impl Watch {
    fn new(log: PathBuf, before: Vec<GameProcess>) -> std::io::Result<Self> {
        let start = Place::end_of(&log)?;
        Ok(Self {
            len: start.at,
            log,
            start,
            before,
            game: None,
        })
    }

    /// The watch on `mark`'s game again, after Studio closed and opened.
    fn resumed(mark: ConsoleMark) -> Self {
        Self {
            len: mark.start.at,
            log: mark.log,
            start: mark.start,
            before: Vec::new(),
            game: Some(mark.game),
        }
    }

    fn mark(&self, game: MarkedGame, end: Option<Place>) -> ConsoleMark {
        ConsoleMark {
            log: self.log.clone(),
            game,
            start: self.start.clone(),
            closed_unix_secs: end.is_some().then(now_unix_secs),
            end,
        }
    }

    /// Looks once at `games`, the ones running now. `is_ours` says whether a
    /// new one is this launch's.
    fn look(&mut self, games: &[GameProcess], is_ours: &dyn Fn(u32) -> bool) -> Look {
        let Some(game) = self.game else {
            let Some(&new) = games
                .iter()
                .find(|g| !self.before.contains(g) && is_ours(g.pid))
            else {
                return Look::Same;
            };
            let game = MarkedGame::of(new);
            self.game = Some(game);
            return Look::Started(self.mark(game, None));
        };
        let len = std::fs::metadata(&self.log).map_or(0, |m| m.len());
        // Shorter than a moment ago: the file was deleted (Auto-clear Logs)
        // while the game went on, which then writes a new one from its start.
        let started_over = len < self.len;
        self.len = len;
        if started_over {
            self.start = Place::file_start();
        }
        if !game.is_in(games) {
            return Look::Closed(self.mark(game, Place::end_of(&self.log).ok()));
        }
        if started_over {
            Look::StartedOver(self.mark(game, None))
        } else {
            Look::Same
        }
    }
}

/// Whether the game with `pid` was started by this Studio, by the pipe name
/// on its command line.
fn is_this_studios(pid: u32) -> bool {
    running_games()
        .iter()
        .find(|g| g.pid == pid)
        .and_then(|g| pipe_on_command_line(&g.cmd))
        .is_some_and(|name| name.eq_ignore_ascii_case(&instance_name()))
}

fn is_watched(game: MarkedGame) -> bool {
    *lock_recover::lock_or_recover(&WATCHED) == Some(game)
}

/// Watches until the game has closed, or until [`GAME_START_WAIT`] with none
/// started; then the launch before keeps its mark.
fn watch(mut watch: Watch, mark_path: &Path) {
    let since = Instant::now();
    loop {
        match watch.look(&games(), &is_this_studios) {
            Look::Same => {}
            Look::Started(mark) => {
                *lock_recover::lock_or_recover(&WATCHED) = Some(mark.game);
                save_or_log(mark_path, &mark);
            }
            Look::StartedOver(mark) => save_if_still_last(mark_path, &mark),
            Look::Closed(mark) => {
                save_if_still_last(mark_path, &mark);
                let mut watched = lock_recover::lock_or_recover(&WATCHED);
                if *watched == Some(mark.game) {
                    *watched = None;
                }
                return;
            }
        }
        if watch.game.is_none() && since.elapsed() > GAME_START_WAIT {
            return;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Saves `mark` unless a game started since has the file's one place.
fn save_if_still_last(path: &Path, mark: &ConsoleMark) {
    if load_mark(path).is_some_and(|saved| saved.game == mark.game) {
        save_or_log(path, mark);
    }
}

fn save_or_log(path: &Path, mark: &ConsoleMark) {
    if let Err(e) = save_mark(path, mark) {
        crate::log_markdown(&msg::cant_note_console_log(path.display(), e));
    }
}

fn start_watch(on: Watch) {
    let started = std::thread::Builder::new()
        .name("console_log_mark".into())
        .spawn(move || watch(on, &mark_path()));
    if let Err(e) = started {
        crate::log_markdown(&msg::cant_note_console_log("qconsole.log", e));
    }
}

/// Notes where the console log beside `game_exe` ends, and watches the game
/// that is about to start. Call it just before every launch of the game;
/// a batch that runs in a game already open belongs to that game's launch.
pub fn note_launch(game_exe: &Path) {
    let Some(root) = game_exe.parent() else {
        return;
    };
    match Watch::new(console_log_path(root), games()) {
        Ok(on) => start_watch(on),
        Err(e) => crate::log_markdown(&msg::cant_note_console_log("qconsole.log", e)),
    }
}

/// Call once when Studio starts: goes on watching a game that a Studio which
/// has closed since started, when it still runs.
pub fn resume_watch() {
    if let Some(mark) = load_mark(&mark_path())
        && mark.end.is_none()
        && mark.game.is_in(&games())
    {
        *lock_recover::lock_or_recover(&WATCHED) = Some(mark.game);
        start_watch(Watch::resumed(mark));
    }
}

#[cfg(test)]
#[path = "console_log_tests.rs"]
mod tests;
