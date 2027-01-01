//! Asking DoD Studio to review the demo the game has loaded (#1142).
//!
//! The DoD Studio window's Review tab has **From the start** and **From
//! here** while no review runs (`ds_demo_review ask start` / `ask here`).
//! Each sends DoD Studio a request over its game pipe (`studio_pipe`,
//! `native::sys::game_review_requests` on Studio's side): the loaded demo's
//! full path, and for From here the demo player's clock now. Studio reviews
//! that demo as its Review highlights button would, scanning it first if
//! needed, and sends `ds_demo_review start` back over the command pipe as it
//! always does; meanwhile it answers on the request's connection with what
//! it is doing (`progress <text>`), then `done` or `failed <why>`, which the
//! tab shows ([`status`]).
//!
//! The request runs on a thread of its own: Studio may take a while
//! (scanning, or starting the review), and the game's thread never waits on
//! a pipe. The buttons are greyed while nothing serves the pipe (DoD Studio
//! isn't running), looked up at most once a second while the tab shows
//! ([`studio_running`]), and while a demo loads ([`IdleFacts`], #1400).
//! The `ask` subcommand ([`ask_command`]) and a wait for the demo to load
//! ([`poll_waiting_ask`]) live here too.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the pipe is 32-bit only in practice")
)]

use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Where the review starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Start {
    /// The demo's first highlight.
    First,
    /// The first highlight whose first kill is at or after this time on the
    /// demo player's clock.
    At(f64),
}

/// The line Studio reads: `review start <path>` or `review at <seconds>
/// <path>` (`native::sys::game_review_requests::parse_request`).
pub(crate) fn request_line(demo: &Path, start: Start) -> String {
    let path = demo.to_string_lossy();
    match start {
        Start::First => format!("review start {path}\n"),
        Start::At(seconds) => format!("review at {seconds:.3} {path}\n"),
    }
}

