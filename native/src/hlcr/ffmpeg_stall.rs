//! Telling an FFmpeg that stands still from one that is only slow, and what
//! Studio does about it.
//!
//! An FFmpeg can stop for good without exiting (8.1's scheduler can, as it
//! ends a run whose sound outlasts its picture), and a render, a join or a
//! combine that waits for it would wait for ever. But a healthy one can print
//! nothing for many minutes: finishing a long file on a slow drive, starved
//! by a game. So a run counts as standing still only when, for the whole
//! limit, its report, its output file, its CPU time and its bytes stood still
//! and every thread it has was waiting for another ([`RunWatch`]). Anything
//! that can't be read counts as work. It is then ended and run once more, and
//! given up if that one stands still too ([`Run::after_stall`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::process::Child;

use crate::messages::ffmpeg_stall as msg;
use crate::sys::process_activity::{Activity, activity};

/// How long a run may stand still: the take checks' figure
/// (`take_checks::CHECK_STALL`), far past a drive that has to wake up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StallLimit(pub Duration);

impl Default for StallLimit {
    fn default() -> Self {
        Self(Duration::from_secs(5 * 60))
    }
}

/// The CPU time a run that stands still uses at most in that time. A stuck
/// FFmpeg uses none, or a few milliseconds a minute when its main thread still
/// prints its report. Windows gives a thread that others starve a turn every
/// 4 s or so, over a second in 5 minutes, and such a thread isn't at rest.
const STILL_CPU: Duration = Duration::from_millis(500);
/// The bytes it moves at most: a report that repeats itself is under 200 KB.
const STILL_BYTES: u64 = 1024 * 1024;

/// How long a look at the process and its file may take. A drive that has
/// stopped answering holds the look, not Studio.
const LOOK_WITHIN: Duration = Duration::from_secs(5);

/// How long an ended FFmpeg gets to be gone: one held in a driver never is.
const END_WITHIN: Duration = Duration::from_secs(10);

/// Whether a progress line says FFmpeg moved on: `frame=` or `out_time_us=`
/// with a value other than the last one seen (`last`, updated). Other lines
/// (and `N/A` times before the first frame) are not progress.
pub fn progress_advanced(last: &mut (Option<String>, Option<String>), line: &str) -> bool {
    let (slot, value) = if let Some(v) = line.strip_prefix("frame=") {
        (&mut last.0, v)
    } else if let Some(v) = line.strip_prefix("out_time_us=") {
        (&mut last.1, v)
    } else {
        return false;
    };
    let value = value.trim();
    if value == "N/A" || slot.as_deref() == Some(value) {
        return false;
    }
    *slot = Some(value.to_string());
    true
}

/// How long one turn of the watch loop may take before it is read as the
/// PC having slept rather than as FFmpeg being quiet; the loops turn
/// every 16 or 200 ms.
const PAUSE_TURN: Duration = Duration::from_secs(30);

/// Judges from the watch loop's turns whether a pass has gone quiet. The
/// caller passes every time in, so its rules are tested without a child or a
/// real wait (#1953).
pub struct StallWatch {
    /// The longest quiet allowed; `None` allows any.
    limit: Option<Duration>,
    /// When the report last moved. `None` until FFmpeg's first progress
    /// block: it prints none until every mapped stream has produced a frame,
    /// which a late-starting sound track can delay for minutes of healthy
    /// decoding (#1682).
    last_advance: Option<Instant>,
    last_turn: Instant,
}

impl StallWatch {
    pub fn new(limit: Option<Duration>, started: Instant) -> Self {
        Self {
            limit,
            last_advance: None,
            last_turn: started,
        }
    }

    /// A watch that counts from `started` on, whether the report has begun or
    /// not. Its caller asks [`StallWatch::quiet`] and has a limit of its own.
    fn from_the_start(started: Instant) -> Self {
        Self {
            last_advance: Some(started),
            ..Self::new(None, started)
        }
    }

    /// Takes the loop's turn at `now`; `advanced` is whether the report moved
    /// since the turn before. Returns the limit once the report, having
    /// begun, has been quiet for longer than it.
    pub fn turn(&mut self, now: Instant, advanced: bool) -> Option<Duration> {
        let quiet = self.quiet(now, advanced)?;
        self.limit.filter(|limit| quiet > *limit)
    }

