//! Where a crash or a freeze happened, so that reports of the same one are
//! one issue in Sentry (#2147).
//!
//! A report's crash is named by the ID of its notice (`crash_notices.rs`): the
//! dump's file name, or `panic-<date>-<time>` for Studio's own. That day's log
//! says where it stopped, and the grouping is `goldsrc-hooks/tools/crash_report.py`'s
//! (`crash_group`, `first_own_frame`; a test keeps the lists in step):
//! - `module+offset`, the same every run, for the game's own modules;
//! - with its build for the hook DLL, whose offsets move with every build;
//! - inside one of Windows' modules, whose offsets move with every update,
//!   the first word of ours on the stack.
//!
//! A panic in the hook DLL leaves no dump of the hook's own, only Windows', so
//! nothing here says where it was.

use std::path::Path;

use chrono::NaiveDate;

use super::crash_notices::{hook_message, studio_panics};
use super::files::{ReportFile, ReportFileKind};
use crate::crash_maps::known_cause;

/// The hook DLL's module name, whatever number the build that ran has.
const HOOK_MODULE: &str = "dodstudio_goldsrc_hooks";

/// Windows' own modules, the C runtime, OpenGL, sound and network ones
/// included. As `crash_report.py`'s `SYSTEM_MODULES`.
const SYSTEM_MODULES: [&str; 16] = [
    "ntdll.dll",
    "kernelbase.dll",
    "kernel32.dll",
    "win32u.dll",
    "user32.dll",
    "gdi32.dll",
    "gdi32full.dll",
    "ucrtbase.dll",
    "msvcrt.dll",
    "combase.dll",
    "vcruntime140.dll",
    "msvcp140.dll",
    "opengl32.dll",
    "dsound.dll",
    "winmm.dll",
    "ws2_32.dll",
];

/// Where `hw.dll`'s `DPrintf` keeps its text, per engine build. The stack is a
/// scan and not an unwind, so a word that points in there is data, not a
/// caller. As `crash_report.py`'s `DPRINTF_BUFFERS`.
const DPRINTF_BUFFERS: [u32; 3] = [0x6c_3ad8, 0x53_b8d0, 0x6c_05f8];
const DPRINTF_BUFFER_BYTES: u32 = 0x2000;

/// Reads below this are a small number taken for a pointer (#1851).
const SMALL_ADDRESS: u64 = 0x1_0000;
const HLTV_PRINT_CAUSE: &str = "A demo's server text holding a % was used as a printf format (#1851). The hook guards this; its hltv_print_fix log line says why it didn't.";

/// What the hook writes on the first line of a freeze made to test it.
const TEST_FREEZE_MARK: &str = "made on purpose by ds_debug_hang_test";

const CRASH: &str = "CRASH:";
const HANG: &str = "HANG:";
/// What follows either word on every line of a block but its first.
const CONTINUED: &str = "   ";
const DUMP: &str = "   dump ";
/// What comes before the build's ID, which the hook logs when it starts.
const BUILD: &str = "goldsrc-hooks build ";

/// What Windows names its dumps of Studio (`dod-studio.exe.<pid>.dmp`).
const STUDIO_DUMP_PREFIX: &str = "dod-studio.exe.";
/// What the notice of a panic of Studio's has for an ID, before its time.
const PANIC_ID_PREFIX: &str = "panic-";
/// What comes before the fault at the end of a crash's dump line
/// (`goldsrc-hooks`' `crash_dump::with_fault`).
const DUMP_FAULT_MARK: &str = "; fault ";

/// The names of a source file's path kept for a panic: enough to find it, and
/// none of the folders of the PC it was built on.
const SOURCE_PATH_NAMES: usize = 3;

/// What a [`CrashSite`] is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrashKind {
    GameCrash,
    GameFreeze,
    StudioPanic,
}

/// One crash as Sentry groups it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashSite {
    pub kind: CrashKind,
    /// Where it happened; reports with the same one are one issue.
    pub place: String,
    /// What it was, when Studio knows this crash.
    pub known: Option<&'static str>,
}

