//! Best-effort, non-blocking diagnostics. Deliberately never pops a message
//! box or otherwise blocks -- this DLL runs inside an automated, headless
//! capture pipeline, and a blocking dialog would hang the whole batch.

use std::io::Write;

use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// Local wall-clock time as `HH:MM:SS.mmm`.
///
/// Wall clock rather than time-since-load: the point of the timestamps is to
/// line log lines up against something that happened in the game while
/// watching it, and milliseconds are kept because most of what this logs
/// changes at frame rate, where second resolution would collapse a burst of
/// distinct events into one indistinguishable clump.
fn timestamp() -> String {
    // Safety: fills a plain struct we own; cannot fail.
    let mut now = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    )
}

/// Where the log goes: `<data folder>\logs\dodstudio_goldsrc_hooks_YYYYMMDD.log`,
/// the data folder being the one Studio passed, else `%APPDATA%\dod-studio`
/// (`data_folder`, #1923).
///
/// The same folder the app's own activity log uses, so there is one place to
/// look rather than two. `native`'s `activity_log_dir()` resolves it from
/// `get_appdata_dir()`, the folder Studio passes the hook at launch.
///
/// One file per calendar day, same as `native`'s own `activity_*.md` --
/// before this, a single ever-appending file grew unbounded (269 KB and
/// climbing on a machine that had been recording for a month), with nothing
/// to rotate it. `new_session_separator`'s existing per-session marker is
/// kept regardless: a day can hold several sessions, and the date-stamped
/// filename alone does not say where one session ended and the next began.
/// Unlike `native`'s activity log, a session that crosses midnight is not
/// specially cross-referenced between the two files -- a lower-stakes
/// diagnostic trace, not a shared record, so the reader checking the next
/// day's file is an acceptable simplification here.
///
/// `DOD_STUDIO_LOG_DIR` redirects it, exactly as it redirects the activity log,
/// so a test run or a packaging check can keep its output out of the user's
/// own logs -- and a `cfg(test)` build redirects itself, so that safety is not
/// something every future test has to remember. The env var is checked first
/// so a test binary compiled *without* `cfg(test)` can still be pointed
/// somewhere safe. This mirrors `native`'s `redirected_log_dir` (issue #64).
///
/// Falls back to `%TEMP%` if neither resolves. Logging is best-effort and must
/// never be the reason a capture fails, so there is always somewhere to go.
fn log_path() -> Option<std::path::PathBuf> {
    if let Some(redirected) = std::env::var_os("DOD_STUDIO_LOG_DIR") {
        let dir = std::path::PathBuf::from(redirected);
        let _ = std::fs::create_dir_all(&dir);
        return Some(dir.join(log_file_name()));
    }
    // Without this, `cargo test` appends to the developer's own live hook log,
    // where a test's lines are indistinguishable from a real session's -- and
    // that log is what gets read to diagnose a live test.
    if cfg!(test) {
        let dir = std::env::temp_dir().join("dod_studio_test_logs");
        let _ = std::fs::create_dir_all(&dir);
        return Some(dir.join(log_file_name()));
    }
    if let Some(data) = crate::data_folder::data_dir() {
        let dir = data.join("logs");
        if std::fs::create_dir_all(&dir).is_ok() {
            return Some(dir.join(log_file_name()));
        }
    }
    std::env::var_os("TEMP").map(|t| std::path::PathBuf::from(t).join(log_file_name()))
}

/// The folder the log goes in ([`log_path`]'s), for files that belong beside
/// it (`hang.rs`'s dumps).
pub(crate) fn log_dir() -> Option<std::path::PathBuf> {
    log_path().and_then(|path| path.parent().map(std::path::Path::to_path_buf))
}

/// The prefix every dated log file shares, so [`prune_old_hook_logs`] can
/// recognise its own files without also sweeping up an unrelated one that
/// happens to share the log directory.
const LOG_FILE_PREFIX: &str = "dodstudio_goldsrc_hooks_";
const LOG_FILE_SUFFIX: &str = ".log";

