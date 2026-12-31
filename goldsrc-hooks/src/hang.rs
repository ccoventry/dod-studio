//! Says *where* the game is stuck when it stops drawing frames.
//!
//! A freeze leaves even less behind than a crash (`crash.rs`): Windows records
//! an AppHang event with no stack, and the player closes the game. #1392's
//! POV-rewind freeze left exactly that. This watches the engine's thread and,
//! when it has drawn no frame for [`DEFAULT_SECONDS`], writes where it is:
//!
//! - a `HANG:` block in the hook log, in the shape `tools/crash_report.py`
//!   reads: the registers, the return addresses up the `ebp` chain, then every
//!   stack dword that points into a module (the same scan `crash.rs` does,
//!   since GoldSrc omits frame pointers in places), each address followed by
//!   the function it is in where the project has named it (`in
//!   Cbuf_Execute+0x1a`, [`names`], #1406);
//! - a minidump in `<log folder>\dumps\` ([`dump_dir`]), the newest
//!   [`MAX_DUMPS`] kept, with every thread's stack and the modules' data
//!   sections, so a debugger can walk the stack properly and read
//!   `DemoPlayer.dll`'s globals. A freeze `ds_debug_hang_test` makes on
//!   purpose ([`test_command`]) says so on its `HANG:` line, and its dump is
//!   a `hangtest_` one, of which only the newest is kept, apart from the
//!   real ones.
//!
//! Then one `HANG-END:` line if frames come back, saying how long they were
//! gone. A hang reported with no `HANG-END:` after it is one the game never
//! came out of. During a capture batch Studio hears of both over the events
//! pipe and shows a warning ([`freeze_notice`], #2388).
//!
//! ## Heartbeat and watchdog
//!
//! `commands::poll` calls [`beat`] on every frame `HUD_Frame` runs: one atomic
//! add, a load to see whether the thread is known yet, and a copy of the
//! cvar's value. No lock, no allocation. A thread of its own ([`watch`]) wakes
//! every [`WATCH_INTERVAL_MS`] and compares the count.
//!
//! The watchdog reads that copy, never the cvar: the engine frees its cvars as
//! the game quits, while the watchdog is still running, and reading one then
//! crashed the game whenever the process outlived the free by up to
//! [`WATCH_INTERVAL_MS`] (#2358).
//!
//! It keeps watching after `HUD_Shutdown`, since a quit can freeze too. When
//! the engine restarts itself instead (a video mode change, #2354), the new
//! `hw.dll` runs without our hooks and no frame reaches [`beat`] again though
//! the game is fine, so the watchdog stops once it sees that one
//! (`engine::engine_loaded_again`).
//!
//! ## Never in the way
//!
//! It only reads. The engine thread is suspended for the copy of its
//! registers and stack and resumed straight after; while it is suspended the
//! watchdog takes no lock and allocates nothing, because the suspended thread
//! may hold the heap's lock. Everything that allocates, logs or resolves a
//! module runs after the resume. The stack is read with `ReadProcessMemory`
//! over a range `VirtualQuery` says is committed, readable and not a guard
//! page, so a bad pointer is a failed read, never a fault. The minidump is
//! written after the resume too. Nothing here ends the game, and no setting
//! makes it.
//!
//! ## The threshold
//!
//! Loads stop frames for a while on purpose: `viewdemo` reading a demo, a map
//! load. [`DEFAULT_SECONDS`] sits above the longest of those measured on both
//! builds without HD textures (see the constant); HD loads are the next
//! section. A load that does run past it gets a `HANG:` block and a
//! `HANG-END:` line a few seconds later, which `crash_report.py` lists as a
//! stall the game came out of. `ds_debug_hang_report_seconds` changes the
//! threshold for the session; `0` turns the watchdog off. While a debugger is
//! attached no hang is reported (no stack, no dump): a breakpoint stops frames
//! too. A `SLOW-LOAD:` line, which is only a line, can still appear then. A
//! modal message box on the engine thread stops frames as well, and is
//! reported: HLAE's "you are about to connect" warning, which `map` raises,
//! showed up as `AfxHookGoldSrc.dll+0x9309` under `USER32.dll`'s dialog loop.
//! A window behind others still draws (about 45 frames a second, see
//! `run_in_background.rs`), and so does a minimised one: 40 s minimised
//! (`SW_MINIMIZE`, `IsIconic` true throughout) during `viewdemo` playback
//! kept about 164 fps with no frame over 18 ms on either build, so being
//! minimised needs no exception here.
//!
//! ## A long load that is still loading
//!
//! The first map with HD textures can run past the threshold: the engine
//! thread opens, decodes and uploads about a thousand replacements inside the
//! map load (`texture_hires.rs`'s `decide`), measured at 5.5-17 s with the
//! files in the file cache and 30 s or more without, where every file's first
//! open costs about 12 ms (#1557). That is the engine working, not stuck.
//! Reported as hangs, such loads were 9 of the 14 in the hook logs from
//! 2026-11-12 to 11-28, and their 45 MB dumps pushed every real hang's dump
//! out of the [`MAX_DUMPS`] kept. So the texture loader calls
//! [`note_texture_load`] once per texture, and a stall is:
//!
//! - a slow load when frames have stopped for the threshold and a texture
//!   arrived within the last [`SLOW_LOAD_RECENT`]: one `SLOW-LOAD:` line (how
//!   many textures, how long since the last), no stack and no dump, then a
//!   `SLOW-LOAD-END:` line when frames come back;
//! - a hang when no texture has arrived for the threshold, or the stall has
//!   lasted [`SLOW_LOAD_LIMIT`] thresholds and at least [`SLOW_LOAD_FLOOR`],
//!   whatever arrives (a trickle of textures is not a load making progress).
//!
//! A slow load that turns into a hang logs `SLOW-LOAD:`, then the `HANG:`
//! block, then `HANG-END:` if frames come back, and no `SLOW-LOAD-END:`; it
//! counts as one hang in `ds_debug_status`, not as a slow load too.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::minidump::{DumpKind, Dumper};
use crate::names::console_name;
use crate::setting::Cvar;