/// The loaded demo's full path for Studio: the file the game opened
/// (`demo_locate::playing`, which may be in `dod_addon`, #1474) with `..`
/// worked out (`viewdemo "../../demos/a"` names `<Steam>\demos\a.dem`).
pub(crate) fn demo_path(opened: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in opened.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The file an ask names for the demo `name`, from where the game opened
/// it (`opened`), or why it isn't asked: with no file found, Studio would
/// be asked to review one that isn't there (#1474).
pub(crate) fn ask_target(
    opened: Option<std::path::PathBuf>,
    name: &str,
) -> Result<std::path::PathBuf, String> {
    match opened {
        Some(opened) => Ok(demo_path(&opened)),
        None => Err(not_found(name)),
    }
}

/// What an ask says when [`ask_target`] finds no file.
fn not_found(name: &str) -> String {
    format!("can't find {name} in the game's folders, so DoD Studio isn't asked")
}

/// What the last request is doing, or how the last review ended on its own
/// (#1994), for the Review tab.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Status {
    /// Nothing asked, or the review it asked for has started.
    Idle,
    /// Asked; Studio's latest word on it.
    Asking(String),
    /// Studio sent the review, at this time; the game starts it in a moment.
    Sent(Instant),
    /// Studio answered the request with this failure.
    Failed(String),
    /// The game never asked: an ask waiting for its demo gave up, for this
    /// reason. Studio wasn't part of it, so the tab doesn't blame it.
    NotAsked(String),
    /// The last review ended on its own; the tab's line says why until the
    /// next ask or review (#1994: its demo took too long to load).
    ReviewEnded(&'static str),
}

/// What `send` and `wait_for_demo` answer while a request is on its way.
const STILL_WORKING: &str = "DoD Studio is still working on the last request";

static STATUS: RwLock<Status> = RwLock::new(Status::Idle);

/// Bumped by every `ds_demo_review start`. Studio's `done` can reach the
/// request's thread after the game has already run the `start` it announced
/// (the command pipe and this one race), so a request that ends after a start
/// ends idle instead of saying the review is on its way ([`settled`]).
static STARTS: AtomicU32 = AtomicU32::new(0);

/// How long a sent review keeps the buttons greyed: the game runs Studio's
/// `start` within a frame or two, so one that hasn't come by then was lost,
/// and the buttons may ask again.
const SENT_GRACE: Duration = Duration::from_secs(10);

/// What the Review tab says about the last request.
pub(crate) fn status() -> Status {
    shown(STATUS.try_read().map_or(Status::Idle, |s| s.clone()))
}

/// `status` as the tab shows it: a sent review that never started, past
/// [`SENT_GRACE`], is idle again.
fn shown(status: Status) -> Status {
    match status {
        Status::Sent(at) if at.elapsed() >= SENT_GRACE => Status::Idle,
        other => other,
    }
}

fn set_status(status: Status) {
    if let Ok(mut s) = STATUS.write() {
        *s = status;
    }
}

/// The review started (or a queue failed to): whatever the last request said
/// is done with.
pub(crate) fn review_started() {
    if let Ok(mut s) = STATUS.write() {
        STARTS.fetch_add(1, Ordering::Relaxed);
        *s = Status::Idle;
    }
}

/// The status a request ends on: idle when a review started while it was on
/// its way (`started`), since its `done` then announces one already running.
fn settled(end: Status, started: bool) -> Status {
    if started { Status::Idle } else { end }
}

/// Sets the request's last status, against the [`STARTS`] it saw when sent;
/// under the status lock, so a start can't slip between the check and the set.
fn set_end(end: Status, starts_then: u32) {
    if let Ok(mut s) = STATUS.write() {
        *s = settled(end, STARTS.load(Ordering::Relaxed) != starts_then);
    }
}

/// Whether a request is on its way, so a second click doesn't send another.
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// How often [`studio_running`] looks again.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// When it last looked, as milliseconds since [`epoch`], and what it saw.
static LOOKED_MS: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

fn epoch() -> Instant {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// Whether DoD Studio serves its game pipe, as last seen: looked up again
/// when the last look is over [`LOOK_EVERY`] old. The look is
/// `WaitNamedPipeW` with a 1 ms wait, which returns at once whether the pipe
/// exists or not (Studio always keeps an instance listening).
pub(crate) fn studio_running() -> bool {
    let now = epoch().elapsed().as_millis() as u64 + 1;
    let last = LOOKED_MS.load(Ordering::Relaxed);
    if last == 0 || now.saturating_sub(last) >= LOOK_EVERY.as_millis() as u64 {
        LOOKED_MS.store(now, Ordering::Relaxed);
        RUNNING.store(crate::studio_pipe::studio_serves(), Ordering::Relaxed);
    }
    RUNNING.load(Ordering::Relaxed)
}

/// One line of Studio's answer.
#[derive(Debug, PartialEq)]
enum Reply {
    Progress(String),
    Done,
    Failed(String),
    /// Anything else, ignored, so a later Studio can add lines.
    Other,
}

fn parse_reply(line: &str) -> Reply {
    let line = line.trim_end_matches('\r');
    if let Some(text) = line.strip_prefix("progress ") {
        Reply::Progress(text.to_string())
    } else if line == "done" {
        Reply::Done
    } else if let Some(why) = line.strip_prefix("failed ") {
        Reply::Failed(why.to_string())
    } else {
        Reply::Other
    }
}

/// Sends the request for `demo` from `start` on a thread of its own, and
/// follows Studio's answer into [`status`]. Says why instead when one is
/// already on its way.
pub(crate) fn send(demo: PathBuf, start: Start) -> Result<(), String> {
    if IN_FLIGHT.swap(true, Ordering::AcqRel) {
        return Err(STILL_WORKING.to_string());
    }
    set_status(Status::Asking("Asking DoD Studio...".to_string()));
    let line = request_line(&demo, start);
    let starts_then = STARTS.load(Ordering::Relaxed);
    let spawned = std::thread::Builder::new()
        .name("review-ask".into())
        .spawn(move || {
            let end = ask(&line);
            log(&format!("{end:?}"));
            set_end(end, starts_then);
            IN_FLIGHT.store(false, Ordering::Release);
        });
    if let Err(e) = spawned {
        IN_FLIGHT.store(false, Ordering::Release);
        set_status(Status::Idle);
        return Err(format!("could not start asking DoD Studio: {e}"));
    }
    Ok(())
}

/// The demo player as an ask waiting for it sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DemoNow {
    /// A demo is in the player and read.
    Playing,
    /// A demo is still being read.
    Loading,
    /// No demo.
    Absent,
}

/// What an ask waiting for its demo does this frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WaitStep {
    Ask,
    Wait,
    GiveUp(String),
}