/// The PC's clock now, as `20:41`.
pub(crate) fn clock_text() -> String {
    // Safety: fills a plain struct we own; cannot fail.
    let mut now = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format!("{:02}:{:02}", now.wHour, now.wMinute)
}

/// Today's log filename. Recomputed on every call rather than cached, so a
/// session that runs past midnight just starts writing into tomorrow's file
/// on its own -- the same reasoning as `native`'s `activity_log_path`.
fn log_file_name() -> String {
    // Safety: fills a plain struct we own; cannot fail.
    let mut now = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format!(
        "{LOG_FILE_PREFIX}{:04}{:02}{:02}{LOG_FILE_SUFFIX}",
        now.wYear, now.wMonth, now.wDay
    )
}

/// How many days' worth of hook logs to keep on disk -- matches `native`'s
/// own `MAX_RETAINED_ACTIVITY_LOG_DAYS`, so both logs age out on the same
/// schedule rather than one quietly outliving the other.
const MAX_RETAINED_HOOK_LOG_DAYS: usize = 30;

/// The most one day's log grows to with every line. Past it one line says
/// so and only the lines Studio reads back ([`is_read_back`]) still go in, up
/// to [`MAX_READ_BACK_BYTES_PER_DAY`], so the 30 days kept stay under about
/// 1.8 GB however busy a day is (#2164). A day that size is a log line
/// repeating every frame, which the first 50 MB already shows.
const MAX_LOG_BYTES_PER_DAY: u64 = 50 * 1024 * 1024;

/// The hard ceiling on a day's log. Between [`MAX_LOG_BYTES_PER_DAY`] and
/// this only lines Studio reads back are written, so a crash or a new session
/// late on a noisy day is still explained; past it nothing more is written
/// that day (#2164).
const MAX_READ_BACK_BYTES_PER_DAY: u64 = 60 * 1024 * 1024;

/// A day's limits: every line up to `cap_bytes`, then read-back lines up to
/// `ceiling_bytes` (#2164).
#[derive(Clone, Copy)]
struct DayLimits {
    cap_bytes: u64,
    ceiling_bytes: u64,
}

const DAY_LIMITS: DayLimits = DayLimits {
    cap_bytes: MAX_LOG_BYTES_PER_DAY,
    ceiling_bytes: MAX_READ_BACK_BYTES_PER_DAY,
};

/// Whether `message` is a line Studio or its tools read back, found by how
/// each is written, so it is kept after the day's cap (#2164):
/// - `CRASH:`/`BREAKPOINT:` blocks (`crash.rs`), `HANG:` blocks (`hang.rs`)
///   and `PANIC:` lines (`panic_log.rs`), which `native`'s `crash_maps` and
///   `tools/crash_report.py` read;
/// - the `HANG-END:` and `SLOW-LOAD-END:` lines (`hang.rs`), which
///   `crash_report.py` pairs with a hang or slow load to tell one that came
///   back from one that never did;
/// - the session separator ([`new_session_separator`]), `level:` lines
///   (`commands/poll.rs`) and lines naming the `hw.dll` build, which
///   `crash_maps::last_session_crash` reads to name a crash's map and build;
/// - the worker thread's start line and the hook's own build line (`lib.rs`),
///   where `crash_report.py` starts a session and `tools/agent-kit/hook_log.py`
///   reads a run's build;
/// - the `ds_debug_hd_misses` list (`texture_hires.rs`), which the HD page
///   reads (`native/src/hd/misses.rs`);
/// - `remote: Studio ran` lines (`remote.rs`), whose demo-time stamps
///   `game_probe.py`'s `demo_time` and `fast_forward` read.
fn is_read_back(message: &str) -> bool {
    const PREFIXES: [&str; 12] = [
        "CRASH:",
        "BREAKPOINT:",
        "HANG:",
        "HANG-END:",
        "SLOW-LOAD-END:",
        "PANIC:",
        "========== new session",
        "goldsrc-hooks worker thread started",
        "goldsrc-hooks build ",
        "level: ",
        "texture_hires: ds_debug_hd_misses --",
        "remote: Studio ran ",
    ];
    PREFIXES.iter().any(|p| message.starts_with(p))
        || message.contains("pre-Anniversary hw.dll")
        || message.contains("25th Anniversary hw.dll")
}

