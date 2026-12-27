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
//! - the newest launch started no game that could be noted: the one before it
//!   isn't "the last game" any more, so its note goes when a launch starts;
//! - another game ran from the same folder between the launch and the close
//!   (one the user had open, or started while HLAE was held up), so the lines
//!   may be its;
//! - the game closed while no Studio watched it, so a later game may have
//!   written after it;
//! - the bytes just before a noted place aren't the ones that were there,
//!   so the file has been deleted and written afresh.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::messages::problem_report as msg;
use crate::shared::paths::console_log_path;
use crate::sys::launched_game::same_game;
use crate::sys::process::{GameProcess, games, games_in, refresh, running_games, snapshot};
use crate::sys::studio_pipe::{instance_name, pipe_on_command_line};

/// How often the watch looks at the game and the log.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// How often it looks until the launch's game shows: a game can crash within
/// a second or two of starting.
const LOOK_FOR_GAME_EVERY: Duration = Duration::from_millis(500);

/// How many looks in a row another game may keep its command line and folder
/// to itself before the watch gives up on telling whose it is. Until the
/// launch's own game is found there is no such limit but [`GAME_START_WAIT`]:
/// HLAE starts the game paused, and Windows may not say who started it until
/// it runs.
const UNREAD_LOOKS: u32 = 10;

/// How long a launch has to start its game before the watch gives up. HLAE
/// starts it within seconds; a Steam or antivirus prompt can hold it.
const GAME_START_WAIT: Duration = Duration::from_secs(180);

/// How many bytes before a noted place are compared later, to tell that the
/// file is still the one it was noted in.
const PRINT_BYTES: u64 = 4096;

/// This Studio's newest launch. Only its watch may write the mark: the watch
/// of a launch that failed must never take the next launch's game for its
/// own, with whatever was played in between.
struct Newest {
    /// Counts the launches; 0 before the first.
    launch: u64,
    /// The game its watch is on, until the watch has noted its end.
    watched: Option<GameProcess>,
}

static NEWEST: Mutex<Newest> = Mutex::new(Newest {
    launch: 0,
    watched: None,
});

fn newest() -> MutexGuard<'static, Newest> {
    lock_recover::lock_or_recover(&NEWEST)
}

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

impl From<GameProcess> for MarkedGame {
    fn from(game: GameProcess) -> Self {
        Self {
            pid: game.pid,
            started: game.started,
        }
    }
}

impl From<MarkedGame> for GameProcess {
    fn from(game: MarkedGame) -> Self {
        Self {
            pid: game.pid,
            started: game.started,
        }
    }
}

fn is_among(game: &GameProcess, games: &[GameProcess]) -> bool {
    games.iter().any(|g| same_game(g, game))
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
    let game = mark.game.into();
    let ends_now = mark.end.is_none() && (is_watched(&game) || is_among(&game, &games()));
    part_of(&mark, ends_now, now_unix_secs())
}

/// Whose a running game is, for a launch from the folder its log is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// Started by this Studio.
    ThisStudio,
    /// Started some other way from the same folder: it writes to the same log.
    SomeoneElse,
    /// Runs from another folder, so it has a log of its own.
    OtherFolder,
    /// Windows doesn't say (yet).
    Unread,
}

/// Why a launch's lines can't be told from another game's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GaveUp {
    OtherGame,
    Unread,
    NoGame,
}

impl GaveUp {
    fn text(self) -> &'static str {
        match self {
            Self::OtherGame => msg::CONSOLE_LOG_OTHER_GAME,
            Self::Unread => msg::CONSOLE_LOG_GAME_UNREAD,
            Self::NoGame => msg::CONSOLE_LOG_NO_GAME,
        }
    }
}

/// A launch being watched: from before its game starts until it has closed.
struct Watch {
    log: PathBuf,
    start: Place,
    game: Option<GameProcess>,
    /// Games from other folders, known not to matter.
    elsewhere: Vec<GameProcess>,
    /// The new games Windows didn't say enough about at the last look.
    unread: Vec<GameProcess>,
    /// For how many looks in a row there were any.
    unread_looks: u32,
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
    /// The launch's lines can't be told from another game's.
    GaveUp(GaveUp),
}

impl Watch {
    /// A watch on a launch about to happen, or why there is none: a game
    /// already running (`before`) may write to the same log.
    fn new(
        log: PathBuf,
        before: Vec<GameProcess>,
        owner: &dyn Fn(u32) -> Owner,
    ) -> std::io::Result<Result<Self, GaveUp>> {
        for game in &before {
            match owner(game.pid) {
                Owner::OtherFolder => {}
                Owner::Unread => return Ok(Err(GaveUp::Unread)),
                Owner::ThisStudio | Owner::SomeoneElse => return Ok(Err(GaveUp::OtherGame)),
            }
        }
        let start = Place::end_of(&log)?;
        Ok(Ok(Self {
            len: start.at,
            log,
            start,
            game: None,
            elsewhere: before,
            unread: Vec::new(),
            unread_looks: 0,
        }))
    }