/// How long an ask waits for its demo to load: as long as the review waits
/// for one it loads itself.
const WAIT_FOR_DEMO: Duration = crate::review_load::LOAD_TIMEOUT;

/// The ask waiting for the demo to finish loading: 0 for none, 1 for
/// [`Start::First`], 2 for [`Start::At`] the time in [`WAITING_AT_BITS`]. An
/// atomic, since the review's poll looks every frame.
static WAITING: AtomicU8 = AtomicU8::new(0);
/// The clock time of a waiting From here, as `f64` bits: taken when it was
/// asked, since the demo plays while it still loads and the clock moves on
/// meanwhile.
static WAITING_AT_BITS: AtomicU64 = AtomicU64::new(0);
/// When it started waiting, as milliseconds since [`epoch`].
static WAITING_SINCE_MS: AtomicU64 = AtomicU64::new(0);

/// What a waiting ask does with the demo as it is, `waited` after it was
/// asked (#1152's follow-up: an ask sent while the demo still loaded was
/// answered "no demo is playing").
pub(crate) fn wait_step(demo: DemoNow, waited: Duration) -> WaitStep {
    match demo {
        DemoNow::Playing => WaitStep::Ask,
        DemoNow::Loading if waited < WAIT_FOR_DEMO => WaitStep::Wait,
        DemoNow::Loading => {
            WaitStep::GiveUp("the demo did not finish loading in three minutes".to_string())
        }
        DemoNow::Absent => WaitStep::GiveUp("the demo stopped loading".to_string()),
    }
}

/// Asks once the loading demo plays; the tab says so meanwhile, with its
/// buttons greyed. Refused, as [`send`] refuses, while a request is on its
/// way: its end would overwrite the wait's status and ungrey the buttons
/// with the wait still pending. A request's thread sets its end before it
/// clears [`IN_FLIGHT`], so once that is clear, no end can come later.
pub(crate) fn wait_for_demo(start: Start) -> Result<(), String> {
    if IN_FLIGHT.load(Ordering::Acquire) {
        return Err(STILL_WORKING.to_string());
    }
    WAITING_SINCE_MS.store(epoch().elapsed().as_millis() as u64, Ordering::Relaxed);
    let mode = match start {
        Start::First => 1,
        Start::At(seconds) => {
            WAITING_AT_BITS.store(seconds.to_bits(), Ordering::Relaxed);
            2
        }
    };
    WAITING.store(mode, Ordering::Release);
    set_status(Status::Asking(
        "Waiting for the demo to load, then asking DoD Studio...".to_string(),
    ));
    Ok(())
}

/// The ask waiting for its demo, and how long it has waited.
pub(crate) fn waiting() -> Option<(Start, Duration)> {
    let start = match WAITING.load(Ordering::Acquire) {
        1 => Start::First,
        2 => Start::At(f64::from_bits(WAITING_AT_BITS.load(Ordering::Relaxed))),
        _ => return None,
    };
    let since = WAITING_SINCE_MS.load(Ordering::Relaxed);
    let now = epoch().elapsed().as_millis() as u64;
    Some((start, Duration::from_millis(now.saturating_sub(since))))
}

/// A review ended on its own: the idle Review tab says `why` (one line)
/// until the next ask or review (#1994).
pub(crate) fn review_ended(why: &'static str) {
    set_status(Status::ReviewEnded(why));
}

/// Ends the wait: `why` it gave up, or none when it asks now or a review
/// started meanwhile.
pub(crate) fn stop_waiting(why: Option<String>) {
    WAITING.store(0, Ordering::Release);
    set_status(why.map_or(Status::Idle, Status::NotAsked));
}

/// To the hook's log only: this runs off the game's thread, where the
/// console can't be printed to.
fn log(line: &str) {
    // Safety: `report` only appends to the log file.
    unsafe { crate::debug::report(&format!("review ask: {line}")) };
}

