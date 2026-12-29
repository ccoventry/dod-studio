//! `ds_capture_batch`: runs a whole capture batch from the hook, on the original
//! demos, with seeks instead of patched demos and fast-forward (issue #434,
//! step 3).
//!
//! ## The flow
//!
//! Studio plans the batch as before (`native::patch::build_batch_queue`), then
//! writes the plan to a file instead of patching a copy of each demo, and sends
//! `ds_capture_batch start "<file>"` over the game's pipe (#413). For each demo
//! the batch runs the game's own configs again ([`configs_again`]), loads the
//! demo with `viewdemo`, waits for the whole file to be read,
//! runs the demo's init commands, goes back if the demo played past its first
//! timed line meanwhile ([`late_load`]), then runs its timed commands on the
//! demo player's clock. Where the patched demo would fast-forward to the next clip,
//! the batch seeks there (`ds_demo_seek_to`'s stepped seek, #601). At the
//! demo's `next` time it moves on to the next demo, and after the last one it
//! runs the `end` commands.
//!
//! The game then runs the batch on its own: Studio only watches the markers
//! the commands `echo` and can end the game. Two waits are the exceptions:
//! `hold` stops between clips while renders free space (#861), and in OBS
//! mode each clip's lead-in pauses at [`WAIT_FOR_RECORDING_LINE`] until
//! Studio says OBS is recording (#1109).
//!
//! ## The batch file
//!
//! [`HEADER`] on the first line, then one tab-separated line each:
//!
//! - `demo <full path>`: starts the next demo's section;
//! - `init <command>`: run once the demo has loaded, before anything else;
//! - `at <seconds> <command>`: run on the first frame at or past that time;
//! - `seek <seconds> <to>`: at that time, jump forward to `to`;
//! - `back <seconds> <to>`: at that time, go back to `to` and play the demo
//!   again from there (#1085);
//! - `next <seconds>`: at that time, the demo is done;
//! - `end <command>`: after the last demo (outside any section).
//!
//! Times are the demo player's clock, the one `ds_demo_seek_to` takes. Lines
//! starting with `//` and blank lines are skipped, but for three, each a comment
//! to an older hook DLL, which refuses a file with any other line it doesn't
//! know:
//!
//! - `//check <size>:<modified>`: the demo's file as Studio last saw it
//!   ([`DemoStamp`]): one that is another file on its turn is skipped
//!   (#1978);
//! - `//configs`, ahead of the demos: run the game's own configs again before
//!   each demo, then the command of each `//after_configs <command>` line.
//!
//! ## Going back in one demo (#1085)
//!
//! A clip's variant is captured in the same playthrough: after the clip, a
//! `back` line takes the demo back to before it and the variant's lines
//! follow. Each `back` ends a pass through the demo: the lines before it, back
//! to the last `back`, are one pass, sorted by time on their own, so two
//! passes over the same stretch, with the same times, never mix. The `back`
//! itself comes last in its pass, so no line of a pass may be later than its
//! `back`, and a pass after the demo's `next` would never play: both are
//! refused, as is a `back` whose `to` is not before its own time. The seek back is `demo_seek`'s rewind, which replays the demo
//! from its first recorded frame so the flags, scores and kill feed are what
//! playing up to there would leave.
//!
//! `seek` stays forward only: a `seek` whose target is behind it plays on,
//! as it always has, so no batch file that has no `back` line does anything
//! new. A hook DLL older than `back` refuses the whole file ("unknown line")
//! rather than playing both passes as one.
//!
//! Commands and [`poll`] run on the game's main thread.

pub(crate) mod configs_again;
mod late_load;

use lock_recover::lock_or_recover;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::demo_check::{self, DemoStamp};
use crate::names::console_name;
// The same waits as the review's (#1994): a demo that hasn't loaded in
// `LOAD_TIMEOUT` has its load stopped and is skipped.
use crate::review_load::{LOAD_TIMEOUT, SETTLE_FRAMES, UNSEEN_LOAD_FRAMES};

pub const NAME: &str = console_name!("capture_batch");

/// The batch file's first line.
pub(crate) const HEADER: &str = "dodstudio-batch 1";

const USAGE: &str =
    "start \"<batch file>\" | away | hold | go | recording | stop (bare: where it is)";

/// Why a demo is skipped at [`LOAD_TIMEOUT`], and what helps (#1993).
const LOAD_TIMEOUT_SKIP: &str = "the demo did not load in three minutes, so its load was stopped (a demo on a cloud drive loads slowly in the game; copy it to a local disk)";
/// [`LOAD_TIMEOUT_SKIP`] while `ds_demo_fast_load` is 0, the likely cause.
/// The batch still stops and skips: unlike a review, nobody is watching,
/// and a longer wait would run into Studio's own watchdogs, which end the
/// whole batch (`FIRST_MARKER_DEADLINE` for the first demo, OBS mode's
/// stall check for any, in `native::capture_engine::watch`).
const LOAD_TIMEOUT_SKIP_FAST_LOAD_OFF: &str = "the demo did not load in three minutes, so its load was stopped (ds_demo_fast_load is 0, which loads at the engine's own pace; set it to 1 to load fast)";
/// [`LOAD_TIMEOUT_SKIP`] when fast loading did not fit this game's build.
const LOAD_TIMEOUT_SKIP_NOT_PATCHED: &str = "the demo did not load in three minutes, so its load was stopped (fast loading isn't available on this game build, so demos load at the engine's own pace)";
/// A seek shorter than this just plays on.
const MIN_SEEK_SECONDS: f64 = 0.5;
/// How often the log hears where the batch is.
const HEARTBEAT: Duration = Duration::from_secs(10);