impl CrashSite {
    /// The number of the issue that explains it (`#384`).
    pub fn known_issue(&self) -> Option<&'static str> {
        let known = self.known?;
        let at = known.find("(#")? + 1;
        let digits = known[at + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        (digits > 0).then(|| &known[at..=at + digits])
    }
}

/// The crash `id` from the logs in `logs_dir`, or `None` when they don't say
/// where it happened (Windows' own dump of a program, a day whose log is
/// gone).
fn find(logs_dir: &Path, id: &str) -> Option<CrashSite> {
    let (word, rest) = id.split_once(['_', '-'])?;
    let day = rest
        .get(..8)
        .filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    match word {
        "crash" => Some(game_crash(&block_that_day(logs_dir, day, CRASH, id)?)),
        "hang" => Some(game_freeze(&block_that_day(logs_dir, day, HANG, id)?)),
        "panic" => studio_panic(logs_dir, day, id),
        _ => None,
    }
}

/// The block of the dump `id` in the hook log of `day`. A game that ran past
/// midnight named its build in the log of the day before.
fn block_that_day(logs_dir: &Path, day: &str, word: &str, id: &str) -> Option<Block> {
    let mut block = Block::of_dump(&hook_log(logs_dir, day)?, word, id)?;
    if block.build.is_none() {
        let before = NaiveDate::parse_from_str(day, "%Y%m%d").ok()?.pred_opt()?;
        let log = hook_log(logs_dir, &before.format("%Y%m%d").to_string());
        block.build = log.and_then(|log| {
            let messages: Vec<&str> = log.lines().filter_map(hook_message).collect();
            last_build(&messages)
        });
    }
    Some(block)
}

/// The build of the hook DLL that wrote the last of `messages`.
fn last_build(messages: &[&str]) -> Option<String> {
    let mut newest_first = messages.iter().rev();
    let id = newest_first.find_map(|message| message.strip_prefix(BUILD))?;
    Some(id.trim().to_string())
}

/// The crash a problem report is about: with a dump the one in the dump, so
/// that the two never disagree, else the one Studio asked about
/// (`asked_about`, a notice's ID). Windows' dump of Studio itself is of the
/// panic asked about: a panic ends Studio, and the notice comes at the next
/// start.
pub fn of_report(
    logs_dir: &Path,
    asked_about: Option<&str>,
    files: &[ReportFile],
) -> Option<CrashSite> {
    let dump = files.iter().find(|f| f.kind == ReportFileKind::CrashDump);
    let id = match dump {
        Some(dump) if dump.name.to_lowercase().starts_with(STUDIO_DUMP_PREFIX) => {
            asked_about.filter(|id| id.starts_with(PANIC_ID_PREFIX))?
        }
        Some(dump) => &dump.name,
        None => asked_about?,
    };
    find(logs_dir, id)
}

fn hook_log(logs_dir: &Path, day: &str) -> Option<String> {
    // Read as bytes: a line can hold a demo's name in another code page.
    let bytes = std::fs::read(logs_dir.join(format!("{HOOK_MODULE}_{day}.log"))).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// A `CRASH:` or `HANG:` block of the hook log.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Block {
    /// Its first line, after the word.
    pub(super) head: String,
    /// The `module+offset` of each stack line.
    frames: Vec<String>,
    /// The build of the hook DLL that wrote it.
    build: Option<String>,
}