    /// The watch on `mark`'s game again, after Studio closed and opened.
    fn resumed(mark: ConsoleMark) -> Self {
        Self {
            len: mark.start.at,
            log: mark.log,
            start: mark.start,
            game: Some(mark.game.into()),
            elsewhere: Vec::new(),
            unread: Vec::new(),
            unread_looks: 0,
        }
    }

    fn mark(&self, game: GameProcess, end: Option<Place>) -> ConsoleMark {
        ConsoleMark {
            log: self.log.clone(),
            game: game.into(),
            start: self.start.clone(),
            closed_unix_secs: end.is_some().then(now_unix_secs),
            end,
        }
    }

    /// The launch's game among `games` when it is a new one, or why the watch
    /// gives up. `Err(None)`: ask again at the next look.
    fn sort_new_games(
        &mut self,
        games: &[GameProcess],
        owner: &dyn Fn(u32) -> Owner,
    ) -> Result<Option<GameProcess>, Option<GaveUp>> {
        let mut found = None;
        let mut unread = Vec::new();
        for game in games {
            let is_known = self.game.is_some_and(|ours| same_game(&ours, game))
                || is_among(game, &self.elsewhere);
            if is_known {
                continue;
            }
            match owner(game.pid) {
                Owner::OtherFolder => self.elsewhere.push(*game),
                Owner::ThisStudio if self.game.is_none() && found.is_none() => found = Some(*game),
                Owner::ThisStudio | Owner::SomeoneElse => return Err(Some(GaveUp::OtherGame)),
                Owner::Unread => unread.push(*game),
            }
        }
        // One gone before Windows said whose it was: it may have written.
        if self.unread.iter().any(|was| !is_among(was, games)) {
            return Err(Some(GaveUp::Unread));
        }
        self.unread = unread;
        if self.unread.is_empty() {
            self.unread_looks = 0;
            return Ok(found);
        }
        self.unread_looks += 1;
        if self.game.is_some() && self.unread_looks >= UNREAD_LOOKS {
            return Err(Some(GaveUp::Unread));
        }
        Err(None)
    }

    /// Looks once at `games`, the ones running now.
    fn look(&mut self, games: &[GameProcess], owner: &dyn Fn(u32) -> Owner) -> Look {
        let found = match self.sort_new_games(games, owner) {
            Ok(found) => found,
            // Ours is gone and a game not known yet may be writing already.
            Err(None) if self.game.is_some_and(|ours| !is_among(&ours, games)) => {
                return Look::GaveUp(GaveUp::Unread);
            }
            Err(None) => return Look::Same,
            Err(Some(why)) => return Look::GaveUp(why),
        };
        let Some(game) = self.game else {
            self.game = found;
            return found.map_or(Look::Same, |new| Look::Started(self.mark(new, None)));
        };
        let len = std::fs::metadata(&self.log).map_or(0, |m| m.len());
        // Shorter than a moment ago: the file was deleted (Auto-clear Logs)
        // while the game went on, which then writes a new one from its start.
        let started_over = len < self.len;
        self.len = len;
        if started_over {
            self.start = Place::file_start();
        }
        if !is_among(&game, games) {
            return Look::Closed(self.mark(game, Place::end_of(&self.log).ok()));
        }
        if started_over {
            Look::StartedOver(self.mark(game, None))
        } else {
            Look::Same
        }
    }
}

/// Whose the game with `pid` is, for one started from `root`: by the pipe
/// name this Studio puts on the command line of every game it starts.
fn owner_of(pid: u32, root: &Path) -> Owner {
    let Some(game) = running_games().into_iter().find(|g| g.pid == pid) else {
        return Owner::Unread;
    };
    let Some(exe) = game.exe.as_deref().filter(|_| !game.cmd.is_empty()) else {
        return Owner::Unread;
    };
    if !is_same_folder(Path::new(exe).parent(), root) {
        return Owner::OtherFolder;
    }
    match pipe_on_command_line(&game.cmd) {
        Some(name) if name.eq_ignore_ascii_case(&instance_name()) => Owner::ThisStudio,
        _ => Owner::SomeoneElse,
    }
}

/// Whether two paths lead to one folder, links followed. A folder that can't
/// be read counts as the same one: the safe answer for [`owner_of`].
fn is_same_folder(a: Option<&Path>, b: &Path) -> bool {
    match (a.map(std::fs::canonicalize), std::fs::canonicalize(b)) {
        (Some(Ok(a)), Ok(b)) => a == b,
        _ => true,
    }
}

fn is_watched(game: &GameProcess) -> bool {
    newest().watched.is_some_and(|w| same_game(&w, game))
}