/// What a timed line does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    Run(String),
    Seek(f64),
    /// Go back to this time: the end of a pass.
    Back(f64),
    Next,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub at: f64,
    pub action: Action,
}

/// One demo's section of the file.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct DemoPlan {
    pub demo: String,
    pub init: Vec<String>,
    /// Sorted by time within each pass (each ending at a `back`); lines at
    /// one time keep the file's order.
    pub entries: Vec<Entry>,
    /// The file Studio checked; `None` from a Studio that doesn't say.
    pub handed: Option<DemoStamp>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Plan {
    pub demos: Vec<DemoPlan>,
    pub end: Vec<String>,
    /// The lines to run after the game's own configs, which then run again
    /// before each demo; `None` when Studio didn't ask for that.
    pub after_configs: Option<Vec<String>>,
}

fn time(raw: &str, number: usize) -> Result<f64, String> {
    let value: f64 = raw
        .trim()
        .parse()
        .map_err(|_| format!("line {number}: \"{}\" is not a time in seconds", raw.trim()))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!("line {number}: the time must be 0 or more"));
    }
    Ok(value)
}

fn command_text(raw: &str, number: usize) -> Result<String, String> {
    let command = raw.trim();
    if command.is_empty() {
        return Err(format!("line {number}: no command"));
    }
    Ok(command.to_string())
}

/// The demo the `keyword` line on line `number` belongs to: the last `demo`
/// line's, or an error when no `demo` line came before it.
fn current_demo<'p>(
    plan: &'p mut Plan,
    keyword: &str,
    number: usize,
) -> Result<&'p mut DemoPlan, String> {
    plan.demos.last_mut().ok_or_else(|| {
        format!(
            "line {number}: \"{}\" before any \"demo\" line",
            keyword.trim()
        )
    })
}

/// Reads a batch file's text.
pub(crate) fn parse(text: &str) -> Result<Plan, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some(HEADER) {
        return Err(format!(
            "not a batch file (the first line isn't \"{HEADER}\")"
        ));
    }
    let mut plan = Plan::default();
    for (i, line) in lines.enumerate() {
        let number = i + 2;
        let trimmed = line.trim();
        if let Some(stamp) = trimmed.strip_prefix(demo_check::BATCH_LINE) {
            if let Some(demo) = plan.demos.last_mut() {
                demo.handed = DemoStamp::parse(stamp);
            }
            continue;
        }
        if configs_again::read_line(trimmed, &mut plan.after_configs) {
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let fields: Vec<&str> = line.splitn(3, '\t').collect();
        let need = |n: usize| -> Result<(), String> {
            if fields.len() < n {
                Err(format!(
                    "line {number}: \"{}\" needs {} tab-separated field(s)",
                    fields[0].trim(),
                    n - 1
                ))
            } else {
                Ok(())
            }
        };
        match fields[0].trim() {
            "demo" => {
                need(2)?;
                let demo = fields[1..].join("\t").trim().to_string();
                if demo.is_empty() {
                    return Err(format!("line {number}: no demo path"));
                }
                plan.demos.push(DemoPlan {
                    demo,
                    ..DemoPlan::default()
                });
            }
            "init" => {
                need(2)?;
                let demo = current_demo(&mut plan, fields[0], number)?;
                let line = command_text(&fields[1..].join("\t"), number)?;
                demo.init.push(line);
            }
            "at" => {
                need(3)?;
                let demo = current_demo(&mut plan, fields[0], number)?;
                let at = time(fields[1], number)?;
                let action = Action::Run(command_text(fields[2], number)?);
                demo.entries.push(Entry { at, action });
            }
            "seek" => {
                need(3)?;
                let demo = current_demo(&mut plan, fields[0], number)?;
                let at = time(fields[1], number)?;
                let to = time(fields[2], number)?;
                demo.entries.push(Entry {
                    at,
                    action: Action::Seek(to),
                });
            }
            "back" => {
                need(3)?;
                let demo = current_demo(&mut plan, fields[0], number)?;
                let at = time(fields[1], number)?;
                let to = time(fields[2], number)?;
                // A `back` that lands at or past its own time would step
                // forward, and the next pass's earlier lines would all run at
                // once on its landing.
                if to >= at {
                    return Err(format!(
                        "line {number}: a \"back\" at {at} must go back, not to {to}"
                    ));
                }
                end_pass(&demo.entries, at).map_err(|why| format!("line {number}: {why}"))?;
                demo.entries.push(Entry {
                    at,
                    action: Action::Back(to),
                });
            }
            "next" => {
                need(2)?;
                let demo = current_demo(&mut plan, fields[0], number)?;
                let at = time(fields[1], number)?;
                demo.entries.push(Entry {
                    at,
                    action: Action::Next,
                });
            }
            "end" => {
                need(2)?;
                plan.end
                    .push(command_text(&fields[1..].join("\t"), number)?);
            }
            other => return Err(format!("line {number}: unknown line \"{other}\"")),
        }
    }
    if plan.demos.is_empty() {
        return Err("the batch has no demos".to_string());
    }
    for demo in &mut plan.demos {
        sort_passes(&mut demo.entries);
    }
    Ok(plan)
}