use crate::plural::plural;
use freeze_notice::{FreezeNotice, Hang};
use names::Kind;

mod freeze_notice;
mod names;
#[rustfmt::skip]
mod names_table;
pub mod test_command;

pub const NAME: &str = console_name!("debug_hang_report_seconds");

/// Seconds without a frame before a hang is reported.
///
/// Above the longest normal stall measured: `viewdemo` loads froze the game
/// for up to 13 s in the #1392 work. With `fast_load` spreading the read over
/// frames, the longest single frame of eight loads of 110-430 MB demos was
/// 9.3 s (the session's first load, which loads the map; POST), the rest
/// 0.5-3.2 s, on both builds. 20 s leaves headroom for a slow disk without
/// waiting so long that the player has closed the game first. The first map
/// with HD textures can take longer; while it keeps loading textures it is a
/// slow load, not a hang (see the module's notes).
pub const DEFAULT_SECONDS: f32 = 20.0;

/// How recent the last texture must be for a stall to count as a slow load.
/// Inside a working HD load textures arrive every 5-20 ms; the longest gap
/// between them is a folder index built on first use (a cold listing of the
/// 2,776-file world folder took about 3 s, #1557). 5 s covers that, and a
/// loader that has stopped for longer is not called a slow load (it becomes a
/// hang once it has been quiet for the threshold, or at once when the
/// threshold is lowered to this or below).
const SLOW_LOAD_RECENT: Duration = Duration::from_secs(5);

/// A stall this many thresholds long is a hang even while textures still
/// trickle in (120 s at the default).
const SLOW_LOAD_LIMIT: u32 = 6;

/// The least a stall may last before it is a hang whatever the threshold and
/// however the textures arrive. Lowering the cvar (5 s gives 30 s by
/// [`SLOW_LOAD_LIMIT`]) must not turn a working HD load into a hang: the
/// longest first load that came back in the hook logs from 2026-11-12 to
/// 11-28 was 87 s (#1557).
const SLOW_LOAD_FLOOR: Duration = Duration::from_secs(120);

/// How long a stall may last, with textures still arriving, before it is a hang.
fn slow_load_limit(threshold: Duration) -> Duration {
    threshold
        .saturating_mul(SLOW_LOAD_LIMIT)
        .max(SLOW_LOAD_FLOOR)
}

/// The cvar's range. Under a second would report ordinary hitches.
const MIN_SECONDS: f32 = 1.0;
const MAX_SECONDS: f32 = 3600.0;

/// How often the watchdog looks. A hang is reported at most this late.
const WATCH_INTERVAL_MS: u64 = 500;

/// Bytes of the engine thread's stack copied, from `esp` up. 64 KB holds
/// every frame of the engine's own calls many times over.
const STACK_COPY_BYTES: usize = 64 * 1024;

/// Return addresses logged from the `ebp` chain, and from the stack scan.
const MAX_CHAIN_FRAMES: usize = 24;
const MAX_SCAN_FRAMES: usize = 24;
/// Dwords the scan looks through, from `esp` up (as `crash.rs`, but deeper:
/// a hang has time to be thorough).
const SCAN_DWORDS: usize = 1024;

/// A real freeze's dump: the newest [`MAX_DUMPS`] are kept.
const REAL_DUMPS: DumpKind = DumpKind {
    prefix: "hang_",
    keep: MAX_DUMPS,
};
/// A freeze `ds_debug_hang_test` made on purpose: its own prefix and only the
/// newest one kept, so checking the reporter never prunes a real freeze's dump.
const TEST_DUMPS: DumpKind = DumpKind {
    prefix: "hangtest_",
    keep: 1,
};
const MAX_DUMPS: usize = 5;
/// Set by `ds_debug_hang_test` for as long as it holds the engine thread, so
/// the report says the freeze was made on purpose and its dump is a test's.
pub(crate) static TEST_STALL: AtomicBool = AtomicBool::new(false);

pub static CVAR: Cvar = Cvar::new();

/// [`CVAR`]'s value as of the last frame, as `f32` bits, for the watchdog.
static SECONDS: AtomicU32 = AtomicU32::new(DEFAULT_SECONDS.to_bits());

/// Frames drawn, bumped by [`beat`].
static HEARTBEAT: AtomicU32 = AtomicU32::new(0);
/// Textures the engine has loaded, bumped by [`note_texture_load`].
static LOAD_STEPS: AtomicU32 = AtomicU32::new(0);
/// The engine thread's id, from its first [`beat`]; 0 until then.
static MAIN_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Whether the watchdog thread is running, for `ds_debug_status`.
static WATCHING: AtomicBool = AtomicBool::new(false);
/// Hangs reported, and how many of them the game came out of.
static HANGS: AtomicU32 = AtomicU32::new(0);
static RESUMED: AtomicU32 = AtomicU32::new(0);
/// Slow loads that frames came back from without a hang being reported. One
/// that turns into a hang counts as a hang only.
static SLOW_LOADS: AtomicU32 = AtomicU32::new(0);