/// Watches launch number `launch` until its game has closed, it gives up, or
/// a newer launch takes over.
fn watch(mut watch: Watch, launch: u64, mark_path: &Path) {
    let since = Instant::now();
    let root = watch.log.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut sys = snapshot();
    loop {
        let mut look = watch.look(&games_in(&sys), &|pid| owner_of(pid, &root));
        if watch.game.is_none() && look == Look::Same && since.elapsed() > GAME_START_WAIT {
            look = Look::GaveUp(if !watch.unread.is_empty() {
                GaveUp::Unread
            } else {
                GaveUp::NoGame
            });
        }
        let is_over = matches!(look, Look::Closed(_) | Look::GaveUp(_));
        let mut newest = newest();
        if newest.launch != launch {
            return;
        }
        write_down(look, &mut newest, mark_path);
        drop(newest);
        if is_over {
            return;
        }
        std::thread::sleep(if watch.game.is_none() {
            LOOK_FOR_GAME_EVERY
        } else {
            LOOK_EVERY
        });
        refresh(&mut sys);
    }
}

/// Keeps the mark on disk to what `look` found, for the newest launch.
fn write_down(look: Look, newest: &mut Newest, mark_path: &Path) {
    match look {
        Look::Same => {}
        Look::Started(mark) => {
            newest.watched = Some(mark.game.into());
            save_or_log(mark_path, &mark);
        }
        Look::StartedOver(mark) => {
            save_if_still_last(mark_path, &mark);
        }
        Look::Closed(mark) => {
            newest.watched = None;
            if save_if_still_last(mark_path, &mark) {
                let bytes = mark
                    .end
                    .as_ref()
                    .map(|end| end.at.saturating_sub(mark.start.at));
                crate::log_markdown(&msg::console_log_noted(bytes));
            }
        }
        Look::GaveUp(why) => {
            // Its own mark only: another Studio may have saved one since.
            let ours = newest.watched.take();
            if let (Some(ours), Some(saved)) = (ours, load_mark(mark_path))
                && same_game(&ours, &saved.game.into())
            {
                forget_mark(mark_path);
            }
            crate::log_markdown(&msg::console_log_not_offered(why.text()));
        }
    }
}

/// Saves `mark` unless a game started since has the file's one place. Says
/// whether it did.
fn save_if_still_last(path: &Path, mark: &ConsoleMark) -> bool {
    load_mark(path).is_some_and(|saved| same_game(&saved.game.into(), &mark.game.into()))
        && save_or_log(path, mark)
}

fn save_or_log(path: &Path, mark: &ConsoleMark) -> bool {
    let saved = save_mark(path, mark);
    if let Err(e) = &saved {
        // An older mark left in its place would be offered as this one.
        forget_mark(path);
        crate::log_markdown(&msg::console_log_not_offered(e));
    }
    saved.is_ok()
}

fn forget_mark(path: &Path) {
    if let Err(e) = std::fs::remove_file(path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        crate::log_markdown(&msg::cant_forget_console_log(path.display(), e));
    }
}

fn start_watch(on: Watch, launch: u64) {
    let started = std::thread::Builder::new()
        .name("console_log_mark".into())
        .spawn(move || watch(on, launch, &mark_path()));
    if let Err(e) = started {
        crate::log_markdown(&msg::console_log_not_offered(e));
    }
}

/// Notes where the console log beside `game_exe` ends, and watches the game
/// that is about to start. The game before it is no longer the last one, so
/// its mark goes. Call it just before every launch of the game; a batch that
/// runs in a game already open belongs to that game's launch.
pub fn note_launch(game_exe: &Path) {
    let launch = {
        let mut newest = newest();
        newest.launch += 1;
        newest.watched = None;
        forget_mark(&mark_path());
        newest.launch
    };
    let Some(root) = game_exe.parent() else {
        return;
    };
    match Watch::new(console_log_path(root), games(), &|pid| owner_of(pid, root)) {
        Ok(Ok(on)) => start_watch(on, launch),
        Ok(Err(why)) => crate::log_markdown(&msg::console_log_not_offered(why.text())),
        Err(e) => crate::log_markdown(&msg::console_log_not_offered(e)),
    }
}

/// Call once when Studio starts: goes on watching a game that a Studio which
/// has closed since started, when it still runs.
pub fn resume_watch() {
    let mut newest = newest();
    // A launch since Studio started has the mark's one place.
    if newest.launch != 0 {
        return;
    }
    let Some(mark) = load_mark(&mark_path()).filter(|mark| mark.end.is_none()) else {
        return;
    };
    let game = mark.game.into();
    if is_among(&game, &games()) {
        newest.launch += 1;
        newest.watched = Some(game);
        start_watch(Watch::resumed(mark), newest.launch);
    }
}

#[cfg(test)]
#[path = "console_log_tests.rs"]
mod tests;