/// Where the pass that `entries` is in now began: after its last `back`.
fn pass_start(entries: &[Entry]) -> usize {
    entries
        .iter()
        .rposition(|e| matches!(e.action, Action::Back(_)))
        .map_or(0, |i| i + 1)
}

/// Whether a `back` at `at` can end the pass `entries` is in now: it comes
/// last in its pass, and a pass after the demo's `next` never plays.
fn end_pass(entries: &[Entry], at: f64) -> Result<(), String> {
    let pass = &entries[pass_start(entries)..];
    if pass.iter().any(|e| e.action == Action::Next) {
        return Err("a \"back\" after the demo's \"next\" would never run".to_string());
    }
    match pass.iter().map(|e| e.at).reduce(f64::max) {
        Some(latest) if latest > at => Err(format!(
            "the \"back\" at {at} comes before a line of its pass at {latest}"
        )),
        _ => Ok(()),
    }
}

/// Sorts each pass by time on its own: a pass ends at a `back`, which
/// [`end_pass`] made sure is the latest line of it, so a stable sort leaves
/// it last.
fn sort_passes(entries: &mut [Entry]) {
    let mut from = 0;
    for i in 0..entries.len() {
        if matches!(entries[i].action, Action::Back(_)) {
            entries[from..=i].sort_by(|a, b| a.at.total_cmp(&b.at));
            from = i + 1;
        }
    }
    entries[from..].sort_by(|a, b| a.at.total_cmp(&b.at));
}

/// What one frame of a demo's schedule asks for, after its due commands ran.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Then {
    Play,
    Seek(f64),
    /// A `back` line: rewind to this time for the next pass.
    Back(f64),
    Next,
}

/// The cursor through one demo's entries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cursor {
    pub next: usize,
}