    /// How long the report has been quiet at `now`, `None` before it begins.
    fn quiet(&mut self, now: Instant, advanced: bool) -> Option<Duration> {
        let since_last_turn = now.saturating_duration_since(self.last_turn);
        self.last_turn = now;
        // After a pause (the PC slept, or Studio was frozen), FFmpeg's quiet
        // says nothing about FFmpeg.
        if advanced || (self.last_advance.is_some() && since_last_turn > PAUSE_TURN) {
            self.last_advance = Some(now);
        }
        Some(now.saturating_duration_since(self.last_advance?))
    }
}

/// What a look at a run found.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    process: Activity,
    /// The output file's size, `None` while there is none.
    written: Option<u64>,
}

/// Looks at process `pid` and the file it writes. `None` when either can't be
/// read in time.
async fn look(pid: Option<u32>, output: Option<PathBuf>) -> Option<Look> {
    let looking = tokio::task::spawn_blocking(move || {
        let written = match output.map(std::fs::metadata) {
            None => None,
            Some(Ok(file)) => Some(file.len()),
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => None,
            Some(Err(_)) => return None,
        };
        Some(Look {
            process: activity(pid?)?,
            written,
        })
    });
    tokio::time::timeout(LOOK_WITHIN, looking)
        .await
        .ok()?
        .ok()?
}

/// A run that stood still, for the activity log.
#[derive(Debug, Clone, PartialEq)]
pub struct StoodStill {
    /// How long its report had been quiet.
    pub quiet: Duration,
    /// The last `frame=` it printed.
    pub last_frame: Option<String>,
    /// The CPU time and bytes it used while it was looked at.
    pub cpu: Duration,
    pub bytes: u64,
    /// Whether its FFmpeg is gone since ([`StoodStill::end`]).
    pub ended: bool,
}

impl StoodStill {
    /// Ends `child`, the FFmpeg that stood still.
    pub async fn end(mut self, child: &mut Child) -> Self {
        self.ended = end(child).await;
        self
    }
}

/// Watches one FFmpeg run. The caller hands it every line of FFmpeg's
/// `-progress` report and a turn of its polling loop at least every few
/// seconds.
pub struct RunWatch {
    limit: Duration,
    pid: Option<u32>,
    output: Option<PathBuf>,
    /// The last frame and time in the report ([`progress_advanced`]).
    reported: (Option<String>, Option<String>),
    advanced: bool,
    report: StallWatch,
    /// What the run was at when its report had just gone quiet, and when.
    base: Option<(Instant, Look)>,
    #[cfg(test)]
    going: for_tests::Going,
}

impl RunWatch {
    fn new(run: &Run<'_>, child: &Child) -> Self {
        Self {
            limit: run.limit.0,
            pid: child.id(),
            output: run.output.clone(),
            reported: (None, None),
            advanced: false,
            report: StallWatch::from_the_start(Instant::now()),
            base: None,
            #[cfg(test)]
            going: for_tests::Going::new(&run.who),
        }
    }

    /// Takes a line of the report.
    pub fn line(&mut self, line: &str) {
        self.advanced |= progress_advanced(&mut self.reported, line.trim());
        #[cfg(test)]
        self.going.reported(&self.reported);
    }

    /// Takes a turn of the caller's loop: `Some` once the run has stood still
    /// for the limit. Mostly returns at once; when a look at the process is
    /// due, it takes up to [`LOOK_WITHIN`].
    pub async fn turn(&mut self) -> Option<StoodStill> {
        let quiet = self.quiet(Instant::now())?;
        let look = look(self.pid, self.output.clone()).await;
        #[cfg(test)]
        self.going.looked(&look);
        self.looked(Instant::now(), quiet, look)
    }

    /// How long the report has been quiet, when a look is due: as it has just
    /// gone quiet (a tenth of the limit; a working FFmpeg reports twice a
    /// second), and the limit after the last look.
    fn quiet(&mut self, now: Instant) -> Option<Duration> {
        let quiet = self
            .report
            .quiet(now, std::mem::take(&mut self.advanced))
            .unwrap_or_default();
        if quiet < self.limit / 10 {
            self.base = None;
            return None;
        }
        let due = self
            .base
            .as_ref()
            .is_none_or(|(since, _)| now.saturating_duration_since(*since) >= self.limit);
        due.then_some(quiet)
    }