/// One texture loaded. Called by `texture_hires`'s swap hook for each
/// texture the engine uploads, so a map load that draws no frame for a long
/// time still shows it is moving. One atomic add.
#[inline]
pub fn note_texture_load() {
    LOAD_STEPS.fetch_add(1, Ordering::Relaxed);
}

/// Textures noted so far, for `texture_hires`' test that its hook notes them.
#[cfg(test)]
pub(crate) fn texture_loads_noted() -> u32 {
    LOAD_STEPS.load(Ordering::Relaxed)
}

/// One frame drawn. Called from `commands::poll` while `HUD_Frame` drives it,
/// so on the engine's thread, every frame.
#[inline]
pub fn beat() {
    if MAIN_THREAD_ID.load(Ordering::Relaxed) == 0 {
        // Safety: no arguments, cannot fail.
        let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        MAIN_THREAD_ID.store(id, Ordering::Relaxed);
    }
    copy_seconds(&CVAR, &SECONDS);
    HEARTBEAT.fetch_add(1, Ordering::Relaxed);
}

/// Copies `cvar`'s value to `copy`, which keeps its last value while the cvar
/// isn't registered. On the engine's thread only.
#[inline]
fn copy_seconds(cvar: &Cvar, copy: &AtomicU32) {
    if let Some(seconds) = cvar.value() {
        copy.store(seconds.to_bits(), Ordering::Relaxed);
    }
}

/// The threshold for the watchdog's thread, from the copy [`beat`] keeps.
fn watched_threshold(seconds: &AtomicU32) -> Option<Duration> {
    threshold(Some(f32::from_bits(seconds.load(Ordering::Relaxed))))
}

/// The engine's thread, once it has drawn a frame; 0 before that.
pub(crate) fn engine_thread_id() -> u32 {
    MAIN_THREAD_ID.load(Ordering::Relaxed)
}

/// Starts the watchdog thread, once. Called from `commands::install`.
pub fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("ds_hang_watch".into())
        .spawn(|| watch(&SECONDS));
    let how = match spawned {
        Ok(_) => "watching for frames that stop",
        Err(_) => "the watchdog thread did not start -- a freeze will leave no record",
    };
    unsafe { crate::debug::report(&format!("hang reporter: {how}")) };
}

/// `ds_debug_status`'s line.
pub fn status_line() -> Option<String> {
    if !WATCHING.load(Ordering::Relaxed) {
        return None;
    }
    let hangs = HANGS.load(Ordering::Relaxed);
    let resumed = RESUMED.load(Ordering::Relaxed);
    let slow = SLOW_LOADS.load(Ordering::Relaxed);
    let when = match threshold(CVAR.value()) {
        Some(after) => format!("reports after {} s without a frame", after.as_secs_f32()),
        None => format!("off ({NAME} 0)"),
    };
    Some(format!(
        "hang reporter: {when}; {hangs} reported this session, {resumed} of them came back; \
         {slow} long {} that kept loading textures and came back, not reported",
        plural(slow, "load", "loads")
    ))
}

/// The threshold the cvar asks for, or `None` when it turns the watchdog off.
/// An unregistered cvar reads as the default.
fn threshold(cvar: Option<f32>) -> Option<Duration> {
    let seconds = cvar.unwrap_or(DEFAULT_SECONDS);
    if !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    Some(Duration::from_secs_f32(
        seconds.clamp(MIN_SECONDS, MAX_SECONDS),
    ))
}

/// What one look at the heartbeat found.
#[derive(Debug, PartialEq)]
enum Event {
    Nothing,
    /// No frame for this long: report it.
    Hung(Duration),
    /// Frames came back after a reported hang that lasted this long.
    Resumed(Duration),
    /// No frame for this long, but the engine is still loading textures:
    /// this many since the last frame, the latest this long ago. Logged, not
    /// reported as a hang.
    SlowLoad(Duration, u32, Duration),
    /// Frames came back after a slow load: how long, and how many textures.
    SlowLoadEnded(Duration, u32),
}

/// The heartbeat's and the loader's history, as the watchdog last saw them.
struct Watch {
    count: u32,
    /// When `count` last changed.
    since: Duration,
    /// The loader's count, and when it or `count` last changed.
    loads: u32,
    moved: Duration,
    /// The loader's count at the last frame.
    loads_at_frame: u32,
    /// Whether the current stall has been reported as a hang.
    reported: bool,
    /// Whether it has been logged as a slow load.
    noted: bool,
}

impl Watch {
    fn new(now: Duration) -> Self {
        Self {
            count: 0,
            since: now,
            loads: 0,
            moved: now,
            loads_at_frame: 0,
            reported: false,
            noted: false,
        }
    }