impl Cursor {
    /// Moves past every entry due at clock `now`. Returns the commands to run,
    /// in order, and what comes after them: the demo's end, a `back` (which
    /// ends the pass, so nothing after it is looked at: every line of the next
    /// pass is due by the clock it leaves behind), or the furthest seek that
    /// is still ahead. The cursor only moves on, so a clock that goes back
    /// any other way (a seek by hand) re-runs nothing.
    pub fn due(&mut self, entries: &[Entry], now: f64) -> (Vec<String>, Then) {
        let mut run = Vec::new();
        let mut then = Then::Play;
        while self.next < entries.len() && entries[self.next].at <= now {
            match &entries[self.next].action {
                Action::Run(line) => run.push(line.clone()),
                Action::Seek(to) => {
                    if *to > now + MIN_SEEK_SECONDS {
                        then = match then {
                            Then::Seek(t) if t >= *to => Then::Seek(t),
                            _ => Then::Seek(*to),
                        };
                    }
                }
                Action::Back(to) => {
                    self.next += 1;
                    return (run, Then::Back(*to));
                }
                Action::Next => {
                    self.next += 1;
                    return (run, Then::Next);
                }
            }
            self.next += 1;
        }
        (run, then)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Phase {
    /// The game's own configs are running again before the demo loads
    /// (`configs_again`): `left` to send, `frames` since the last one.
    Configs {
        left: Vec<&'static str>,
        frames: u32,
    },
    /// The configs have run; Studio's lines go on top of them, the first
    /// `sent` already out.
    AfterConfigs { sent: usize },
    /// `viewdemo` sent; waiting for the demo to be read.
    Loading {
        since: Instant,
        frames: u32,
        seen_loading: bool,
    },
    /// Running the demo's schedule.
    Playing { cursor: Cursor, beat: Instant },
    /// Held between two clips (`hold`, #861), the demo paused, until `go`;
    /// `then` is what the schedule asked for when it stopped. `beat` is when
    /// `BATCH_HELD` last went out, `gone_since` when Studio was first seen
    /// gone from the events pipe.
    Held {
        cursor: Cursor,
        then: Then,
        beat: Instant,
        gone_since: Option<Instant>,
    },
    /// Paused at a clip's lead-in until Studio says OBS is recording
    /// (`recording`, #1109); `since` is when the wait began, `gone_since`
    /// when Studio was first seen gone from the events pipe.
    WaitingForRecording {
        cursor: Cursor,
        then: Then,
        since: Instant,
        gone_since: Option<Instant>,
    },
}

/// The batch file line that pauses the demo until Studio says OBS is
/// recording (#1109). Studio puts it at each clip's `AUDIO_SYNC` in OBS mode,
/// a second of demo time before the clip's first frame, so a recording that
/// starts slowly can never miss the clip's start. A hook DLL without the wait
/// runs it as a console command, which only prints the usage.
pub(crate) const WAIT_FOR_RECORDING_LINE: &str =
    concat!(console_name!("capture_batch"), " wait_for_recording");

/// Studio's go-ahead line once OBS reports the recording started.
static RECORDING: AtomicBool = AtomicBool::new(false);

/// Longest a clip waits for Studio's go-ahead with Studio still there. OBS
/// starts in 59-85 ms (measured, `docs/obs_alternate_capture.md`). Studio's
/// own start first waits up to 10 s for OBS to finish the last recording
/// (#2027), then gives a start 0.75 s and a retried one 15 s more, so it
/// can give up only after about 26 s; past 20 s the answer is lost, so the
/// clip plays on and Studio's late-start check marks its take if OBS
/// started after the clip did.
const RECORDING_WAIT_MAX: Duration = Duration::from_secs(20);

/// What a clip waiting for its recording does this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecordingWait {
    Wait,
    /// Studio says OBS is recording.
    Go,
    /// No go-ahead in [`RECORDING_WAIT_MAX`]: play on.
    TimedOut,
    /// Studio is gone: nothing will start or stop OBS any more.
    StudioGone,
}

pub(crate) fn recording_wait(go: bool, studio_gone: bool, waited: Duration) -> RecordingWait {
    if go {
        RecordingWait::Go
    } else if studio_gone {
        RecordingWait::StudioGone
    } else if waited >= RECORDING_WAIT_MAX {
        RecordingWait::TimedOut
    } else {
        RecordingWait::Wait
    }
}

/// How often a held batch repeats `BATCH_HELD`, so a Studio that connects
/// mid-hold hears the batch is held, and a failed write tells the events pipe
/// at once that its reader has gone.
const HELD_BEAT: Duration = Duration::from_secs(5);

/// How long Studio may be gone from the events pipe before a held batch
/// stops waiting for its `go`.
const HELD_ALONE: Duration = Duration::from_secs(10);

/// Whether a held batch gives up on Studio: the events pipe is in use and
/// has had no reader for [`HELD_ALONE`]. Only Studio's `go` ends a hold, so
/// without this a Studio that closed or crashed would leave the game paused
/// for good, and the next Studio's catch-up (#760) waits for the game to
/// close. Without the pipe (`GOLDSRC_HOOKS_EVENTS=0`, or its name taken by
/// another program, #2265) there is no telling, so the hold stays.
pub(crate) fn studio_gone(pipe_in_use: bool, gone_for: Option<Duration>) -> bool {
    pipe_in_use && gone_for.is_some_and(|d| d >= HELD_ALONE)
}

/// Studio asked the batch to stop at the next clip boundary (#861): a seek to
/// the next clip, the move to the next demo, or the start of a gap too short
/// to seek over (`sys_fast_forward` with no seek after it). All come after
/// the clip's recording has stopped, so nothing records while held. Studio
/// sends `hold` when a render has to free space for the next clip, and `go`
/// once it has.
static HOLD: AtomicBool = AtomicBool::new(false);

/// The line that starts the run-up to the next clip (`runtime_batch`).
const FAST_FORWARD_LINE: &str = "sys_fast_forward";

/// Whether the batch stops before doing `then`, after running `lines`: only
/// at a clip boundary. Two clips close together have no seek between them,
/// only the fast-forward through the gap, which is a boundary as well.
pub(crate) fn holds_at(then: &Then, lines: &[String], hold: bool) -> bool {
    hold && (matches!(then, Then::Seek(_) | Then::Back(_) | Then::Next)
        || lines.iter().any(|l| l == FAST_FORWARD_LINE))
}

struct Batch {
    plan: Plan,
    at: usize,
    phase: Phase,
    started: Instant,
    /// Demos skipped, with why.
    skipped: Vec<String>,
}

static BATCH: Mutex<Option<Batch>> = Mutex::new(None);

/// Whether a batch runs now. `try_lock`, for callers on a game frame: a lock
/// held elsewhere means the batch is being worked on, so it runs.
pub(crate) fn running() -> bool {
    BATCH.try_lock().map_or(true, |batch| batch.is_some())
}

fn lock() -> std::sync::MutexGuard<'static, Option<Batch>> {
    lock_or_recover(&BATCH)
}

/// A reply to a `ds_capture_batch` command: its usage, its state, its
/// start.
fn say(line: &str) {
    crate::commands::console_print(&format!("{NAME}: {line}\n"));
    unsafe { crate::debug::report(&format!("batch: {line}")) };
}

/// What the batch says on its own as it runs: a demo skipped, held, going
/// on, done.
fn notice(line: &str) {
    crate::commands::console_notice(&format!("Capture batch: {line}\n"));
    unsafe { crate::debug::report(&format!("batch: {line}")) };
}

/// To the hook's log only, not the console.
fn trace(line: &str) {
    unsafe { crate::debug::report(&format!("batch: {line}")) };
}