/// One request, start to end: the status it ends on.
fn ask(line: &str) -> Status {
    use std::io::{BufRead, BufReader, Write};
    let Ok(mut pipe) = crate::studio_pipe::connect() else {
        return Status::Failed("DoD Studio isn't running".to_string());
    };
    if let Err(e) = pipe.write_all(line.as_bytes()) {
        return Status::Failed(format!("could not ask DoD Studio: {e}"));
    }
    for line in BufReader::new(pipe).lines() {
        let Ok(line) = line else { break };
        match parse_reply(&line) {
            Reply::Progress(text) => {
                log(&format!("DoD Studio: {text}"));
                set_status(Status::Asking(text));
            }
            Reply::Done => return Status::Sent(Instant::now()),
            Reply::Failed(why) => return Status::Failed(why),
            Reply::Other => {}
        }
    }
    Status::Failed("DoD Studio stopped answering".to_string())
}

/// The Review tab's text with no review running.
pub(crate) const IDLE_HEADING: &str = "No review running.";

/// The Review tab's two buttons that start a review of the demo playing
/// (#1142), in `ui/Review.res`.
pub(crate) const START_BUTTONS: [&str; 2] = ["FromStartButton", "FromHereButton"];

/// What decides whether a review can start from the game, and what the idle
/// tab says.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct IdleFacts {
    /// DoD Studio serves its game pipe.
    pub studio: bool,
    /// The demo player: `Playing` only with a demo read and its name known;
    /// while one is `Loading` the buttons wait for it, and say so (#1400).
    pub demo: DemoNow,
    pub ask: Status,
}

/// The idle tab's line while the buttons wait for a demo to load (#1400).
pub(crate) const DEMO_LOADING: &str =
    "Demo is loading... From the start and From here work once it plays.";

impl IdleFacts {
    /// As they stand now. Only for the tab: it looks up the pipe at most once
    /// a second.
    pub(crate) fn now() -> IdleFacts {
        IdleFacts {
            studio: studio_running(),
            demo: match demo_now() {
                DemoNow::Playing if loaded_demo().is_none() => DemoNow::Absent,
                now => now,
            },
            ask: status(),
        }
    }

    /// Whether From the start and From here may be pressed: not while a
    /// request or a wait for the demo is on its way.
    pub(crate) fn can_ask(&self) -> bool {
        self.studio
            && self.demo == DemoNow::Playing
            && !matches!(self.ask, Status::Asking(_) | Status::Sent(_))
    }

    /// The tab's second line with no review running.
    pub(crate) fn detail(&self) -> String {
        match &self.ask {
            Status::Asking(text) => return text.clone(),
            Status::Sent(_) => return "DoD Studio sent the review: it starts in a moment.".into(),
            Status::Failed(why) if self.studio => {
                return format!("DoD Studio couldn't start it: {why}");
            }
            // The game gave up before asking: Studio never had the request.
            Status::NotAsked(why) if self.studio => {
                return format!("Not sent to DoD Studio: {why}");
            }
            // Studio heard it too, so it reads the same with Studio closed.
            // A demo loading by hand since says so instead (#2021's review).
            Status::ReviewEnded(why) if self.demo != DemoNow::Loading => {
                return (*why).to_string();
            }
            Status::Failed(_) | Status::NotAsked(_) | Status::ReviewEnded(_) | Status::Idle => {}
        }
        // One line that fits the default window's 520-pixel label (about 85
        // characters); the buttons' tooltips say the rest.
        if !self.studio {
            "Start DoD Studio to review the demo playing from here.".to_string()
        } else if self.demo == DemoNow::Loading {
            DEMO_LOADING.to_string()
        } else if self.demo == DemoNow::Absent {
            "Play a demo to review it from here, or use Review highlights in DoD Studio."
                .to_string()
        } else {
            "Review the demo playing: From the start, or From here (the next highlight from now on)."
                .to_string()
        }
    }
}

/// The loaded demo's name and the demo player's clock now, while a demo is
/// in the player and read.
fn loaded_demo() -> Option<(String, f64)> {
    let clock = crate::demo_seek::clock().filter(|c| c.active && !c.loading)?;
    crate::demo_reload::current_demo().map(|name| (name, clock.now))
}

/// The demo player as an ask sees it.
fn demo_now() -> DemoNow {
    match crate::demo_seek::clock() {
        Some(c) if c.loading => DemoNow::Loading,
        Some(c) if c.active => DemoNow::Playing,
        _ => DemoNow::Absent,
    }
}