    /// One look: `count` is the heartbeat, `loads` the loader's count, `now`
    /// the watchdog's clock. A stall is a hang once neither has moved for
    /// the threshold or it has lasted [`SLOW_LOAD_LIMIT`] thresholds, and a
    /// slow load when frames stopped for the threshold while the loader moved
    /// within [`SLOW_LOAD_RECENT`]. Each is reported once, and its end once.
    fn step(
        &mut self,
        count: u32,
        loads: u32,
        now: Duration,
        threshold: Option<Duration>,
    ) -> Event {
        let stalled = now.saturating_sub(self.since);
        let textures = loads.wrapping_sub(self.loads_at_frame);
        if count != self.count {
            self.count = count;
            self.since = now;
            self.loads = loads;
            self.moved = now;
            self.loads_at_frame = loads;
            let noted = std::mem::take(&mut self.noted);
            if std::mem::take(&mut self.reported) {
                return Event::Resumed(stalled);
            }
            if noted {
                return Event::SlowLoadEnded(stalled, textures);
            }
            return Event::Nothing;
        }
        if loads != self.loads {
            self.loads = loads;
            self.moved = now;
        }
        let Some(after) = threshold else {
            return Event::Nothing;
        };
        if self.reported {
            return Event::Nothing;
        }
        let quiet = now.saturating_sub(self.moved);
        if quiet >= after || stalled >= slow_load_limit(after) {
            self.reported = true;
            return Event::Hung(stalled);
        }
        if !self.noted && stalled >= after && quiet <= SLOW_LOAD_RECENT {
            self.noted = true;
            return Event::SlowLoad(stalled, textures, quiet);
        }
        Event::Nothing
    }
}

/// The watchdog thread's body, given [`beat`]'s copy of the threshold.
/// Returns once the engine has restarted itself, never at a quit.
fn watch(seconds: &AtomicU32) {
    WATCHING.store(true, Ordering::Relaxed);
    let epoch = Instant::now();
    let mut state = Watch::new(Duration::ZERO);
    // Allocated once, here, where nothing is suspended.
    let mut stack = vec![0u8; STACK_COPY_BYTES];
    let dumper = Dumper::load();
    let mut thread = MainThread::default();
    let mut notice = FreezeNotice::default();
    loop {
        std::thread::sleep(Duration::from_millis(WATCH_INTERVAL_MS));
        if crate::engine::engine_loaded_again() {
            WATCHING.store(false, Ordering::Relaxed);
            unsafe {
                crate::debug::report(
                    "hang reporter: stopped -- the engine restarted itself, and its frames no \
                     longer reach the hook",
                )
            };
            return;
        }
        // Nothing to watch until the engine thread has drawn a frame.
        let id = MAIN_THREAD_ID.load(Ordering::Relaxed);
        if id == 0 {
            continue;
        }
        let count = HEARTBEAT.load(Ordering::Relaxed);
        let loads = LOAD_STEPS.load(Ordering::Relaxed);
        match state.step(count, loads, epoch.elapsed(), watched_threshold(seconds)) {
            Event::Nothing => {
                if state.reported
                    && let Some(label) = notice.still_hung(
                        epoch.elapsed().saturating_sub(state.since),
                        crate::events::studio_connected(),
                    )
                {
                    crate::events::send(&label);
                }
            }
            Event::Hung(stalled) => {
                // A crash's dump being written stops frames too; that is
                // not a freeze, and dbghelp can't write two dumps at once.
                // The clock starts again, so frames that come back after the
                // dump log no HANG-END for a HANG never written, and the
                // dump's own time is never taken for a freeze after it.
                if crate::crash_dump::writing() {
                    let now = epoch.elapsed();
                    state.since = now;
                    state.moved = now;
                    state.reported = false;
                    continue;
                }
                // Safety: no arguments.
                if unsafe { windows_sys::Win32::System::Diagnostics::Debug::IsDebuggerPresent() }
                    != 0
                {
                    continue;
                }
                HANGS.fetch_add(1, Ordering::Relaxed);
                // Studio first: the report's dump can take seconds.
                let hang = Hang {
                    stalled,
                    on_purpose: TEST_STALL.load(Ordering::Relaxed),
                    studio_listening: crate::events::studio_connected(),
                };
                if let Some(label) = notice.on_hang(hang) {
                    crate::events::send(&label);
                }
                report_hang(id, stalled, thread.handle(id), &mut stack, dumper.as_ref());
            }
            Event::Resumed(stalled) => {
                RESUMED.fetch_add(1, Ordering::Relaxed);
                if let Some(label) = notice.on_resumed(stalled, crate::events::studio_connected()) {
                    crate::events::send(&label);
                }
                unsafe {
                    crate::debug::report(&format!(
                        "HANG-END: frames resumed after {:.1} s",
                        stalled.as_secs_f32()
                    ))
                };
            }
            Event::SlowLoad(stalled, textures, quiet) => unsafe {
                crate::debug::report(&format!(
                    "SLOW-LOAD: no frame for {:.1} s, but the engine thread is still loading \
                     textures ({textures} since the last frame, the last {:.1} s ago): a long \
                     load, not a hang, so no stack and no dump",
                    stalled.as_secs_f32(),
                    quiet.as_secs_f32()
                ))
            },
            Event::SlowLoadEnded(stalled, textures) => {
                SLOW_LOADS.fetch_add(1, Ordering::Relaxed);
                unsafe {
                    crate::debug::report(&format!(
                        "SLOW-LOAD-END: frames resumed after {:.1} s ({textures} textures loaded)",
                        stalled.as_secs_f32()
                    ))
                };
            }
        }
    }
}