fn run(line: &str) -> bool {
    #[cfg(test)]
    let ok = tests::record_run(line);
    #[cfg(not(test))]
    let ok =
        std::ffi::CString::new(format!("{line}\n")).is_ok_and(|l| crate::engine::client_cmd(&l));
    if !ok {
        trace(&refused_line(line));
    }
    ok
}

/// The log's line for a refused command, a password's value hidden (#1955).
fn refused_line(line: &str) -> String {
    format!("the engine refused: {}", crate::command_mask::masked(line))
}

/// Goes to demo `at`, or ends the batch after the last. One that isn't the
/// file Studio checked any more is skipped (#1978). A batch that asks for it
/// gets the game's own configs first (`configs_again`).
fn go_to(guard: &mut Option<Batch>, at: usize) {
    let Some(batch) = guard.as_mut() else { return };
    if at >= batch.plan.demos.len() {
        finish(guard);
        return;
    }
    batch.at = at;
    let demo = batch.plan.demos[at].demo.clone();
    if demo_check::changed(&demo, batch.plan.demos[at].handed) {
        skip(guard, demo_check::CHANGED.into());
        return;
    }
    if !configs_again::send(batch) {
        load(guard);
    }
}

/// Sends the current demo's `viewdemo`.
fn load(guard: &mut Option<Batch>) {
    let Some(batch) = guard.as_mut() else { return };
    let at = batch.at;
    let demo = batch.plan.demos[at].demo.clone();
    let dod = crate::texture_hires::game_dir();
    match crate::review_load::viewdemo_line(&dod.to_string_lossy(), &demo) {
        Ok(line) if run(line.trim_end()) => {
            trace(&format!(
                "demo {} of {}: loading {demo}",
                at + 1,
                batch.plan.demos.len()
            ));
            batch.phase = Phase::Loading {
                since: Instant::now(),
                frames: 0,
                seen_loading: false,
            };
        }
        Ok(_) => skip(guard, "the engine's command buffer is not available".into()),
        Err(why) => skip(guard, why),
    }
}

/// Gives up on the current demo and moves to the next.
fn skip(guard: &mut Option<Batch>, why: String) {
    let Some(batch) = guard.as_mut() else { return };
    let line = format!(
        "demo {} of {} skipped: {why}",
        batch.at + 1,
        batch.plan.demos.len()
    );
    notice(&line);
    crate::events::send(&format!("BATCH_PROBLEM\t{line}"));
    batch.skipped.push(line);
    // Whatever this demo was recording is not a clip.
    run("mirv_recordmovie_stop");
    // A skip inside a fast-forwarded gap (#831) would leave the speed up.
    // An error means no demo player is running, so nothing is sped up.
    let _ = crate::demo_seek::set_time_scale(1.0);
    let next = batch.at + 1;
    go_to(guard, next);
}

/// Ends a held or waiting batch whose Studio has gone, which echoes no
/// `BATCH_COMPLETE`: unpauses the demo, sums up a clip still recording
/// (#1221; with nobody on the pipe the summary lands in the hook's log),
/// and lets the game quit as after a batch Studio stopped watching.
fn end_without_studio(guard: &mut Option<Batch>, why: &str) {
    let _ = crate::demo_seek::set_paused(false);
    notice(why);
    crate::clip_log::batch_stopped();
    finish(guard);
    crate::batch_end::batch_ended();
}

fn finish(guard: &mut Option<Batch>) {
    let Some(batch) = guard.take() else { return };
    notice(&format!(
        "done: {} demo(s) in {:.0} s{}{}",
        batch.plan.demos.len(),
        batch.started.elapsed().as_secs_f64(),
        if batch.skipped.is_empty() {
            String::new()
        } else {
            format!(", {} skipped", batch.skipped.len())
        },
        // Where the last demo is as the `end` lines run: a Watch in Game
        // pauses here (#2113).
        crate::demo_seek::clock()
            .filter(|c| c.active)
            .map(|c| format!(", clock {:.3}", c.now))
            .unwrap_or_default()
    ));
    for line in &batch.plan.end {
        run(line);
    }
}

/// A demo out of [`LOAD_TIMEOUT`]: why it is skipped, and whether its load
/// is stopped first. One never seen loading has no load to stop: `viewdemo`
/// didn't open it, or the hook can't read the demo player (`player_read`).
/// A stopped load names the engine's own load pace as the cause when the
/// load ran at it (`pace`).
fn timed_out(
    seen_loading: bool,
    player_read: bool,
    pace: crate::fast_load::Pace,
) -> (&'static str, bool) {
    use crate::fast_load::Pace;
    if seen_loading {
        let why = match pace {
            Pace::Fast => LOAD_TIMEOUT_SKIP,
            Pace::SettingOff => LOAD_TIMEOUT_SKIP_FAST_LOAD_OFF,
            Pace::NotPatched => LOAD_TIMEOUT_SKIP_NOT_PATCHED,
        };
        (why, true)
    } else {
        (crate::review_load::never_started(player_read), false)
    }
}