/// What a line may do to a day's file, by [`day_room`].
#[derive(Debug, PartialEq, Eq)]
enum DayRoom {
    /// Write the line.
    Write,
    /// Write the line, then the line that says the day is full.
    WriteAndCap,
    /// The day is full: write nothing.
    Full,
}

/// Whether a line of `line_bytes` goes into a day's file of `size_bytes`
/// under `limits`. The line that reaches the cap is written with the cap line
/// after it. Past the cap only a `read_back` line goes in, and only while it
/// fits under the ceiling. The size is read before the write with no lock, so
/// each writer racing past the cap may add one line and one cap line past it,
/// and writers crossing it together may write the cap line twice or not at
/// all (#2164).
fn day_room(size_bytes: u64, line_bytes: usize, read_back: bool, limits: DayLimits) -> DayRoom {
    let after = size_bytes.saturating_add(line_bytes as u64);
    if size_bytes >= limits.cap_bytes {
        if read_back && after <= limits.ceiling_bytes {
            DayRoom::Write
        } else {
            DayRoom::Full
        }
    } else if after >= limits.cap_bytes {
        DayRoom::WriteAndCap
    } else {
        DayRoom::Write
    }
}

/// The line written when a day's log reaches its cap.
fn cap_message(limits: DayLimits) -> String {
    format!(
        "this log reached its {} MB cap for today; from here only the lines Studio reads back (crash, \
         hang, panic, session, map and build lines) are kept in it, up to {} MB; tomorrow's lines go \
         in tomorrow's file (#2164)",
        limits.cap_bytes / (1024 * 1024),
        limits.ceiling_bytes / (1024 * 1024)
    )
}

/// Deletes dated log files beyond [`MAX_RETAINED_HOOK_LOG_DAYS`] -- filenames
/// are zero-padded `YYYYMMDD` dates, so lexical sort order is chronological
/// order, the same trick `native`'s `prune_old_activity_logs` uses.
fn prune_old_hook_logs(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with(LOG_FILE_PREFIX) && n.ends_with(LOG_FILE_SUFFIX))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    if files.len() > MAX_RETAINED_HOOK_LOG_DAYS {
        for old in &files[..files.len() - MAX_RETAINED_HOOK_LOG_DAYS] {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Appends a line to the log (see [`log_path`]). Failures are swallowed --
/// logging must never be the thing that destabilizes the host process.
pub unsafe fn report(message: &str) {
    let Some(path) = log_path() else {
        return;
    };

    // Demo time alongside wall clock. Wall clock cannot be matched against
    // something seen on screen once playback is paused, seeked or
    // fast-forwarded; the demo clock can. Omitted before the first frame,
    // when there is no playback to be at a position in.
    let demo = match crate::engine::client_time() {
        t if t > 0.0 => format!(" [demo {t:9.3}]"),
        _ => String::new(),
    };

    append_line(&path, &timestamp(), &demo, message);
}

/// Formats one log line and appends it to the file at `path` with one write.
/// Everything `report` writes goes through here, so a test of this function
/// covers the real write path (#1777).
fn append_line(path: &std::path::Path, timestamp: &str, demo: &str, message: &str) {
    let line = format_line(timestamp, demo, message);
    append_within_cap(path, timestamp, &line, is_read_back(message), DAY_LIMITS);
}

/// Appends `line` to the file at `path` if [`day_room`] lets it in under the
/// day's `limits`; the line that reaches the cap goes out with the cap line,
/// in the same single write.
fn append_within_cap(
    path: &std::path::Path,
    timestamp: &str,
    line: &str,
    read_back: bool,
    limits: DayLimits,
) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        // A size that can't be read counts as empty: the cap guards the
        // disk, and must never be why a line is lost.
        let size_bytes = file.metadata().map_or(0, |m| m.len());
        let capped;
        let out = match day_room(size_bytes, line.len(), read_back, limits) {
            DayRoom::Full => return,
            DayRoom::Write => line,
            DayRoom::WriteAndCap => {
                let cap = cap_message(limits);
                capped = format!("{line}{}", format_line(timestamp, "", &cap));
                capped.as_str()
            }
        };
        // Ignored on purpose: a failed log write must not disturb the game.
        let _ = write_line(&mut file, out);
    }
}