/// `ds_demo_review ask start` / `ask here`: asks DoD Studio to review the demo playing, or
/// once the demo loading now plays.
pub(crate) fn ask_command(what: &str) {
    if crate::review::running() {
        crate::review::say("a review is running already");
        return;
    }
    // From here is the clock as asked, even while the demo still loads: it
    // plays meanwhile, so the clock when it is read has moved on.
    let now = crate::demo_seek::clock()
        .filter(|c| c.active)
        .map(|c| c.now);
    let start = match (what, now) {
        ("start", _) => Start::First,
        ("here", Some(now)) => Start::At(now),
        ("here", None) => Start::First,
        _ => {
            crate::review::say(&format!(
                "usage: {} ask start | ask here",
                crate::review::NAME
            ));
            return;
        }
    };
    if demo_now() == DemoNow::Loading {
        match wait_for_demo(start) {
            Ok(()) => {
                crate::review::say("the demo is still loading: DoD Studio is asked once it plays")
            }
            Err(why) => crate::review::say(&why),
        }
        return;
    }
    // An ask still waiting would go out a second time on the next frame.
    if waiting().is_some() {
        stop_waiting(None);
    }
    send_ask(start);
}

/// An ask waiting for its demo to load, every frame: sent once the demo
/// plays, dropped when a review starts meanwhile or the demo goes.
pub(crate) fn poll_waiting_ask() {
    let Some((start, waited)) = waiting() else {
        return;
    };
    if crate::review::running() {
        stop_waiting(None);
        crate::review::trace("ask: a review started while the demo loaded; not asking");
        return;
    }
    match wait_step(demo_now(), waited) {
        WaitStep::Wait => {}
        WaitStep::Ask => {
            stop_waiting(None);
            send_ask(start);
        }
        WaitStep::GiveUp(why) => {
            crate::review::say(&format!("not asking DoD Studio: {why}"));
            stop_waiting(Some(why));
        }
    }
}