    /// Holds the look at `now` against the one before it.
    fn looked(&mut self, now: Instant, quiet: Duration, look: Option<Look>) -> Option<StoodStill> {
        let Some(look) = look else {
            // Can't be read: taken as working, and looked at anew later.
            self.base = None;
            self.report.last_advance = Some(now);
            return None;
        };
        let (_, before) = self.base.replace((now, look.clone()))?;
        let cpu = look.process.cpu.saturating_sub(before.process.cpu);
        let bytes = look.process.bytes.saturating_sub(before.process.bytes);
        let still = before.process.at_rest
            && look.process.at_rest
            && look.written == before.written
            && cpu < STILL_CPU
            && bytes < STILL_BYTES;
        still.then(|| StoodStill {
            quiet,
            last_frame: self.reported.0.clone(),
            cpu,
            bytes,
            ended: false,
        })
    }
}

/// Ends `child`, and says whether it is gone within [`END_WITHIN`].
pub async fn end(child: &mut Child) -> bool {
    #[cfg(test)]
    if for_tests::CANNOT_BE_ENDED.get() {
        return false;
    }
    // Refused only for one that has just exited, which the wait finds.
    let _ = child.start_kill();
    matches!(
        tokio::time::timeout(END_WITHIN, child.wait()).await,
        Ok(Ok(_))
    )
}

/// One job for FFmpeg, run once, and once more if it stands still.
pub struct Run<'a> {
    /// What it is, as its activity log line starts.
    pub who: String,
    pub work: msg::Work,
    /// The FFmpeg as it is configured: a path, or a name on PATH.
    pub ffmpeg: &'a Path,
    /// The file it writes, if it writes one.
    pub output: Option<PathBuf>,
    /// How long it may stand still.
    pub limit: StallLimit,
}

/// What to do about a run that stood still.
#[derive(Debug, PartialEq)]
pub enum AfterStall {
    TryAgain,
    /// Why there is no result, and what the user can do.
    GiveUp(String),
}

impl Run<'_> {
    /// A watch on `child`, this job's FFmpeg, from now on.
    pub fn watch(&self, child: &Child) -> RunWatch {
        RunWatch::new(self, child)
    }

    /// Logs a run that stood still and says what comes next: one more try,
    /// unless this was it (`tried_before`) or its FFmpeg is still there, when
    /// two would write one file. What it wrote is removed first, so nothing of
    /// it can pass for the next one's.
    pub async fn after_stall(&self, still: &StoodStill, tried_before: bool) -> AfterStall {
        let outcome = match still.ended {
            false => msg::Outcome::NotEnded,
            true if tried_before => msg::Outcome::StuckTwice,
            true => msg::Outcome::TryingAgain,
        };
        let fault = is_8_1(self.ffmpeg).await;
        crate::log_markdown(&msg::stood_still(&self.who, still, outcome, fault));
        if outcome != msg::Outcome::TryingAgain {
            return AfterStall::GiveUp(msg::gave_up(self.work, outcome, fault));
        }
        if let Some(output) = &self.output {
            // One that can't be removed is written over: every run has `-y`.
            let _ = tokio::fs::remove_file(output).await;
        }
        AfterStall::TryAgain
    }
}

/// Whether `ffmpeg` is an 8.1, by its own word: asked only once a run stood
/// still. `sch_stop` there can leave a decoder's queue closed and then wait
/// for its reader for ever; 9.0 takes the scheduler's lock first
/// (`fftools/ffmpeg_sched.c`), and 8.0 has no such queue. Only for the text:
/// what is done never depends on the version.
async fn is_8_1(ffmpeg: &Path) -> bool {
    use crate::shared::hlae_ffmpeg::{resolve_absolute, verify_is_ffmpeg};
    let configured = ffmpeg.to_string_lossy().into_owned();
    let asking =
        tokio::task::spawn_blocking(move || verify_is_ffmpeg(&resolve_absolute(&configured)?).ok());
    // Not told which it is: the text leaves the version out.
    let banner = asking.await.ok().flatten();
    banner.is_some_and(|banner| banner_is_8_1(&banner))
}