/// Runs every frame.
pub fn poll() {
    // Never waits on the lock: a frame that finds it held tries again next frame.
    let Ok(mut guard) = BATCH.try_lock() else {
        return;
    };
    let Some(batch) = guard.as_mut() else { return };
    match batch.phase.clone() {
        Phase::Configs { left, frames } => configs_again::poll(&mut guard, left, frames + 1),
        Phase::AfterConfigs { sent } => configs_again::send_after(&mut guard, sent),
        Phase::Loading {
            since,
            frames,
            seen_loading,
        } => {
            let frames = frames + 1;
            let clock = crate::demo_seek::clock();
            let seen_loading = seen_loading || clock.is_some_and(|c| c.loading);
            if since.elapsed() > LOAD_TIMEOUT {
                let (why, stop) =
                    timed_out(seen_loading, clock.is_some(), crate::fast_load::pace());
                // Stopped before the skip, so it can't read on, choppy, after
                // the last demo or under the next one's load (#1994).
                if stop {
                    run(crate::review_load::STOP_LOAD_LINE.trim_end());
                }
                skip(&mut guard, why.into());
                return;
            }
            let ready = frames >= SETTLE_FRAMES
                && (seen_loading || frames >= UNSEEN_LOAD_FRAMES)
                && clock.is_some_and(|c| c.active && !c.loading);
            // `ready` already needs a clock; the match only names it.
            let c = match clock {
                Some(c) if ready => c,
                _ => {
                    batch.phase = Phase::Loading {
                        since,
                        frames,
                        seen_loading,
                    };
                    return;
                }
            };
            let plan = &batch.plan.demos[batch.at];
            trace(&format!(
                "demo {} of {}: loaded in {:.1} s, clock {:.1} ({:.1}..{:.1}); {} init command(s), {} timed",
                batch.at + 1,
                batch.plan.demos.len(),
                since.elapsed().as_secs_f64(),
                c.now,
                c.start,
                c.end,
                plan.init.len(),
                plan.entries.len()
            ));
            for line in plan.init.clone() {
                run(&line);
            }
            let _ = crate::demo_seek::set_time_scale(1.0);
            let _ = crate::demo_seek::set_paused(false);
            late_load::go_back(batch.at, &plan.entries, &c);
            // The window and the menu would be in every frame recorded.
            crate::studio_panel::close_for_playback();
            batch.phase = Phase::Playing {
                cursor: Cursor { next: 0 },
                beat: Instant::now(),
            };
        }
        Phase::Playing { mut cursor, beat } => {
            if crate::demo_seek::seeking() {
                return;
            }
            let Some(c) = crate::demo_seek::clock().filter(|c| c.active && !c.loading) else {
                skip(&mut guard, "the demo stopped playing".into());
                return;
            };
            let entries = &batch.plan.demos[batch.at].entries;
            let (lines, then) = cursor.due(entries, c.now);
            let left = entries.len() - cursor.next;
            let mut wait_for_recording = false;
            for line in &lines {
                if line == WAIT_FOR_RECORDING_LINE {
                    wait_for_recording = true;
                } else {
                    run(line);
                }
            }
            let beat = if beat.elapsed() >= HEARTBEAT {
                trace(&format!(
                    "demo {}: clock {:.1}, {left} timed line(s) left",
                    batch.at + 1,
                    c.now
                ));
                Instant::now()
            } else {
                beat
            };
            // The last entry passed with no `next`: the demo is done, which is
            // a boundary like `next`.
            let then = if then == Then::Play
                && left == 0
                && entries.last().is_some_and(|e| e.action != Action::Next)
            {
                Then::Next
            } else {
                then
            };
            if holds_at(&then, &lines, HOLD.load(Ordering::Relaxed)) {
                let _ = crate::demo_seek::set_paused(true);
                notice(&format!(
                    "held before {} (demo {}, clock {:.1})",
                    if then == Then::Next {
                        "the next demo"
                    } else {
                        "the next clip"
                    },
                    batch.at + 1,
                    c.now
                ));
                crate::events::send("BATCH_HELD");
                batch.phase = Phase::Held {
                    cursor,
                    then,
                    beat: Instant::now(),
                    gone_since: None,
                };
                return;
            }
            // Without the events pipe (`GOLDSRC_HOOKS_EVENTS=0`, or its name
            // taken, #2265) Studio can't hear the wait, so it never answers:
            // the lead-in plays on as before, and Studio's late-start check
            // stays the net.
            if wait_for_recording && crate::events::pipe_in_use() {
                // Paused in the same frame the clip's AUDIO_SYNC echo was
                // queued, so Studio can't have answered this wait yet: a
                // go-ahead left from an earlier clip doesn't count.
                RECORDING.store(false, Ordering::Relaxed);
                let _ = crate::demo_seek::set_paused(true);
                trace(&format!(
                    "demo {}: waiting at clock {:.3} for OBS to record",
                    batch.at + 1,
                    c.now
                ));
                crate::events::send("BATCH_WAITING_FOR_RECORDING");
                batch.phase = Phase::WaitingForRecording {
                    cursor,
                    then,
                    since: Instant::now(),
                    gone_since: None,
                };
                return;
            }
            act(&mut guard, cursor, beat, then, &c, left);
        }
        Phase::WaitingForRecording {
            cursor,
            then,
            since,
            gone_since,
        } => {
            let gone_since = if crate::events::studio_connected() {
                None
            } else {
                gone_since.or(Some(Instant::now()))
            };
            let outcome = recording_wait(
                RECORDING.swap(false, Ordering::Relaxed),
                studio_gone(
                    crate::events::pipe_in_use(),
                    gone_since.map(|t| t.elapsed()),
                ),
                since.elapsed(),
            );
            match outcome {
                RecordingWait::Wait => {
                    batch.phase = Phase::WaitingForRecording {
                        cursor,
                        then,
                        since,
                        gone_since,
                    };
                    return;
                }
                RecordingWait::StudioGone => {
                    // Without Studio nothing starts or stops OBS, so the
                    // rest of the clips can't be recorded: end the batch,
                    // keeping what it recorded, and let the game quit as
                    // after a batch Studio stopped watching.
                    end_without_studio(
                        &mut guard,
                        "Studio is gone while a clip waited for OBS to record: ending the batch here; the clips recorded so far are kept",
                    );
                    return;
                }
                RecordingWait::TimedOut => {
                    let _ = crate::demo_seek::set_paused(false);
                    notice(&format!(
                        "no word from Studio that OBS is recording after {} s: playing on (demo {})",
                        RECORDING_WAIT_MAX.as_secs(),
                        batch.at + 1
                    ));
                }
                RecordingWait::Go => {
                    let _ = crate::demo_seek::set_paused(false);
                    trace(&format!(
                        "demo {}: OBS is recording after {} ms; playing on from clock {:.3}",
                        batch.at + 1,
                        since.elapsed().as_millis(),
                        crate::demo_seek::clock().map_or(f64::NAN, |c| c.now)
                    ));
                }
            }
            let Some(c) = crate::demo_seek::clock().filter(|c| c.active && !c.loading) else {
                skip(
                    &mut guard,
                    "the demo stopped playing while it waited for OBS".into(),
                );
                return;
            };
            let left = batch.plan.demos[batch.at].entries.len() - cursor.next;
            act(&mut guard, cursor, Instant::now(), then, &c, left);
        }
        Phase::Held {
            cursor,
            then,
            beat,
            gone_since,
        } => {
            if HOLD.load(Ordering::Relaxed) {
                let gone_since = if crate::events::studio_connected() {
                    None
                } else {
                    gone_since.or(Some(Instant::now()))
                };
                if studio_gone(
                    crate::events::pipe_in_use(),
                    gone_since.map(|t| t.elapsed()),
                ) {
                    // Nobody is left to render and free the room this hold
                    // waits for, so going on could fill the drive: end the
                    // batch here, keeping what it recorded, and let the game
                    // quit as it does after a batch Studio stopped watching.
                    HOLD.store(false, Ordering::Relaxed);
                    end_without_studio(
                        &mut guard,
                        "Studio is gone while the batch was held for space: ending it here; the clips recorded so far are kept",
                    );
                    return;
                }
                let beat = if beat.elapsed() >= HELD_BEAT {
                    crate::events::send("BATCH_HELD");
                    Instant::now()
                } else {
                    beat
                };
                batch.phase = Phase::Held {
                    cursor,
                    then,
                    beat,
                    gone_since,
                };
                return;
            }
            let _ = crate::demo_seek::set_paused(false);
            notice("going on");
            crate::events::send("BATCH_GOING");
            // The next demo needs nothing from this one's clock.
            if then == Then::Next {
                let next = batch.at + 1;
                go_to(&mut guard, next);
                return;
            }
            let Some(c) = crate::demo_seek::clock().filter(|c| c.active && !c.loading) else {
                skip(&mut guard, "the demo stopped playing while held".into());
                return;
            };
            let left = batch.plan.demos[batch.at].entries.len() - cursor.next;
            act(&mut guard, cursor, Instant::now(), then, &c, left);
        }
    }
}