/// The `HANG:` block, then the dump.
fn report_hang(
    id: u32,
    stalled: Duration,
    handle: Option<Handle>,
    stack: &mut [u8],
    dumper: Option<&Dumper>,
) {
    // Read before the capture, which takes time, while a test stall that
    // only just passed the threshold is still on.
    let on_purpose = TEST_STALL.load(Ordering::Relaxed);
    let snapshot = handle.and_then(|h| capture(h, stack));
    let dumps = if on_purpose { &TEST_DUMPS } else { &REAL_DUMPS };
    let head = format!(
        "HANG: no frame for {:.1} s (engine thread {id}{})",
        stalled.as_secs_f32(),
        if on_purpose {
            ", made on purpose by ds_debug_hang_test"
        } else {
            ""
        }
    );
    let Some(snapshot) = snapshot else {
        unsafe {
            crate::debug::report(&format!(
                "{head} -- its stack could not be read (thread not opened or not suspended)"
            ))
        };
        write_dump(dumper, dumps);
        return;
    };
    unsafe {
        crate::debug::report(&format!(
            "{head} at {}{}",
            crate::crash::describe_address(snapshot.eip),
            names::suffix(snapshot.eip, Kind::Current)
        ))
    };
    unsafe { crate::debug::report(&format!("HANG:   {}", snapshot.registers)) };
    let copied = &stack[..snapshot.stack_len];
    for (n, address) in frame_chain(copied, snapshot.esp, snapshot.ebp, MAX_CHAIN_FRAMES)
        .into_iter()
        .enumerate()
    {
        let line = match crate::crash::locate(address) {
            Some((module, rva)) => format!(
                "HANG:   [ebp#{n:02}] {module}+{rva:#x}{}",
                names::suffix(address, Kind::Return)
            ),
            None => format!("HANG:   [ebp#{n:02}] {address:#x} (no module)"),
        };
        unsafe { crate::debug::report(&line) };
    }
    let mut shown = 0;
    for (offset, value) in stack_dwords(copied, SCAN_DWORDS) {
        if let Some((module, rva)) = crate::crash::locate(value) {
            unsafe {
                crate::debug::report(&format!(
                    "HANG:   [esp+{offset:#05x}] {module}+{rva:#x}{}",
                    names::suffix(value, Kind::Scanned)
                ))
            };
            shown += 1;
            if shown == MAX_SCAN_FRAMES {
                break;
            }
        }
    }
    write_dump(dumper, dumps);
}

/// Writes the minidump and logs where it went, or why it didn't.
fn write_dump(dumper: Option<&Dumper>, kind: &DumpKind) {
    let line = match dumper {
        None => "HANG:   no dump: dbghelp.dll's MiniDumpWriteDump did not load".to_string(),
        Some(dumper) => match dumper.write(kind, None, true) {
            Ok((path, bytes)) => format!(
                "HANG:   dump {} ({:.1} MB)",
                path.display(),
                bytes as f64 / (1024.0 * 1024.0)
            ),
            Err(why) => format!("HANG:   no dump: {why}"),
        },
    };
    unsafe { crate::debug::report(&line) };
}

/// Return addresses up the saved-`ebp` chain, read from `stack`, a copy of
/// the stack starting at `esp`. Stops at the first frame pointer outside the
/// copy, misaligned, or not above the one before (a chain must climb).
fn frame_chain(stack: &[u8], esp: usize, ebp: usize, max: usize) -> Vec<usize> {
    let mut frames = Vec::new();
    let mut frame = ebp;
    while frames.len() < max {
        let Some(offset) = frame.checked_sub(esp) else {
            break;
        };
        if !frame.is_multiple_of(4) {
            break;
        }
        let (Some(next), Some(ret)) = (dword_at(stack, offset), dword_at(stack, offset + 4)) else {
            break;
        };
        if ret == 0 {
            break;
        }
        frames.push(ret);
        if next <= frame {
            break;
        }
        frame = next;
    }
    frames
}

/// `(offset from esp, value)` for the first `max` dwords of `stack`.
fn stack_dwords(stack: &[u8], max: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
    stack
        .as_chunks::<4>()
        .0
        .iter()
        .take(max)
        .enumerate()
        .map(|(i, b)| (i * 4, u32::from_le_bytes(*b) as usize))
}

fn dword_at(stack: &[u8], offset: usize) -> Option<usize> {
    let bytes = stack.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
}

/// A thread handle the watchdog owns.
#[derive(Clone, Copy)]
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit DLL reads it")
)]
struct Handle(windows_sys::Win32::Foundation::HANDLE);

/// The engine thread's handle, opened the first time it is needed and kept.
#[derive(Default)]
struct MainThread {
    id: u32,
    handle: Option<Handle>,
}

impl MainThread {
    fn handle(&mut self, id: u32) -> Option<Handle> {
        if self.id != id || self.handle.is_none() {
            use windows_sys::Win32::System::Threading::{
                OpenThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
            };
            // Safety: opens a handle by id; null on failure. Kept for the
            // session: the engine thread lives as long as the process.
            let handle = unsafe {
                OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                    0,
                    id,
                )
            };
            self.id = id;
            self.handle = (!handle.is_null()).then_some(Handle(handle));
        }
        self.handle
    }
}

/// What the suspended thread was doing.
struct Snapshot {
    eip: usize,
    esp: usize,
    ebp: usize,
    registers: String,
    /// Bytes copied into the caller's buffer, from `esp` up.
    stack_len: usize,
}

/// Resumes the thread when dropped, so no path out of [`capture`] leaves it
/// suspended.
#[cfg(target_arch = "x86")]
struct Suspended(Handle);

#[cfg(target_arch = "x86")]
impl Drop for Suspended {
    fn drop(&mut self) {
        // Safety: the handle was suspended by `capture` and has
        // THREAD_SUSPEND_RESUME.
        unsafe { windows_sys::Win32::System::Threading::ResumeThread(self.0.0) };
    }
}