/// Sends the ask for the demo playing now.
fn send_ask(start: Start) {
    let Some((name, _)) = loaded_demo() else {
        crate::review::say("no demo is playing: play one with viewdemo first");
        return;
    };
    match ask_target(crate::demo_locate::playing_found(&name), &name)
        .and_then(|demo| send(demo.clone(), start).map(|()| demo))
    {
        Ok(demo) => crate::review::say(&format!("asked DoD Studio to review {}", demo.display())),
        Err(why) => crate::review::say(&why),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn the_request_names_where_to_start_and_the_demo() {
        let demo = Path::new(r"C:\Steam\dod\a b.dem");
        assert_eq!(
            request_line(demo, Start::First),
            "review start C:\\Steam\\dod\\a b.dem\n"
        );
        assert_eq!(
            request_line(demo, Start::At(356.25)),
            "review at 356.250 C:\\Steam\\dod\\a b.dem\n"
        );
    }

    #[test]
    fn an_ask_names_the_file_the_game_opened_or_says_it_is_missing() {
        use std::path::PathBuf;
        let opened = PathBuf::from("C:/Games/Half-Life/dod_addon/../dod_addon/match1.dem");
        assert_eq!(
            ask_target(Some(opened), "match1"),
            Ok(PathBuf::from("C:/Games/Half-Life/dod_addon/match1.dem"))
        );
        let missing = ask_target(None, "match1").unwrap_err();
        assert!(missing.starts_with("can't find match1"), "{missing}");
    }

    #[test]
    fn a_demo_named_from_the_game_folder_becomes_a_plain_full_path() {
        // The file the game opens for `name` when it is in `folder` (a full
        // path has one candidate, itself).
        let opened = |folder: &str, name: &str| {
            let root = Path::new(r"C:\Steam\common\Half-Life");
            let found = crate::demo_locate::candidates(root, "dod", true, name);
            let only = found.len() == 1;
            crate::demo_locate::first_existing(found, |p| only || p.starts_with(root.join(folder)))
                .unwrap()
        };
        assert_eq!(
            demo_path(&opened("dod", "../../../demos/./m")),
            PathBuf::from(r"C:\Steam\demos\m.dem")
        );
        assert_eq!(
            demo_path(&opened("dod", "ktps8w11sf.dem")),
            PathBuf::from(r"C:\Steam\common\Half-Life\dod\ktps8w11sf.dem")
        );
        // #1474: a demo the game found in dod_addon is reviewed from there.
        assert_eq!(
            demo_path(&opened("dod_addon", "ktps8w11sf")),
            PathBuf::from(r"C:\Steam\common\Half-Life\dod_addon\ktps8w11sf.dem")
        );
        assert_eq!(
            demo_path(&opened("dod", "D:/demos/ktp.dem")),
            PathBuf::from(r"D:\demos\ktp.dem")
        );
    }

    #[test]
    fn studios_answer_is_read_line_by_line() {
        assert_eq!(
            parse_reply("progress Scanning the demo...\r"),
            Reply::Progress("Scanning the demo...".into())
        );
        assert_eq!(parse_reply("done"), Reply::Done);
        assert_eq!(parse_reply("failed nope"), Reply::Failed("nope".into()));
        assert_eq!(parse_reply("cache v14"), Reply::Other);
    }

    #[test]
    fn a_done_that_comes_after_its_review_started_ends_idle() {
        let sent = Status::Sent(Instant::now());
        assert_eq!(settled(sent.clone(), false), sent);
        assert_eq!(settled(sent, true), Status::Idle);
    }

    #[test]
    fn a_sent_review_that_never_starts_frees_the_buttons() {
        let fresh = Status::Sent(Instant::now());
        assert_eq!(shown(fresh.clone()), fresh);
        if let Some(old) = Instant::now().checked_sub(SENT_GRACE) {
            assert_eq!(shown(Status::Sent(old)), Status::Idle);
        }
    }

    #[test]
    fn the_requests_are_the_ones_studio_reads() {
        let requests = include_str!("../../native/src/sys/game_review_requests.rs");
        assert!(requests.contains("`review start <absolute path to the .dem>`"));
        assert!(requests.contains("`review at <seconds> <absolute path>`"));
    }

    #[test]
    fn an_ask_while_the_demo_loads_waits_for_it_to_play() {
        let s = Duration::from_secs;
        assert_eq!(wait_step(DemoNow::Loading, s(6)), WaitStep::Wait);
        assert_eq!(wait_step(DemoNow::Playing, s(6)), WaitStep::Ask);
        assert!(matches!(
            wait_step(DemoNow::Loading, s(181)),
            WaitStep::GiveUp(_)
        ));
        assert!(matches!(
            wait_step(DemoNow::Absent, s(1)),
            WaitStep::GiveUp(_)
        ));
    }

    /// The tests below share the module's statics, and so does a review
    /// test that ends a review (#2021's review): each holds this while it
    /// sets and reads them.
    static STATICS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub(crate) fn statics() -> std::sync::MutexGuard<'static, ()> {
        STATICS.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn a_waiting_ask_greys_the_buttons_until_it_ends() {
        let _statics = statics();
        // From here keeps the clock it was asked at: the demo plays on while
        // it loads.
        wait_for_demo(Start::At(42.5)).unwrap();
        assert_eq!(waiting().map(|(start, _)| start), Some(Start::At(42.5)));
        assert!(matches!(status(), Status::Asking(_)));
        stop_waiting(None);
        assert_eq!(waiting(), None);
        assert_eq!(status(), Status::Idle);
    }

    /// A wait that gives up says the game never asked, not that Studio
    /// failed.
    #[test]
    fn a_wait_that_gives_up_ends_not_asked() {
        let _statics = statics();
        wait_for_demo(Start::First).unwrap();
        stop_waiting(Some("the demo stopped loading".into()));
        assert_eq!(waiting(), None);
        assert_eq!(
            status(),
            Status::NotAsked("the demo stopped loading".into())
        );
        stop_waiting(None);
    }

    /// With a request on its way, an ask doesn't wait: that request's end
    /// would overwrite the wait's status and ungrey the buttons.
    #[test]
    fn an_ask_doesnt_wait_while_a_request_is_on_its_way() {
        let _statics = statics();
        set_status(Status::Asking("Scanning the demo...".into()));
        IN_FLIGHT.store(true, Ordering::Release);
        let waited = wait_for_demo(Start::First);
        IN_FLIGHT.store(false, Ordering::Release);
        assert_eq!(waited, Err(STILL_WORKING.to_string()));
        assert_eq!(waiting(), None);
        assert_eq!(status(), Status::Asking("Scanning the demo...".into()));
        set_status(Status::Idle);
    }

    #[test]
    fn the_start_buttons_need_studio_a_demo_and_no_request_on_its_way() {
        let facts = |studio, demo: bool, ask| IdleFacts {
            studio,
            demo: if demo {
                DemoNow::Playing
            } else {
                DemoNow::Absent
            },
            ask,
        };
        assert!(facts(true, true, Status::Idle).can_ask());
        assert!(facts(true, true, Status::Failed("x".into())).can_ask());
        assert!(facts(true, true, Status::NotAsked("x".into())).can_ask());
        assert!(!facts(false, true, Status::Idle).can_ask());
        assert!(!facts(true, false, Status::Idle).can_ask());
        assert!(!facts(true, true, Status::Asking("Scanning".into())).can_ask());
        assert!(!facts(true, true, Status::Sent(std::time::Instant::now())).can_ask());
    }

    #[test]
    fn the_idle_tab_says_why_it_cant_start_or_how_the_request_goes() {
        let facts = |studio, demo: bool, ask| IdleFacts {
            studio,
            demo: if demo {
                DemoNow::Playing
            } else {
                DemoNow::Absent
            },
            ask,
        };
        assert!(
            facts(false, true, Status::Idle)
                .detail()
                .starts_with("Start DoD Studio")
        );
        assert!(
            facts(true, false, Status::Idle)
                .detail()
                .starts_with("Play a demo")
        );
        assert!(
            facts(true, true, Status::Idle)
                .detail()
                .contains("From here")
        );
        assert_eq!(
            facts(true, true, Status::Asking("Scanning the demo...".into())).detail(),
            "Scanning the demo..."
        );
        assert_eq!(
            facts(true, true, Status::Failed("no highlights".into())).detail(),
            "DoD Studio couldn't start it: no highlights"
        );
        // A review the game ended on a slow load says why, Studio or not
        // (#1994), and leaves the buttons as they are.
        let ended = "Review stopped: the demo took over 3 minutes to load.";
        assert_eq!(
            facts(false, false, Status::ReviewEnded(ended)).detail(),
            ended
        );
        assert_eq!(
            facts(true, true, Status::ReviewEnded(ended)).detail(),
            ended
        );
        assert!(facts(true, true, Status::ReviewEnded(ended)).can_ask());
        // A demo loaded by hand since says it is loading (#2021's review).
        let loading = IdleFacts {
            studio: true,
            demo: DemoNow::Loading,
            ask: Status::ReviewEnded(ended),
        };
        assert_eq!(loading.detail(), DEMO_LOADING);
        // A wait that gave up in the game doesn't blame Studio.
        let gave_up = "the demo did not finish loading in three minutes";
        let line = facts(true, true, Status::NotAsked(gave_up.into())).detail();
        assert_eq!(line, format!("Not sent to DoD Studio: {gave_up}"));
        assert!(line.len() <= 88, "{line}");
        // A failure from before Studio closed gives way to why nothing works.
        assert!(
            facts(false, true, Status::Failed("x".into()))
                .detail()
                .starts_with("Start DoD Studio")
        );
        // Each fits the default window's line; a longer one was cut off.
        for studio in [false, true] {
            for demo in [DemoNow::Playing, DemoNow::Loading, DemoNow::Absent] {
                let line = IdleFacts {
                    studio,
                    demo,
                    ask: Status::Idle,
                }
                .detail();
                assert!(line.len() <= 88, "{line}");
            }
        }
    }

    #[test]
    fn the_start_buttons_wait_for_a_loading_demo_and_say_so() {
        let loading = IdleFacts {
            studio: true,
            demo: DemoNow::Loading,
            ask: Status::Idle,
        };
        assert!(!loading.can_ask());
        assert_eq!(loading.detail(), DEMO_LOADING);
        // Studio not running is the reason that matters first.
        let no_studio = IdleFacts {
            studio: false,
            ..loading
        };
        assert!(no_studio.detail().starts_with("Start DoD Studio"));
    }

    #[test]
    fn the_start_buttons_are_in_the_review_tab_and_ask_studio() {
        let res = include_str!("../ui/Review.res");
        let review = crate::review::NAME;
        for (name, what) in START_BUTTONS.iter().zip(["start", "here"]) {
            let at = res
                .find(&format!("\"fieldName\"\t\t\"{name}\""))
                .expect(name);
            let block = &res[at..at + res[at..].find('}').unwrap()];
            assert!(
                block.contains(&format!("\"engine {review} ask {what}\"")),
                "{name}"
            );
        }
    }
}