/// Does what one frame of the schedule asked for after its commands ran.
fn act(
    guard: &mut Option<Batch>,
    cursor: Cursor,
    beat: Instant,
    then: Then,
    c: &crate::demo_seek::Clock,
    left: usize,
) {
    let Some(batch) = guard.as_mut() else { return };
    match then {
        Then::Next => {
            let next = batch.at + 1;
            go_to(guard, next);
        }
        Then::Seek(to) => {
            match crate::demo_seek::seek_to_seconds(to) {
                Ok(how) => trace(&format!(
                    "demo {}: seeking from {:.1} to {to:.1} ({how})",
                    batch.at + 1,
                    c.now
                )),
                Err(why) => trace(&format!(
                    "demo {}: the seek to {to:.1} failed ({why}); playing on",
                    batch.at + 1
                )),
            }
            batch.phase = Phase::Playing { cursor, beat };
        }
        Then::Back(to) => {
            match crate::demo_seek::rewind_to_seconds(to) {
                Ok(how) => trace(&format!(
                    "demo {}: going back from {:.1} to {to:.1} for the next pass ({how})",
                    batch.at + 1,
                    c.now
                )),
                // Playing on would run the next pass's lines at once, on
                // the wrong stretch of the demo.
                Err(why) => {
                    skip(guard, format!("the seek back to {to:.1} failed ({why})"));
                    return;
                }
            }
            batch.phase = Phase::Playing { cursor, beat };
        }
        Then::Play => {
            if c.now >= c.end - 0.05 && left > 0 {
                skip(
                    guard,
                    format!(
                        "the demo ended at {:.1} s with {left} timed line(s) not run",
                        c.end
                    ),
                );
            } else {
                batch.phase = Phase::Playing { cursor, beat };
            }
        }
    }
}