impl Block {
    /// The block whose dump line names `dump_name`, or `None` when no line
    /// does.
    ///
    /// A crash's dump line ends with `; fault (<code>) at <place>`. The block
    /// above it describes the same fault only when its first line has that code
    /// and place: the hook logs a block only for some codes and only for its
    /// first few faults, so the nearest block may be an earlier fault's. Then
    /// the dump line's own fault is all there is, as `exception <code> at
    /// <place>`. A dump line without the fault (an older hook, a freeze) takes
    /// the nearest block.
    pub(super) fn of_dump(hook_log: &str, word: &str, dump_name: &str) -> Option<Self> {
        let dump_line = |message: &str| {
            let rest = message.strip_prefix(word);
            rest.is_some_and(|rest| rest.starts_with(DUMP) && rest.contains(dump_name))
        };
        let messages: Vec<&str> = hook_log.lines().filter_map(hook_message).collect();
        let end = messages.iter().position(|message| dump_line(message))?;
        let above = &messages[..end];
        let fault = messages[end]
            .rsplit_once(DUMP_FAULT_MARK)
            .map(|(_, fault)| fault.trim());
        let build = last_build(above);
        let lines: Vec<&str> = above
            .iter()
            .filter_map(|message| message.strip_prefix(word))
            .collect();
        let head_at = lines.iter().rposition(|line| !line.starts_with(CONTINUED));
        let head = head_at.map(|at| lines[at].trim_start());
        match (head_at, head, fault) {
            (Some(at), Some(head), _) if fault.is_none_or(|f| head.contains(f)) => Some(Self {
                head: head.to_string(),
                frames: lines[at + 1..]
                    .iter()
                    .filter_map(|line| frame(line))
                    .collect(),
                build,
            }),
            (_, _, Some(fault)) => Some(Self {
                head: fault_text(fault),
                frames: Vec::new(),
                build,
            }),
            _ => None,
        }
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

/// The `module+offset` of a block's stack line (`   [esp+0x01c] hw.dll+0x1 in
/// Host_Frame+0x2`), or `None` for its other lines.
fn frame(line: &str) -> Option<String> {
    let (_, place) = line.trim_start().strip_prefix('[')?.split_once("] ")?;
    place_in_a_module(place)
}

/// The `module+0x<offset>` that `text` starts with, in lower case: Windows
/// gives a module's name in the case it was loaded by.
fn place_in_a_module(text: &str) -> Option<String> {
    let place = text.split_whitespace().next()?.to_ascii_lowercase();
    let (module, offset) = place.split_once("+0x")?;
    let is_a_place = !module.is_empty() && u64::from_str_radix(offset, 16).is_ok();
    is_a_place.then_some(place)
}

fn module_of(place: &str) -> &str {
    place.split_once('+').map_or(place, |(module, _)| module)
}

fn is_windows_own(place: &str) -> bool {
    SYSTEM_MODULES.contains(&module_of(place))
}

/// Whether `place` is in the text `DPrintf` prints ([`DPRINTF_BUFFERS`]).
fn is_printed_text(place: &str) -> bool {
    let offset = place
        .strip_prefix("hw.dll+0x")
        .and_then(|digits| u32::from_str_radix(digits, 16).ok());
    offset.is_some_and(|offset| {
        DPRINTF_BUFFERS
            .iter()
            .any(|&start| (start..start + DPRINTF_BUFFER_BYTES).contains(&offset))
    })
}

/// The place a block's first line names, and its first place outside Windows'
/// modules: where it stopped, or else on its stack.
fn places(block: &Block) -> (Option<String>, Option<String>) {
    let stopped = block
        .head
        .split_once(" at ")
        .and_then(|(_, place)| place_in_a_module(place));
    let own = stopped
        .iter()
        .chain(&block.frames)
        .find(|place| !is_windows_own(place) && !is_printed_text(place))
        .cloned();
    (stopped, own)
}

/// `place` as reports are grouped by it: the hook DLL's with the `build` it is
/// in, since the next one has something else at that offset. Studio can have
/// been updated since the crash, so its own version doesn't say.
fn grouped(place: String, build: Option<&str>) -> String {
    if module_of(&place).starts_with(HOOK_MODULE) {
        format!("{place} in {}", build.unwrap_or("an unknown build"))
    } else {
        place
    }
}

fn game_crash(block: &Block) -> CrashSite {
    let (stopped, own) = places(block);
    let kind = CrashKind::GameCrash;
    let stopped_in = stopped.as_deref().map(module_of);
    if stopped_in == Some("ucrtbase.dll") && is_the_print_crash(block) {
        return CrashSite {
            kind,
            place: "ucrtbase.dll".to_string(),
            known: Some(HLTV_PRINT_CAUSE),
        };
    }
    let place = own.unwrap_or_else(|| {
        let module = stopped_in.unwrap_or("no module");
        format!("{module}, no frame of ours")
    });
    CrashSite {
        kind,
        known: known_cause(&place),
        place: grouped(place, block.build.as_deref()),
    }
}

/// Whether this is #1851: a small number read as a pointer, with `DPrintf`'s
/// text on the stack.
fn is_the_print_crash(block: &Block) -> bool {
    let read = block
        .head
        .split_once("reading 0x")
        .and_then(|(_, digits)| u64::from_str_radix(digits.trim(), 16).ok());
    read.is_some_and(|address| address < SMALL_ADDRESS)
        && block.frames.iter().any(|f| is_printed_text(f))
}

fn game_freeze(block: &Block) -> CrashSite {
    let place = if block.head.contains(TEST_FREEZE_MARK) {
        "ds_debug_hang_test".to_string()
    } else {
        let (stopped, own) = places(block);
        let place = own.or(stopped);
        place.map_or_else(
            || "stack not read".to_string(),
            |place| grouped(place, block.build.as_deref()),
        )
    };
    CrashSite {
        kind: CrashKind::GameFreeze,
        place,
        known: None,
    }
}

/// Studio's panic `id`, by the source line it is at. Its message can hold what
/// the user had open, so it is no part of the place.
fn studio_panic(logs_dir: &Path, day: &str, id: &str) -> Option<CrashSite> {
    let date = NaiveDate::parse_from_str(day, "%Y%m%d").ok()?;
    let log = std::fs::read_to_string(logs_dir.join(format!("activity_{day}.md"))).ok()?;
    let detail = studio_panics(&log, date)
        .into_iter()
        .find(|notice| notice.id == id)?
        .detail?;
    // `<message> at <file>:<line>:<column> (thread <name>)`
    let (before, _) = detail.rsplit_once(" (thread ")?;
    let (_, location) = before.rsplit_once(" at ")?;
    let (line, _column) = location.rsplit_once(':')?;
    let names: Vec<&str> = line.split(['\\', '/']).collect();
    let kept = &names[names.len().saturating_sub(SOURCE_PATH_NAMES)..];
    Some(CrashSite {
        kind: CrashKind::StudioPanic,
        place: kept.join("/"),
        known: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use std::sync::atomic::{AtomicU32, Ordering};

    const DUMP: &str = "crash_20261220_021143_42.dmp";
    const FREEZE_DUMP: &str = "hang_20261220_021143_42.dmp";

    /// The site of `id` with `lines` as the hook log's messages that day.
    fn in_hook_log(id: &str, lines: &[&str]) -> Option<CrashSite> {
        // Tests run side by side, and each needs a folder of its own.
        static FOLDERS: AtomicU32 = AtomicU32::new(0);
        let number = FOLDERS.fetch_add(1, Ordering::Relaxed);
        let dir = Scratch::new(format!("crash_site_hook_log_{number}"));
        let log: String = lines
            .iter()
            .map(|line| format!("[02:11:43.132] [demo 4.912] [dodstudio_goldsrc_hooks] {line}\n"))
            .collect();
        std::fs::write(dir.path().join("dodstudio_goldsrc_hooks_20261220.log"), log).unwrap();
        find(dir.path(), id)
    }

    fn crash_at(head: &str, frames: &[&str]) -> CrashSite {
        let dump = format!("CRASH:   dump D:\\logs\\dumps\\{DUMP} (31.4 MB)");
        let frames: Vec<String> = frames
            .iter()
            .enumerate()
            .map(|(n, f)| format!("CRASH:   [esp+{:#05x}] {f}", n * 4))
            .collect();
        let mut lines = vec![head, "CRASH:   eip=0x1 esp=0x2"];
        lines.extend(frames.iter().map(String::as_str));
        lines.push(&dump);
        in_hook_log(DUMP, &lines).unwrap()
    }

    #[test]
    fn a_crash_in_the_game_is_at_its_module_and_offset() {
        let site = crash_at(
            "CRASH: access violation (0xc0000005) at hw.dll+0x6c839 (0x1a6c839) -- writing 0x0",
            &["client.dll+0x1"],
        );
        assert_eq!(site.kind, CrashKind::GameCrash);
        assert_eq!(site.place, "hw.dll+0x6c839");
        assert_eq!(site.known_issue(), Some("#384"));
    }

    #[test]
    fn a_crash_studio_does_not_know_has_a_place_and_no_cause() {
        let site = crash_at(
            "CRASH: access violation (0xc0000005) at Client.dll+0x99 (0x1a00099)",
            &[],
        );
        assert_eq!(site.place, "client.dll+0x99");
        assert_eq!(site.known, None);
        assert_eq!(site.known_issue(), None);
    }

    #[test]
    fn a_crash_inside_windows_is_at_the_first_place_outside_it() {
        let site = crash_at(
            "CRASH: access violation (0xc0000005) at ntdll.dll+0x4a2 (0x77) -- reading 0xdeadbeef",
            &["KERNELBASE.dll+0x5", "hw.dll+0x6c3ae0", "hw.dll+0x285ef"],
        );
        assert_eq!(site.place, "hw.dll+0x285ef");
    }

    #[test]
    fn a_crash_with_only_windows_on_its_stack_is_at_the_module() {
        let site = crash_at(
            "CRASH: access violation (0xc0000005) at ntdll.dll+0x4a2 (0x77)",
            &["kernel32.dll+0x5"],
        );
        assert_eq!(site.place, "ntdll.dll, no frame of ours");
        let nowhere = crash_at(
            "CRASH: access violation (0xc0000005) at 0x12 (no module)",
            &[],
        );
        assert_eq!(nowhere.place, "no module, no frame of ours");
    }

    #[test]
    fn a_call_through_a_bad_pointer_is_at_the_caller() {
        let site = crash_at(
            "CRASH: access violation (0xc0000005) at 0x12 (no module) -- executing (DEP) 0x12",
            &["client.dll+0x77"],
        );
        assert_eq!(site.place, "client.dll+0x77");
    }

    #[test]
    fn the_print_crash_is_known_by_what_it_read_and_the_text_on_the_stack() {
        let print =
            "CRASH: access violation (0xc0000005) at ucrtbase.dll+0x4a2 (0x77) -- reading 0x20";
        let site = crash_at(print, &["hw.dll+0x6c3ae0", "hw.dll+0x285ef"]);
        assert_eq!(site.place, "ucrtbase.dll");
        assert_eq!(site.known_issue(), Some("#1851"));
        // Without the text it is any other crash in the C runtime.
        let other = crash_at(print, &["hw.dll+0x285ef"]);
        assert_eq!(other.place, "hw.dll+0x285ef");
        assert_eq!(other.known, None);
    }

    #[test]
    fn a_crash_in_the_hook_dll_is_told_apart_by_the_build_that_crashed() {
        let dump = format!("CRASH:   dump D:\\logs\\dumps\\{DUMP} (31.4 MB)");
        let crash =
            "CRASH: access violation (0xc0000005) at dodstudio_goldsrc_hooks_910.dll+0x12 (0x77)";
        let builds = [
            "goldsrc-hooks build 0.10.0+aaaaaaaaa",
            "goldsrc-hooks build 0.10.0+bbbbbbbbb",
            "goldsrc-hooks build 0.10.0+ccccccccc",
        ];
        let site = in_hook_log(DUMP, &[builds[0], builds[1], crash, &dump, builds[2]]);
        assert_eq!(
            site.unwrap().place,
            "dodstudio_goldsrc_hooks_910.dll+0x12 in 0.10.0+bbbbbbbbb"
        );
        // No log says which build it was: not that it was the same one.
        let site = in_hook_log(DUMP, &[crash, &dump, builds[2]]);
        assert_eq!(
            site.unwrap().place,
            "dodstudio_goldsrc_hooks_910.dll+0x12 in an unknown build"
        );
        // The game's own offsets are the same in every one.
        let in_the_game = "CRASH: access violation (0xc0000005) at hw.dll+0x1 (0x77)";
        let site = in_hook_log(DUMP, &[builds[0], in_the_game, &dump]);
        assert_eq!(site.unwrap().place, "hw.dll+0x1");
    }

    #[test]
    fn a_game_that_ran_past_midnight_has_the_build_from_the_day_before() {
        let dir = Scratch::new("crash_site_midnight");
        let write = |day: &str, messages: &str| {
            let name = format!("dodstudio_goldsrc_hooks_{day}.log");
            std::fs::write(dir.path().join(name), messages).unwrap();
        };
        write(
            "20261130",
            "[1] [dodstudio_goldsrc_hooks] goldsrc-hooks build 0.10.0+aaaaaaaaa\n",
        );
        write(
            "20261201",
            "[1] [dodstudio_goldsrc_hooks] CRASH: access violation at dodstudio_goldsrc_hooks.dll+0x12 (0x1)\n\
             [1] [dodstudio_goldsrc_hooks] CRASH:   dump D:\\d\\crash_20261201_010000_1.dmp (1.0 MB)\n",
        );
        let site = find(dir.path(), "crash_20261201_010000_1.dmp").unwrap();
        assert_eq!(
            site.place,
            "dodstudio_goldsrc_hooks.dll+0x12 in 0.10.0+aaaaaaaaa"
        );
    }

    #[test]
    fn a_dump_of_another_fault_than_the_block_above_is_at_its_own() {
        let dump = format!(
            "CRASH:   dump D:\\d\\{DUMP} (31.4 MB); fault (0xe06d7363) at client.dll+0x12a (0x2)"
        );
        let site = in_hook_log(
            DUMP,
            &[
                "CRASH: access violation (0xc0000005) at hw.dll+0x1 (0x1)",
                "CRASH:   [esp+0x000] hw.dll+0x2",
                &dump,
            ],
        );
        assert_eq!(site.unwrap().place, "client.dll+0x12a");
    }

    #[test]
    fn a_freeze_is_at_the_first_place_outside_windows() {
        let dump = format!("HANG:   dump D:\\logs\\dumps\\{FREEZE_DUMP} (31.4 MB)");
        let site = in_hook_log(
            FREEZE_DUMP,
            &[
                "HANG: no frame for 10.0 s (engine thread 42) at ntdll.dll+0x7 (0x77)",
                "HANG:   eip=0x1",
                "HANG:   [ebp#00] kernel32.dll+0x3",
                "HANG:   [ebp#01] hw.dll+0x44 in Host_Frame+0x4",
                &dump,
            ],
        )
        .unwrap();
        assert_eq!(site.kind, CrashKind::GameFreeze);
        assert_eq!(site.place, "hw.dll+0x44");
    }

    #[test]
    fn a_freeze_made_to_test_and_one_with_no_stack_are_told_apart() {
        let dump = format!("HANG:   dump D:\\logs\\dumps\\{FREEZE_DUMP} (31.4 MB)");
        let place = |head: &str| in_hook_log(FREEZE_DUMP, &[head, &dump]).unwrap().place;
        assert_eq!(
            place(
                "HANG: no frame for 10.0 s (engine thread 42, made on purpose by ds_debug_hang_test) at hw.dll+0x7 (0x77)"
            ),
            "ds_debug_hang_test"
        );
        assert_eq!(
            place(
                "HANG: no frame for 10.0 s (engine thread 42) -- its stack could not be read (thread not opened or not suspended)"
            ),
            "stack not read"
        );
    }

    #[test]
    fn a_studio_crash_is_at_its_source_line_without_the_message_or_the_folders() {
        let dir = Scratch::new("crash_site_panic");
        let line = crate::messages::problem_report::STUDIO_PANIC_MARK;
        std::fs::write(
            dir.path().join("activity_20261220.md"),
            format!(
                "* [09:15:02] {line}no file D:\\Jane\\a.dem at x at C:\\Jane\\dod-studio\\studio\\src-tauri\\src\\lib.rs:12:5 (thread main)\n"
            ),
        )
        .unwrap();
        let site = find(dir.path(), "panic-20261220-091502").unwrap();
        assert_eq!(site.kind, CrashKind::StudioPanic);
        assert_eq!(site.place, "src-tauri/src/lib.rs:12");
        assert_eq!(find(dir.path(), "panic-20261220-101010"), None);
        // Windows' dump of Studio, from the same panic, goes with it.
        let dump = ReportFile {
            path: dir.path().join("dod-studio.exe.42.dmp"),
            name: "dod-studio.exe.42.dmp".into(),
            kind: ReportFileKind::CrashDump,
            size_bytes: 1,
            modified_unix_secs: 0,
            kept_bytes: None,
        };
        let asked = Some("panic-20261220-091502");
        assert_eq!(of_report(dir.path(), asked, &[dump]), Some(site));
    }

    #[test]
    fn what_no_log_describes_has_no_place() {
        let dir = Scratch::new("crash_site_none");
        for id in [
            DUMP,
            "hl.exe.42.dmp",
            "crash_1.dmp",
            "crash_..\\..\\a_1.dmp",
            "panic-日本語-1",
            "",
        ] {
            assert_eq!(find(dir.path(), id), None, "{id}");
        }
        assert_eq!(in_hook_log(DUMP, &["level: maps/dod_anzio.bsp"]), None);
    }

    #[test]
    fn a_report_is_about_the_crash_in_its_dump_or_the_one_asked_about() {
        let dir = Scratch::new("crash_site_report");
        let day = |date: &str, offset: &str| {
            let text = format!(
                "[1] [dodstudio_goldsrc_hooks] CRASH: access violation at hw.dll+{offset} (0x1)\n\
                 [1] [dodstudio_goldsrc_hooks] CRASH:   dump D:\\d\\crash_{date}_1_1.dmp (1.0 MB)\n"
            );
            let name = format!("dodstudio_goldsrc_hooks_{date}.log");
            std::fs::write(dir.path().join(name), text).unwrap();
        };
        day("20261220", "0x1");
        day("20261221", "0x2");
        let dump = |name: &str| ReportFile {
            path: dir.path().join(name),
            name: name.into(),
            kind: ReportFileKind::CrashDump,
            size_bytes: 1,
            modified_unix_secs: 0,
            kept_bytes: None,
        };
        let place = |asked: Option<&str>, files: &[ReportFile]| {
            of_report(dir.path(), asked, files).map(|site| site.place)
        };
        let asked = Some("crash_20261220_1_1.dmp");
        let later = [dump("crash_20261221_1_1.dmp")];
        assert_eq!(place(asked, &later).as_deref(), Some("hw.dll+0x2"));
        assert_eq!(place(None, &later).as_deref(), Some("hw.dll+0x2"));
        // No log describes Windows' own dump of the game, which can be of
        // another crash than the one asked about.
        assert_eq!(place(asked, &[dump("hl.exe.42.dmp")]), None);
        assert_eq!(place(asked, &[dump("dod-studio.exe.42.dmp")]), None);
        assert_eq!(place(asked, &[]).as_deref(), Some("hw.dll+0x1"));
        assert_eq!(place(None, &[]), None);
    }
}