/// Suspends the thread, copies its registers and stack into `stack`, and
/// resumes it. Takes no lock and allocates nothing while it is suspended.
#[cfg(target_arch = "x86")]
fn capture(thread: Handle, stack: &mut [u8]) -> Option<Snapshot> {
    use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, GetThreadContext};
    use windows_sys::Win32::System::Threading::SuspendThread;

    /// `CONTEXT_CONTROL | CONTEXT_INTEGER` for x86: eip, esp, ebp and the
    /// general registers.
    const CONTEXT_CONTROL_AND_INTEGER: u32 = 0x0001_0001 | 0x0001_0002;

    // Safety: suspending a thread we hold a handle to; u32::MAX is failure.
    if unsafe { SuspendThread(thread.0) } == u32::MAX {
        return None;
    }
    let suspended = Suspended(thread);
    // Safety: a plain struct we own, filled by the OS. GetThreadContext waits
    // for the suspension to take effect.
    let mut context: CONTEXT = unsafe { std::mem::zeroed() };
    context.ContextFlags = CONTEXT_CONTROL_AND_INTEGER;
    if unsafe { GetThreadContext(thread.0, &mut context) } == 0 {
        return None;
    }
    let esp = context.Esp as usize;
    let stack_len = copy_stack(esp, stack);
    drop(suspended);

    let c = &context;
    Some(Snapshot {
        eip: c.Eip as usize,
        esp,
        ebp: c.Ebp as usize,
        registers: format!(
            "eip={:#010x} eax={:#010x} ebx={:#010x} ecx={:#010x} edx={:#010x} \
             esi={:#010x} edi={:#010x} esp={:#010x} ebp={:#010x}",
            c.Eip, c.Eax, c.Ebx, c.Ecx, c.Edx, c.Esi, c.Edi, c.Esp, c.Ebp
        ),
        stack_len,
    })
}

/// The workspace is linted on the 64-bit host; the DLL only ships 32-bit.
#[cfg(not(target_arch = "x86"))]
fn capture(_thread: Handle, _stack: &mut [u8]) -> Option<Snapshot> {
    None
}