/// `ffmpeg version 8.1.2-full_build-www.gyan.dev Copyright ...`, or `n8.1.2`.
fn banner_is_8_1(banner: &str) -> bool {
    let version = banner.split_whitespace().nth(2).unwrap_or_default();
    version
        .strip_prefix('n')
        .unwrap_or(version)
        .strip_prefix("8.1")
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// What tests in other files need of the runs. Per thread: a
/// `#[tokio::test]` runs its futures on its own.
#[cfg(test)]
pub(crate) mod for_tests {
    use std::cell::{Cell, RefCell};
    use std::time::Instant;

    thread_local! {
        /// Set by a test of an FFmpeg that Windows can't end.
        pub(crate) static CANNOT_BE_ENDED: Cell<bool> = const { Cell::new(false) };
        static GOING: RefCell<Vec<Said>> = const { RefCell::new(Vec::new()) };
    }

    /// What is known of an FFmpeg that is going.
    struct Said {
        who: String,
        began: Instant,
        report: String,
        look: String,
    }

    /// An FFmpeg on the list of those going, until dropped.
    pub(crate) struct Going(String);

    impl Going {
        pub(crate) fn new(who: &str) -> Self {
            let said = Said {
                who: who.to_string(),
                began: Instant::now(),
                report: "nothing".to_string(),
                look: "not yet".to_string(),
            };
            GOING.with_borrow_mut(|going| going.push(said));
            Self(who.to_string())
        }

        fn note(&self, note: impl Fn(&mut Said)) {
            GOING.with_borrow_mut(|going| {
                going.iter_mut().filter(|s| s.who == self.0).for_each(note);
            });
        }

        pub(super) fn reported(&self, (frame, time): &(Option<String>, Option<String>)) {
            self.note(|said| said.report = format!("frame={frame:?} out_time_us={time:?}"));
        }

        /// Says whether the rule would call a real hang one: a hung FFmpeg
        /// that isn't at rest is never ended.
        pub(super) fn looked(&self, look: &Option<super::Look>) {
            self.note(|said| said.look = format!("{look:?}"));
        }
    }

    impl Drop for Going {
        fn drop(&mut self) {
            GOING.with_borrow_mut(|going| going.retain(|said| said.who != self.0));
        }
    }

    /// Every FFmpeg going now, with its last report, how long it has run and
    /// what the last look at it found, for a test that gives up waiting to say.
    pub(crate) fn still_going() -> String {
        GOING.with_borrow(|going| {
            going
                .iter()
                .map(|said| {
                    format!(
                        "{}: running for {:.1} s, last reported {}, looked at: {}",
                        said.who,
                        said.began.elapsed().as_secs_f64(),
                        said.report,
                        said.look
                    )
                })
                .collect::<Vec<_>>()
                .join("; ")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_changed_frame_or_time_is_progress() {
        let mut last = (None, None);
        assert!(!progress_advanced(&mut last, "out_time_us=N/A"));
        assert!(progress_advanced(&mut last, "frame=10"));
        assert!(!progress_advanced(&mut last, "frame=10"));
        assert!(progress_advanced(&mut last, "out_time_us=500000"));
        assert!(!progress_advanced(&mut last, "out_time_us=500000"));
        assert!(!progress_advanced(&mut last, "speed=1x"));
        assert!(progress_advanced(&mut last, "frame=11"));
    }

    /// Feeds a stall watch one turn a second for `secs` seconds, with the
    /// report moving at the seconds `moves` says, and returns the second it
    /// first called the pass quiet.
    fn quiet_at(limit_secs: u64, secs: u64, moves: impl Fn(u64) -> bool) -> Option<u64> {
        let started = Instant::now();
        let limit = Duration::from_secs(limit_secs);
        let mut watch = StallWatch::new(Some(limit), started);
        (1..=secs).find(|&s| {
            let quiet = watch.turn(started + Duration::from_secs(s), moves(s));
            assert!(quiet.is_none_or(|l| l == limit));
            quiet.is_some()
        })
    }

    #[test]
    fn a_report_that_stops_moving_is_quiet_once_past_the_limit() {
        // Last moved at 10 s: 300 s of quiet is still allowed, 301 s is not.
        assert_eq!(quiet_at(300, 1000, |s| s <= 10), Some(311));
    }

    /// Each move starts the wait again, however long the pass runs against
    /// the limit.
    #[test]
    fn a_report_that_keeps_moving_is_never_quiet() {
        assert_eq!(quiet_at(4, 10_000, |s| s % 4 == 0), None);
    }

    /// Nothing is judged before the first progress block, which FFmpeg holds
    /// back until every stream has a frame; from there the limit counts.
    #[test]
    fn a_late_first_line_is_not_a_stall() {
        assert_eq!(quiet_at(2, 10_000, |_| false), None);
        assert_eq!(quiet_at(2, 10_000, |s| s == 600), Some(603));
    }

    #[test]
    fn a_long_gap_between_turns_is_a_pause_not_a_stall() {
        let started = Instant::now();
        let at = |secs| started + Duration::from_secs(secs);
        let limit = Duration::from_secs(40);
        let mut watch = StallWatch::new(Some(limit), started);
        assert_eq!(watch.turn(at(1), true), None);
        // The PC slept an hour: the quiet counts from the waking.
        assert_eq!(watch.turn(at(3600), false), None);
        assert_eq!(watch.turn(at(3620), false), None);
        assert_eq!(watch.turn(at(3640), false), None);
        assert_eq!(watch.turn(at(3641), false), Some(limit));
        // A gap no longer than the pause turn is the pass's own quiet.
        let mut watch = StallWatch::new(Some(limit), started);
        assert_eq!(watch.turn(at(1), true), None);
        assert_eq!(watch.turn(at(31), false), None);
        assert_eq!(watch.turn(at(42), false), Some(limit));
    }

    #[test]
    fn a_pause_before_the_first_line_starts_no_wait() {
        let started = Instant::now();
        let limit = Duration::from_secs(2);
        let mut watch = StallWatch::new(Some(limit), started);
        for secs in [3600, 3610, 3620] {
            assert_eq!(
                watch.turn(started + Duration::from_secs(secs), false),
                None,
                "{secs}"
            );
        }
    }

    #[test]
    fn a_watch_with_no_limit_is_never_quiet() {
        let started = Instant::now();
        let mut watch = StallWatch::new(None, started);
        assert_eq!(watch.turn(started, true), None);
        // Turn by turn for an hour, longer than any limit Studio sets.
        for turn in 1..=180 {
            let now = started + Duration::from_secs(20 * turn);
            assert_eq!(watch.turn(now, false), None);
        }
    }

    const LIMIT: Duration = Duration::from_secs(300);

    /// A watch on no process, and the time it started.
    fn watch() -> (RunWatch, Instant) {
        let started = Instant::now();
        let watch = RunWatch {
            limit: LIMIT,
            pid: None,
            output: None,
            reported: (None, None),
            advanced: false,
            report: StallWatch::from_the_start(started),
            base: None,
            going: for_tests::Going::new("a watch"),
        };
        (watch, started)
    }

    /// A process at rest that has used `cpu_ms`, moved `bytes` and written
    /// `written` bytes by now.
    fn at_rest(cpu_ms: u64, bytes: u64, written: u64) -> Option<Look> {
        Some(Look {
            process: Activity {
                cpu: Duration::from_millis(cpu_ms),
                bytes,
                at_rest: true,
            },
            written: Some(written),
        })
    }

    /// Turns a watch once a second for `secs`, its FFmpeg on a new frame at the
    /// seconds `reports` says and repeating its last one at the others, each
    /// look finding what `at(second)` says. Returns the second the run stood
    /// still.
    fn stands_still_at(
        secs: u64,
        reports: impl Fn(u64) -> bool,
        at: impl Fn(u64) -> Option<Look>,
    ) -> Option<u64> {
        let (mut watch, started) = watch();
        let mut frame = 0;
        (1..=secs).find(|&s| {
            let now = started + Duration::from_secs(s);
            if reports(s) {
                frame = s;
            }
            watch.line(&format!("frame={frame}"));
            watch
                .quiet(now)
                .and_then(|quiet| watch.looked(now, quiet, at(s)))
                .is_some()
        })
    }

    const HOURS: u64 = 4 * 3600;

    /// The first look comes as the report has just gone quiet, and the limit
    /// counts from there. A first frame that never comes counts too.
    #[test]
    fn a_run_with_nothing_moving_stands_still_after_the_limit() {
        assert_eq!(
            stands_still_at(HOURS, |_| false, |_| at_rest(9, 9, 9)),
            Some(1 + 30 + 300)
        );
        assert_eq!(
            stands_still_at(HOURS, |s| s <= 1000, |_| at_rest(9, 9, 9)),
            Some(1000 + 30 + 300)
        );
    }

    /// A long file finished on a slow drive, a first frame that takes an hour
    /// and a video encoded with no report: any one of the signs of work is
    /// enough, however long the report is quiet.
    #[test]
    fn a_run_with_one_sign_of_work_never_stands_still() {
        let quiet = |_| false;
        assert_eq!(stands_still_at(HOURS, quiet, |s| at_rest(9, 9, s)), None);
        assert_eq!(
            stands_still_at(HOURS, quiet, |s| at_rest(2 * s, 9, 9)),
            None
        );
        let bytes = |s| at_rest(9, s * 4096, 9);
        assert_eq!(stands_still_at(HOURS, quiet, bytes), None);
        assert_eq!(
            stands_still_at(HOURS, |s| s % 29 == 0, |_| at_rest(9, 9, 9)),
            None
        );
    }

    /// A game that takes every CPU, a USB stick that takes 20 minutes to
    /// write what Windows holds for it, a virus scanner: no CPU, no bytes, no
    /// growth, and a thread that isn't at rest.
    #[test]
    fn a_run_kept_waiting_by_the_pc_never_stands_still() {
        let held = |_| {
            let mut look = at_rest(9, 9, 9)?;
            look.process.at_rest = false;
            Some(look)
        };
        assert_eq!(stands_still_at(HOURS, |_| false, held), None);
        // Held as the wait begins, but not as it ends.
        let freed = |s| if s < 100 { held(s) } else { at_rest(9, 9, 9) };
        assert_eq!(
            stands_still_at(HOURS, |_| false, freed),
            Some(1 + 30 + 300 + 300)
        );
    }

    /// A look that finds nothing out never ends a run.
    #[test]
    fn a_run_that_cannot_be_read_is_taken_as_working() {
        assert_eq!(stands_still_at(HOURS, |_| false, |_| None), None);
        let every_other = |s| if s % 2 == 0 { at_rest(9, 9, 9) } else { None };
        let (mut watch, started) = watch();
        let at = |secs| started + Duration::from_secs(secs);
        assert_eq!(watch.looked(at(30), LIMIT, every_other(0)), None);
        assert_eq!(watch.looked(at(330), LIMIT, every_other(1)), None);
        assert_eq!(watch.looked(at(630), LIMIT, every_other(2)), None);
    }

    /// The PC slept through the limit: the count starts again.
    #[test]
    fn a_pc_that_slept_starts_the_count_again() {
        let (mut watch, started) = watch();
        let at = |secs| started + Duration::from_secs(secs);
        let mut turn = |secs| {
            let quiet = watch.quiet(at(secs))?;
            watch.looked(at(secs), quiet, at_rest(9, 9, 9))
        };
        assert_eq!(turn(20), None);
        assert_eq!(turn(40), None);
        // Asleep for 8 hours, then a turn every 20 s.
        let woke = 40 + 8 * 3600;
        let still = (0..100).map(|n| woke + 20 * n).find(|&s| turn(s).is_some());
        assert_eq!(still, Some(woke + 40 + 300));
    }

    #[test]
    fn a_run_that_stood_still_says_what_it_did() {
        let (mut watch, started) = watch();
        watch.line("frame= 812");
        watch.looked(started, Duration::ZERO, at_rest(1000, 5000, 7));
        let later = started + LIMIT;
        assert_eq!(
            watch.looked(later, LIMIT, at_rest(1040, 5600, 7)),
            Some(StoodStill {
                quiet: LIMIT,
                last_frame: Some("812".to_string()),
                cpu: Duration::from_millis(40),
                bytes: 600,
                ended: false,
            })
        );
    }

    #[test]
    fn only_an_8_1_has_the_fault() {
        for version in [
            "8.1",
            "8.1.2-full_build-www.gyan.dev",
            "n8.1.4-3-gabc",
            "8.1-essentials",
        ] {
            assert!(
                banner_is_8_1(&format!("ffmpeg version {version} Copyright (c)")),
                "{version}"
            );
        }
        for version in [
            "8.0.1",
            "8.10",
            "18.1",
            "7.1.1",
            "9.0",
            "n9.1",
            "N-118810-g8.1",
            "",
        ] {
            assert!(
                !banner_is_8_1(&format!("ffmpeg version {version} Copyright (c)")),
                "{version}"
            );
        }
        assert!(!banner_is_8_1(""));
    }
}