/// One whole log line, newline included, so it can go out in a single write.
fn format_line(timestamp: &str, demo: &str, message: &str) -> String {
    format!("[{timestamp}]{demo} [dodstudio_goldsrc_hooks] {message}\n")
}

/// Writes `line` with exactly one `write_all`. `writeln!` on an unbuffered
/// `File` issues one `WriteFile` per formatted piece, so two threads logging at
/// once interleaved inside a line (#1777); a single write on a file opened for
/// append lands whole. That guarantee is the file system's, for an append-only
/// handle on a local disk (a network share may not give it; not measured), so
/// keep `.append(true)` rather than seeking to the end. No lock is used because
/// `report` runs from per-frame code, where a blocking mutex is not allowed.
fn write_line<W: Write>(out: &mut W, line: &str) -> std::io::Result<()> {
    out.write_all(line.as_bytes())
}

/// Writes a visual break before a new session's first line, so the log file
/// can be left in place across runs instead of deleted each time -- just
/// copy from the last separator down.
///
/// Also where old dated logs get pruned: once per session, the same trigger
/// point `native`'s activity log uses ("the first time a given app launch
/// logs anything"), rather than on every single [`report`] call.
pub unsafe fn new_session_separator() {
    if let Some(path) = log_path()
        && let Some(dir) = path.parent()
    {
        prune_old_hook_logs(dir);
    }

    // The date goes here rather than on every line: the log spans days, but a
    // session does not, so it only needs stating once per session.
    let mut now = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    unsafe {
        report(&format!(
            "========== new session, {:04}-{:02}-{:02} ==========",
            now.wYear, now.wMonth, now.wDay
        ))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reason this module has a `cfg(test)` branch at all: a `cargo test`
    /// run must not append to the developer's real hook log, where its lines
    /// are indistinguishable from a real session's. Asserts the behaviour --
    /// where the path is *not* -- rather than the exact fallback directory.
    #[test]
    fn a_test_build_does_not_log_into_the_live_log_directory() {
        // The env var wins over the `cfg(test)` fallback by design, so this
        // only has something to prove when it is unset -- which is the
        // configuration an ordinary `cargo test` run has.
        if std::env::var_os("DOD_STUDIO_LOG_DIR").is_some() {
            return;
        }

        let path = log_path().expect("a test build always resolves a path");

        if let Some(data) = crate::data_folder::data_dir() {
            let live = data.join("logs");
            assert!(
                !path.starts_with(&live),
                "test logging resolved to the live log directory: {}",
                path.display()
            );
        }
        assert!(
            path.starts_with(std::env::temp_dir()),
            "expected a temp fallback, got {}",
            path.display()
        );
    }

    #[test]
    fn todays_log_file_name_is_dated_and_matches_the_prune_pattern() {
        let name = log_file_name();
        assert!(name.starts_with(LOG_FILE_PREFIX), "{name}");
        assert!(name.ends_with(LOG_FILE_SUFFIX), "{name}");
        let date_part = &name[LOG_FILE_PREFIX.len()..name.len() - LOG_FILE_SUFFIX.len()];
        assert_eq!(
            date_part.len(),
            8,
            "expected YYYYMMDD, got {date_part:?} from {name}"
        );
        assert!(
            date_part.chars().all(|c| c.is_ascii_digit()),
            "expected all digits, got {date_part:?}"
        );
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dod_studio_debug_rs_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The exact class of bug this replaces: a single ever-appending file
    /// with no way to age out. One file beyond the retention window: the
    /// single oldest must go, everything else must survive.
    #[test]
    fn prunes_the_oldest_dated_log_once_past_the_retention_window() {
        let dir = scratch("prune");
        for day in 1..=MAX_RETAINED_HOOK_LOG_DAYS + 1 {
            std::fs::write(
                dir.join(format!("{LOG_FILE_PREFIX}202601{day:02}{LOG_FILE_SUFFIX}")),
                "x",
            )
            .unwrap();
        }
        // A file that merely shares the directory must survive untouched --
        // pruning is scoped to this module's own filename shape.
        std::fs::write(dir.join("unrelated.log"), "keep me").unwrap();

        prune_old_hook_logs(&dir);

        assert!(
            !dir.join(format!("{LOG_FILE_PREFIX}20260101{LOG_FILE_SUFFIX}"))
                .exists(),
            "the single oldest file must be pruned"
        );
        for day in 2..=MAX_RETAINED_HOOK_LOG_DAYS + 1 {
            assert!(
                dir.join(format!("{LOG_FILE_PREFIX}202601{day:02}{LOG_FILE_SUFFIX}"))
                    .exists(),
                "day {day} is within the retention window and must survive"
            );
        }
        assert!(
            dir.join("unrelated.log").exists(),
            "must not touch a file outside its own naming pattern"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Records each `write` call, to prove a line goes out in one.
    #[derive(Default)]
    struct CountingWriter {
        calls: Vec<Vec<u8>>,
    }

    impl Write for CountingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.calls.push(buf.to_vec());
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_log_line_is_written_in_one_call() {
        let line = format_line("10:24:25.288", " [demo     2.206]", "hello world");
        let mut out = CountingWriter::default();
        write_line(&mut out, &line).unwrap();
        assert_eq!(
            out.calls.len(),
            1,
            "one write per line, got {:?}",
            out.calls
        );
        assert_eq!(
            String::from_utf8(out.calls[0].clone()).unwrap(),
            "[10:24:25.288] [demo     2.206] [dodstudio_goldsrc_hooks] hello world\n"
        );
    }

    /// Two threads appending to one file never split each other's lines.
    #[test]
    fn lines_from_two_threads_never_interleave() {
        let dir = scratch("interleave");
        let path = dir.join("log.txt");
        const LINES: usize = 2000;
        let handles: Vec<_> = ["A", "B"]
            .into_iter()
            .map(|tag| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for i in 0..LINES {
                        append_line(&path, "t", "", &format!("{tag}{i} {}", tag.repeat(200)));
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut count = 0;
        for line in text.lines() {
            count += 1;
            let tag = line
                .split("] ")
                .nth(2)
                .and_then(|m| m.chars().next())
                .unwrap_or_else(|| panic!("interleaved line: {line}"));
            assert!(
                line.starts_with("[t] [dodstudio_goldsrc_hooks] ")
                    && line.ends_with(&tag.to_string().repeat(200)),
                "interleaved line: {line}"
            );
        }
        assert_eq!(count, LINES * 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_day_takes_lines_until_one_reaches_the_cap_then_none() {
        let limits = DayLimits {
            cap_bytes: 1000,
            ceiling_bytes: 1200,
        };
        let room = |size, line| day_room(size, line, false, limits);
        assert_eq!(room(0, 80), DayRoom::Write);
        assert_eq!(room(919, 80), DayRoom::Write);
        // The line that reaches the cap, exactly or past it.
        assert_eq!(room(920, 80), DayRoom::WriteAndCap);
        assert_eq!(room(999, 80), DayRoom::WriteAndCap);
        // At or past the cap (the last line and the cap line ran over it).
        assert_eq!(room(1000, 1), DayRoom::Full);
        assert_eq!(room(1150, 80), DayRoom::Full);
    }

    /// Past the cap a line Studio reads back still goes in while it fits
    /// under the ceiling; before the cap it is treated like any other line.
    #[test]
    fn a_read_back_line_goes_in_after_the_cap_until_the_ceiling() {
        let limits = DayLimits {
            cap_bytes: 1000,
            ceiling_bytes: 1200,
        };
        let room = |size, line| day_room(size, line, true, limits);
        assert_eq!(room(0, 80), DayRoom::Write);
        assert_eq!(room(950, 80), DayRoom::WriteAndCap);
        assert_eq!(room(1000, 80), DayRoom::Write);
        assert_eq!(room(1120, 80), DayRoom::Write);
        assert_eq!(room(1121, 80), DayRoom::Full);
        assert_eq!(room(1200, 1), DayRoom::Full);
    }

    #[test]
    fn the_daily_cap_is_50_mb_and_the_ceiling_60_mb() {
        assert_eq!(MAX_LOG_BYTES_PER_DAY, 50 * 1024 * 1024);
        assert_eq!(MAX_READ_BACK_BYTES_PER_DAY, 60 * 1024 * 1024);
        let message = cap_message(DAY_LIMITS);
        assert!(message.contains("50 MB cap"), "{message}");
        assert!(message.contains("up to 60 MB"), "{message}");
        // The file never resumes: tomorrow's lines go in another file.
        assert!(!message.contains("until tomorrow"), "{message}");
    }

    /// Each kind of line Studio or its tools read back, written as its
    /// writer writes it, is kept; an ordinary line is not.
    #[test]
    fn the_lines_studio_reads_back_are_known_by_how_they_are_written() {
        for kept in [
            "CRASH: access violation (0xc0000005) at client.dll+0x225cc -- writing 0x354",
            "CRASH:   eax=00000000 ebx=00000001",
            "BREAKPOINT: int3 (0x80000003) at hw.dll+0x1234 -- usually harmless",
            "HANG: no frame for 30.0 s (engine thread 1234)",
            "HANG:   [ebp#00] hw.dll+0x6c839",
            "HANG-END: frames resumed after 6.5 s",
            "SLOW-LOAD-END: frames resumed after 3.0 s",
            "PANIC: index 7 out of range at src/x.rs:1:2 (thread main)",
            "========== new session, 2026-12-20 ==========",
            "goldsrc-hooks worker thread started",
            "goldsrc-hooks build 1a2b3c4",
            "level: maps/dod_avalanche.bsp",
            "pmove_guard: 25th Anniversary hw.dll -- pmove already set (0x1), nothing to do (#546)",
            "hull-trace crash guard: on (pre-Anniversary hw.dll), nothing refused",
            "texture_hires: ds_debug_hd_misses --\nds_debug_hd_misses: 1 miss(es) this session",
            "remote: Studio ran \"wait\"",
        ] {
            assert!(is_read_back(kept), "{kept}");
        }
        for dropped in [
            "anim_fix: now spectating idx 3",
            "SLOW-LOAD: no frame for 5.0 s",
            "remote: listening on \\\\.\\pipe\\dodstudio-hl-1, this user only (#413)",
            "texture_hires: replaced 12 textures",
        ] {
            assert!(!is_read_back(dropped), "{dropped}");
        }
    }

    /// Appends `message` as `report` would, under small `limits`.
    fn append_small(path: &std::path::Path, message: &str, limits: DayLimits) {
        let line = format_line("t", "", message);
        append_within_cap(path, "t", &line, is_read_back(message), limits);
    }

    /// The real write path with a small cap: lines go in until one reaches
    /// it, the cap line follows that one once, and later lines are dropped.
    #[test]
    fn a_full_day_gets_one_cap_line_and_nothing_after_it() {
        let dir = scratch("cap");
        let path = dir.join("log.txt");
        for _ in 0..10 {
            append_small(
                &path,
                &"x".repeat(50),
                DayLimits {
                    cap_bytes: 200,
                    ceiling_bytes: 400,
                },
            );
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        // Lines of 81 bytes: the third reaches 200, then the cap line.
        assert_eq!(lines.len(), 4, "{text}");
        assert!(lines[..3].iter().all(|l| l.ends_with(&"x".repeat(50))));
        assert!(lines[3].contains("cap for today"), "{}", lines[3]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On a full day ordinary lines are dropped, while a later session's
    /// separator, its map and a crash block still land, and the file never
    /// passes the ceiling however many such lines come.
    #[test]
    fn after_the_cap_session_and_crash_lines_still_land_up_to_the_ceiling() {
        let dir = scratch("cap_read_back");
        let path = dir.join("log.txt");
        let limits = DayLimits {
            cap_bytes: 200,
            ceiling_bytes: 1400,
        };
        for _ in 0..5 {
            append_small(&path, &"x".repeat(50), limits);
        }
        append_small(
            &path,
            "========== new session, 2026-12-20 ==========",
            limits,
        );
        append_small(&path, "ordinary line after the cap", limits);
        append_small(&path, "level: maps/dod_flash.bsp", limits);
        append_small(
            &path,
            "CRASH: access violation (0xc0000005) at hw.dll+0x10",
            limits,
        );
        append_small(&path, "CRASH:   eax=00000000", limits);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("ordinary line after the cap"), "{text}");
        let after_cap = &text[text.find("cap for today").expect("a cap line")..];
        for kept in [
            "new session",
            "level: maps/dod_flash.bsp",
            "CRASH: access",
            "CRASH:   eax",
        ] {
            assert!(after_cap.contains(kept), "{kept} missing: {text}");
        }
        let hang = "HANG:   [ebp#00] hw.dll+0x6c839";
        for _ in 0..100 {
            append_small(&path, hang, limits);
        }
        let size = std::fs::metadata(&path).unwrap().len();
        let ceiling = limits.ceiling_bytes;
        assert!(
            size <= ceiling,
            "{size} bytes passed the {ceiling}-byte ceiling"
        );
        let hang_bytes = format_line("t", "", hang).len() as u64;
        assert!(
            size + hang_bytes > ceiling,
            "{size}: read-back lines stopped early"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The size is read with no lock, so two writers can both see room: each
    /// line still lands whole, each writer adds at most one line and one cap
    /// line past the cap, and there are at most two cap lines (none when both
    /// wrote their crossing line as an ordinary one).
    #[test]
    fn two_writers_past_the_cap_each_add_at_most_one_line_and_cap_line() {
        let dir = scratch("cap_race");
        let path = dir.join("log.txt");
        let limits = DayLimits {
            cap_bytes: 200,
            ceiling_bytes: 400,
        };
        let message = "y".repeat(50);
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    for _ in 0..50 {
                        append_small(&path, &message, limits);
                    }
                });
            }
        });
        let text = std::fs::read_to_string(&path).unwrap();
        let line_bytes = format_line("t", "", &message).len() as u64;
        let cap_line_bytes = format_line("t", "", &cap_message(limits)).len() as u64;
        let caps = text.lines().filter(|l| l.contains("cap for today")).count();
        assert!(caps <= 2, "{caps} cap lines: {text}");
        assert!(
            text.lines()
                .all(|l| l.ends_with(&message) || l.contains("cap for today")),
            "a line was cut: {text}"
        );
        let size = text.len() as u64;
        assert!(
            size <= limits.cap_bytes + 2 * (line_bytes + cap_line_bytes),
            "{size} bytes: {text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn does_not_prune_when_within_the_retention_window() {
        let dir = scratch("no_prune");
        std::fs::write(
            dir.join(format!("{LOG_FILE_PREFIX}20260101{LOG_FILE_SUFFIX}")),
            "x",
        )
        .unwrap();

        prune_old_hook_logs(&dir);

        assert!(
            dir.join(format!("{LOG_FILE_PREFIX}20260101{LOG_FILE_SUFFIX}"))
                .exists(),
            "a single file is nowhere near the retention window and must survive"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