fn start(path: &str) {
    if path.is_empty() {
        say(&format!("usage: {NAME} {USAGE}"));
        return;
    }
    let plan = match std::fs::read_to_string(path)
        .map_err(|e| format!("could not read {path}: {e}"))
        .and_then(|text| parse(&text))
    {
        Ok(plan) => plan,
        Err(why) => {
            say(&why);
            crate::events::send(&format!("BATCH_PROBLEM\t{why}"));
            return;
        }
    };
    let timed: usize = plan.demos.iter().map(|d| d.entries.len()).sum();
    say(&format!(
        "{} demo(s), {timed} timed line(s), from {path}",
        plan.demos.len()
    ));
    // An earlier batch in this game (#725) ended long ago: its end is not
    // this one's.
    crate::batch_end::reset();
    // This batch's Studio reads the pipe from now: it hears whether the kill
    // feed's even layout draws, though nothing changed since (#1339).
    crate::deathmsg::report_layout_again();
    // Running in the background: out of the user's way from the start.
    if crate::hlae_window::wanted() {
        crate::hlae_window::step_aside();
    }
    HOLD.store(false, Ordering::Relaxed);
    let mut guard = lock();
    *guard = Some(Batch {
        plan,
        at: 0,
        phase: Phase::Playing {
            cursor: Cursor { next: 0 },
            beat: Instant::now(),
        },
        started: Instant::now(),
        skipped: Vec::new(),
    });
    go_to(&mut guard, 0);
}

/// `ds_capture_batch <what>`.
pub unsafe extern "C" fn command() {
    let args = crate::cmd_list::args();
    match args.first().map(|a| a.to_ascii_lowercase()).as_deref() {
        None => match lock().as_ref() {
            Some(b) => {
                let what = match &b.phase {
                    Phase::Configs { .. } | Phase::AfterConfigs { .. } => {
                        "running the configs again".to_string()
                    }
                    Phase::Loading { .. } => "loading".to_string(),
                    Phase::Held { .. } => "held between clips".to_string(),
                    Phase::WaitingForRecording { since, .. } => format!(
                        "waiting {:.1} s for OBS to record",
                        since.elapsed().as_secs_f64()
                    ),
                    Phase::Playing { cursor, .. } => format!(
                        "{} of {} timed line(s) run",
                        cursor.next,
                        b.plan.demos[b.at].entries.len()
                    ),
                };
                say(&format!(
                    "demo {} of {}: {what}",
                    b.at + 1,
                    b.plan.demos.len()
                ));
            }
            None => say(&format!("no batch running; usage: {NAME} {USAGE}")),
        },
        Some("start") => start(args[1..].join(" ").trim().trim_matches('"')),
        // Studio sends this the moment the game takes commands, ahead of
        // `start`, so the game leaves the user's screen and keyboard as
        // early as it can.
        Some("away") => {
            if crate::hlae_window::wanted() {
                crate::hlae_window::step_aside();
            } else {
                say(&format!("away needs {} 1 first", crate::hlae_window::NAME));
            }
        }
        // Studio holds the batch at the next clip boundary while renders
        // free space for the next clip (#861), and lets it go on after.
        Some("hold") => {
            HOLD.store(true, Ordering::Relaxed);
            say("will hold at the next clip boundary");
        }
        Some("go") => {
            HOLD.store(false, Ordering::Relaxed);
            say("not holding");
        }
        // Studio's go-ahead once OBS is recording (#1109). Quiet: it comes
        // once a clip, and the hook log has the wait's length.
        Some("recording") => RECORDING.store(true, Ordering::Relaxed),
        // The batch handles this line itself; typed or run from anywhere
        // else there is no clip to hold.
        Some("wait_for_recording") => {}
        Some("stop") => {
            HOLD.store(false, Ordering::Relaxed);
            // A clip cut short by the stop gets its summary now (#1221),
            // patched-demo batches' too, which have no batch here.
            crate::clip_log::batch_stopped();
            if lock().take().is_some() {
                run("mirv_recordmovie_stop");
                // A batch stopped inside a fast-forwarded gap (#831) would
                // leave the demo playing sped up, and one stopped while held
                // (#861) or waiting for OBS (#1109) would leave it paused.
                let _ = crate::demo_seek::set_time_scale(1.0);
                let _ = crate::demo_seek::set_paused(false);
                say("stopped");
            } else {
                say("no batch running");
            }
        }
        Some(_) => say(&format!("usage: {NAME} {USAGE}")),
    }
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