/// Copies the readable part of the stack from `esp` up into `out`; returns
/// how many bytes. No allocation: runs while the engine thread is suspended.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit DLL calls it")
)]
fn copy_stack(esp: usize, out: &mut [u8]) -> usize {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    if esp == 0 {
        return 0;
    }
    // Safety: writes a struct we own; an unmapped address returns 0.
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let written = unsafe {
        VirtualQuery(
            esp as *const c_void,
            &mut info,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if written == 0
        || info.State != MEM_COMMIT
        || info.Protect & (PAGE_GUARD | PAGE_NOACCESS) != 0
        || info.Protect == 0
    {
        return 0;
    }
    let region_end = (info.BaseAddress as usize).saturating_add(info.RegionSize);
    let len = region_end.saturating_sub(esp).min(out.len());
    let mut read = 0usize;
    // Safety: ReadProcessMemory fails rather than faults on a bad range, and
    // `out` holds at least `len` bytes.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            esp as *const c_void,
            out.as_mut_ptr().cast(),
            len,
            &mut read,
        )
    };
    if ok == 0 { 0 } else { read.min(len) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFTER: Option<Duration> = Some(Duration::from_secs(20));

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn a_stall_past_the_threshold_is_reported_once() {
        let mut watch = Watch::new(secs(0));
        assert_eq!(watch.step(1, 0, secs(1), AFTER), Event::Nothing);
        assert_eq!(watch.step(1, 0, secs(20), AFTER), Event::Nothing);
        assert_eq!(watch.step(1, 0, secs(21), AFTER), Event::Hung(secs(20)));
        assert_eq!(watch.step(1, 0, secs(40), AFTER), Event::Nothing);
        assert_eq!(watch.step(1, 0, secs(90), AFTER), Event::Nothing);
    }

    #[test]
    fn frames_coming_back_after_a_report_say_how_long_they_were_gone() {
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), AFTER);
        watch.step(1, 0, secs(30), AFTER);
        assert_eq!(watch.step(2, 0, secs(35), AFTER), Event::Resumed(secs(34)));
        assert_eq!(watch.step(3, 0, secs(36), AFTER), Event::Nothing);
    }

    #[test]
    fn a_stall_under_the_threshold_is_quiet_when_it_ends() {
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), AFTER);
        assert_eq!(watch.step(1, 5, secs(14), AFTER), Event::Nothing);
        assert_eq!(watch.step(2, 5, secs(15), AFTER), Event::Nothing);
    }

    #[test]
    fn turned_off_nothing_is_reported() {
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), None);
        assert_eq!(watch.step(1, 0, secs(500), None), Event::Nothing);
        assert_eq!(watch.step(1, 9, secs(501), None), Event::Nothing);
    }

    /// #1557's case: the first map with HD textures, no frame for 20 s while
    /// hundreds of replacements load one after another.
    #[test]
    fn a_long_load_still_loading_textures_is_a_slow_load_not_a_hang() {
        let mut watch = Watch::new(secs(0));
        watch.step(1, 100, secs(1), AFTER);
        for (t, loads) in [(5, 150), (10, 300), (15, 450), (20, 600)] {
            assert_eq!(watch.step(1, loads, secs(t), AFTER), Event::Nothing);
        }
        assert_eq!(
            watch.step(1, 650, secs(21), AFTER),
            Event::SlowLoad(secs(20), 550, secs(0))
        );
        // Logged once, however long it goes on while it moves.
        for (t, loads) in [(30, 800), (40, 900), (55, 1000)] {
            assert_eq!(watch.step(1, loads, secs(t), AFTER), Event::Nothing);
        }
        assert_eq!(
            watch.step(2, 1000, secs(57), AFTER),
            Event::SlowLoadEnded(secs(56), 900)
        );
        assert_eq!(watch.step(3, 1000, secs(58), AFTER), Event::Nothing);
    }

    #[test]
    fn the_slow_load_line_says_how_long_ago_the_last_texture_was() {
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), AFTER);
        watch.step(1, 40, secs(18), AFTER);
        assert_eq!(
            watch.step(1, 40, secs(21), AFTER),
            Event::SlowLoad(secs(20), 40, secs(3))
        );
    }

    #[test]
    fn a_load_that_stops_moving_is_a_hang_counted_from_its_last_texture() {
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), AFTER);
        watch.step(1, 40, secs(10), AFTER);
        assert_eq!(
            watch.step(1, 80, secs(21), AFTER),
            Event::SlowLoad(secs(20), 80, secs(0))
        );
        // The loader's last move was at 21 s: still quiet at 40 s.
        assert_eq!(watch.step(1, 80, secs(40), AFTER), Event::Nothing);
        assert_eq!(watch.step(1, 80, secs(41), AFTER), Event::Hung(secs(40)));
        assert_eq!(watch.step(1, 90, secs(50), AFTER), Event::Nothing);
        assert_eq!(watch.step(2, 90, secs(60), AFTER), Event::Resumed(secs(59)));
        assert_eq!(watch.step(2, 90, secs(61), AFTER), Event::Nothing);
    }

    #[test]
    fn a_loader_that_stopped_well_before_the_threshold_is_not_a_slow_load() {
        // Textures until 11 s, then a real hang: at 21 s the last texture is
        // 10 s old, so no "not a hang" line; the hang is reported at 31 s.
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), AFTER);
        watch.step(1, 50, secs(11), AFTER);
        for t in [21, 25, 30] {
            assert_eq!(watch.step(1, 50, secs(t), AFTER), Event::Nothing, "{t} s");
        }
        assert_eq!(watch.step(1, 50, secs(31), AFTER), Event::Hung(secs(30)));
    }

    #[test]
    fn a_trickle_of_textures_becomes_a_hang_at_the_limit() {
        // One upload every 19 s never lets the loader go quiet for 20 s.
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), AFTER);
        let limit = 1 + 20 * SLOW_LOAD_LIMIT as u64;
        let mut loads = 0;
        let mut events = Vec::new();
        for t in (20..limit).step_by(19) {
            loads += 1;
            events.push(watch.step(1, loads, secs(t), AFTER));
        }
        assert!(
            events
                .iter()
                .all(|e| matches!(e, Event::Nothing | Event::SlowLoad(..))),
            "{events:?}"
        );
        assert_eq!(
            watch.step(1, loads, secs(limit), AFTER),
            Event::Hung(secs(limit - 1))
        );
    }

    #[test]
    fn a_lowered_threshold_does_not_turn_a_working_load_into_a_hang() {
        // Threshold 5 s: 6 x 5 = 30 s would call a 60 s load with textures
        // arriving every second a hang; the floor keeps it a slow load.
        let after = Some(secs(5));
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), after);
        let mut events = Vec::new();
        for t in 2..=61 {
            events.push(watch.step(1, t as u32, secs(t), after));
        }
        assert!(
            events
                .iter()
                .all(|e| matches!(e, Event::Nothing | Event::SlowLoad(..))),
            "{events:?}"
        );
        assert_eq!(slow_load_limit(secs(5)), secs(120));
        assert_eq!(slow_load_limit(secs(60)), secs(360));
        assert_eq!(
            watch.step(2, 61, secs(62), after),
            Event::SlowLoadEnded(secs(61), 61)
        );
    }

    #[test]
    fn a_new_stall_after_a_hang_that_began_as_a_slow_load_starts_afresh() {
        let mut watch = Watch::new(secs(0));
        watch.step(1, 0, secs(1), AFTER);
        assert_eq!(
            watch.step(1, 10, secs(21), AFTER),
            Event::SlowLoad(secs(20), 10, secs(0))
        );
        assert_eq!(watch.step(1, 10, secs(41), AFTER), Event::Hung(secs(40)));
        assert_eq!(watch.step(2, 10, secs(42), AFTER), Event::Resumed(secs(41)));
        // The next long load is a slow load again, ended as one.
        assert_eq!(
            watch.step(2, 20, secs(62), AFTER),
            Event::SlowLoad(secs(20), 10, secs(0))
        );
        assert_eq!(
            watch.step(3, 20, secs(63), AFTER),
            Event::SlowLoadEnded(secs(21), 10)
        );
    }

    #[test]
    fn textures_loaded_before_the_last_frame_do_not_count() {
        // Frames and loads both moving (a map that streams textures while it
        // draws), then a stall with nothing loading: a hang.
        let mut watch = Watch::new(secs(0));
        watch.step(1, 10, secs(1), AFTER);
        watch.step(2, 20, secs(2), AFTER);
        assert_eq!(watch.step(2, 20, secs(22), AFTER), Event::Hung(secs(20)));
    }

    #[test]
    fn the_cvar_sets_the_threshold_and_zero_turns_it_off() {
        assert_eq!(threshold(None), Some(Duration::from_secs(20)));
        assert_eq!(threshold(Some(30.0)), Some(Duration::from_secs(30)));
        assert_eq!(threshold(Some(0.0)), None);
        assert_eq!(threshold(Some(-5.0)), None);
        assert_eq!(threshold(Some(f32::NAN)), None);
        assert_eq!(threshold(Some(0.2)), Some(Duration::from_secs(1)));
        assert_eq!(threshold(Some(1e9)), Some(Duration::from_secs(3600)));
    }

    #[test]
    fn the_watchdogs_copy_follows_the_cvar_and_outlives_it() {
        let copy = AtomicU32::new(DEFAULT_SECONDS.to_bits());
        let read = || f32::from_bits(copy.load(Ordering::Relaxed));
        let cvar = Cvar::new();
        copy_seconds(&cvar, &copy);
        assert_eq!(read(), DEFAULT_SECONDS, "not registered yet");
        let mut engine = crate::engine::CvarSPartial {
            name: std::ptr::null(),
            string: std::ptr::null(),
            flags: 0,
            value: 5.0,
            next: std::ptr::null_mut(),
        };
        cvar.set(&mut engine);
        copy_seconds(&cvar, &copy);
        assert_eq!(read(), 5.0);
        // As at a quit, when the cvar reads as unregistered.
        copy_seconds(&Cvar::new(), &copy);
        assert_eq!(read(), 5.0);
    }

    /// What `ds_debug_hang_report_seconds` is set to reaches the watchdog's
    /// thread through `beat`, and stays there once the cvar is gone (#2358).
    fn beat_hands_the_threshold_on() {
        let engine = Box::leak(Box::new(crate::engine::CvarSPartial {
            name: std::ptr::null(),
            string: std::ptr::null(),
            flags: 0,
            value: 7.0,
            next: std::ptr::null_mut(),
        }));
        assert_eq!(watched_threshold(&SECONDS), AFTER);
        CVAR.set(engine);
        beat();
        assert_eq!(watched_threshold(&SECONDS), Some(secs(7)));
        CVAR.set(std::ptr::null_mut());
        beat();
        assert_eq!(watched_threshold(&SECONDS), Some(secs(7)));
    }

    #[test]
    fn a_beat_copies_the_threshold_for_the_watchdog() {
        crate::own_process::in_own_process(
            "hang::tests::a_beat_copies_the_threshold_for_the_watchdog",
            beat_hands_the_threshold_on,
        );
    }

    /// A stack copy from `esp` = 0x1000 holding dwords.
    fn stack(dwords: &[u32]) -> Vec<u8> {
        dwords.iter().flat_map(|d| d.to_le_bytes()).collect()
    }

    #[test]
    fn the_ebp_chain_yields_each_return_address_in_turn() {
        // ebp=0x1008 -> [0x1008]=0x1010 (next), [0x100c]=0xAAAA (ret);
        // [0x1010]=0 (end of chain), [0x1014]=0xBBBB.
        let s = stack(&[0, 0, 0x1010, 0xAAAA, 0, 0xBBBB]);
        assert_eq!(frame_chain(&s, 0x1000, 0x1008, 10), vec![0xAAAA, 0xBBBB]);
    }

    #[test]
    fn a_frame_pointer_outside_the_copy_or_going_down_stops_the_chain() {
        let s = stack(&[0, 0, 0x1000, 0xAAAA]);
        assert_eq!(
            frame_chain(&s, 0x1000, 0x1008, 10),
            vec![0xAAAA],
            "a chain that points back down stops"
        );
        assert!(frame_chain(&s, 0x1000, 0x0ff0, 10).is_empty(), "below esp");
        assert!(
            frame_chain(&s, 0x1000, 0x2000, 10).is_empty(),
            "past the copy"
        );
        assert!(frame_chain(&s, 0x1000, 0x1006, 10).is_empty(), "misaligned");
        assert!(frame_chain(&[], 0x1000, 0x1000, 10).is_empty());
    }

    #[test]
    fn the_chain_stops_at_its_cap() {
        let s = stack(&[0x1008, 1, 0x1010, 2, 0x1018, 3, 0, 4]);
        assert_eq!(frame_chain(&s, 0x1000, 0x1000, 2), vec![1, 2]);
    }

    #[test]
    fn the_scan_reads_each_dword_with_its_offset() {
        let s = stack(&[7, 8, 9]);
        let got: Vec<_> = stack_dwords(&s, 2).collect();
        assert_eq!(got, vec![(0, 7), (4, 8)]);
    }

    #[test]
    fn dump_names_sort_by_time_and_only_ours_are_pruned() {
        use crate::minidump::{dump_file_name, prune_dumps};
        let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
        t.wYear = 2026;
        t.wMonth = 11;
        t.wDay = 12;
        t.wHour = 9;
        t.wMinute = 5;
        t.wSecond = 7;
        assert_eq!(
            dump_file_name(REAL_DUMPS.prefix, &t, 42),
            "hang_20261112_090507_42.dmp"
        );
        assert_eq!(
            dump_file_name(TEST_DUMPS.prefix, &t, 42),
            "hangtest_20261112_090507_42.dmp"
        );

        let dir = std::env::temp_dir().join(format!("ds_hang_prune_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "hang_20261110_000000_1.dmp",
            "hang_20261111_000000_1.dmp",
            "hang_20261112_000000_1.dmp",
            "hangtest_20261113_000000_1.dmp",
            "hangtest_20261114_000000_1.dmp",
            "other.dmp",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        // A test dump prunes only test dumps, however many real ones there are.
        prune_dumps(&dir, TEST_DUMPS.prefix, TEST_DUMPS.keep);
        prune_dumps(&dir, REAL_DUMPS.prefix, 2);
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec![
                "hang_20261111_000000_1.dmp",
                "hang_20261112_000000_1.dmp",
                "hangtest_20261114_000000_1.dmp",
                "other.dmp"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_name_starts_no_other() {
        assert_eq!(NAME, "ds_debug_hang_report_seconds");
    }
}
