//! Minidumps of the game's own process, in the hook log's `dumps\` folder:
//! loading `MiniDumpWriteDump`, naming each dump so file order is time
//! order, and keeping only the newest few of each kind. `hang.rs` writes one
//! when the game stops drawing frames, `crash_dump.rs` when it crashes.

use std::ffi::c_void;

/// One kind of dump in [`dump_dir`]: its file name prefix and how many of
/// its kind are kept, the oldest going first.
pub(crate) struct DumpKind {
    pub(crate) prefix: &'static str,
    pub(crate) keep: usize,
}

const DUMP_SUFFIX: &str = ".dmp";
/// A dump being written: `<name>.part` until it is whole.
const PART_EXTENSION: &str = "dmp.part";

/// Where the dumps go: `dumps\` in the hook log's folder
/// (`<data folder>\logs\dumps\`, or under `DOD_STUDIO_LOG_DIR`), so
/// the log line that names a dump and the dump travel together when the
/// logs folder is zipped for a bug report.
fn dump_dir() -> Option<std::path::PathBuf> {
    crate::debug::log_dir().map(|dir| dir.join("dumps"))
}

/// `<prefix>YYYYMMDD_HHMMSS_<pid>.dmp` (`hang_`, `hangtest_`, `crash_`), so file order
/// is time order.
pub(crate) fn dump_file_name(
    prefix: &str,
    time: &windows_sys::Win32::Foundation::SYSTEMTIME,
    pid: u32,
) -> String {
    format!(
        "{prefix}{:04}{:02}{:02}_{:02}{:02}{:02}_{pid}{DUMP_SUFFIX}",
        time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
    )
}

/// Deletes all but the newest `keep` dumps of ours whose names start with
/// `prefix` in `dir`; other kinds' dumps are left alone.
pub(crate) fn prune_dumps(dir: &std::path::Path, prefix: &str, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dumps: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(DUMP_SUFFIX))
        })
        .collect();
    dumps.sort();
    if dumps.len() > keep {
        for old in &dumps[..dumps.len() - keep] {
            // Best-effort cleanup of a dump this module wrote.
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Deletes all but the newest `kind.keep - 1` of `kind`'s dumps, leaving
/// room for one more, for a writer whose own writes don't prune
/// (`Dumper::write` with `prune` false).
pub(crate) fn prune(kind: &DumpKind) {
    if let Some(dir) = dump_dir() {
        prune_dumps(&dir, kind.prefix, kind.keep.saturating_sub(1));
    }
}

/// Deletes `kind`'s dumps that were never finished (`.dmp.part`), left when
/// the game ended while one was being written.
pub(crate) fn remove_unfinished(kind: &DumpKind) {
    let Some(dir) = dump_dir() else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| is_unfinished(n, kind.prefix))
        {
            // Best-effort cleanup of a dump this module started.
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Whether `name` is an unfinished dump of the kind with `prefix`.
fn is_unfinished(name: &str, prefix: &str) -> bool {
    name.starts_with(prefix)
        && name
            .strip_suffix(PART_EXTENSION)
            .is_some_and(|stem| stem.ends_with('.'))
}

/// `MiniDumpWriteDump`, from the system's `dbghelp.dll`, loaded when the
/// hang watchdog or the crash dump writer starts (while nothing is wrong)
/// rather than imported, so the DLL's own load never depends on it.
pub(crate) struct Dumper {
    write_dump: MiniDumpWriteDumpFn,
    /// [`dump_type`], read once when the writer starts.
    dump_type: u32,
}

type MiniDumpWriteDumpFn = unsafe extern "system" fn(
    process: windows_sys::Win32::Foundation::HANDLE,
    process_id: u32,
    file: windows_sys::Win32::Foundation::HANDLE,
    dump_type: u32,
    exception: *const c_void,
    user_streams: *const c_void,
    callback: *const c_void,
) -> i32;

/// `MINIDUMP_EXCEPTION_INFORMATION`: the thread that faulted and its
/// exception, so a debugger opens a crash dump at the fault. Packed to 4 as
/// `dbghelp.h` declares it.
#[repr(C, packed(4))]
pub(crate) struct ExceptionInfo {
    pub(crate) thread_id: u32,
    /// The `EXCEPTION_POINTERS` the fault handler was given, in this process.
    pub(crate) pointers: *mut c_void,
    /// `FALSE`: `pointers` is an address in this process, not another's.
    pub(crate) client_pointers: i32,
}

/// What a dump on a player's PC holds: every thread's stack and context
/// (always), the loaded and unloaded modules, the memory the stacks point
/// into, handles, thread times and the list of memory regions (so a debugger
/// can tell freed from unmapped memory at a bad address). Enough for a
/// debugger or Sentry to give each thread's stack trace, in a few MB: a dump
/// stays well under the 40 MB Sentry takes, and five of them don't fill a
/// disk. Not the process and thread blocks (`MiniDumpWithProcessThreadData`):
/// they are small, but they hold the whole environment and command line. A
/// small dump can still name the user folder in handle and file paths, which
/// Report a problem masks in every dump it packs.
const SMALL_DUMP: u32 = 0x0000_0004 // MiniDumpWithHandleData
    | 0x0000_0020 // MiniDumpWithUnloadedModules
    | 0x0000_0040 // MiniDumpWithIndirectlyReferencedMemory
    | 0x0000_0800 // MiniDumpWithFullMemoryInfo
    | 0x0000_1000; // MiniDumpWithThreadInfo

/// The small dump plus the modules' data sections (`DemoPlayer.dll`'s and
/// the engine's globals) and the process's thread data: about 42 MB of the
/// game, too big for Sentry. Only with [`DETAILED_DUMPS_ENV`] set, for the
/// developer's own PC and tests that need the engine's state.
const DETAILED_DUMP: u32 = SMALL_DUMP
    | 0x0000_0001 // MiniDumpWithDataSegs
    | 0x0000_0100; // MiniDumpWithProcessThreadData

/// Set to `1` (`setx DOD_STUDIO_DETAILED_DUMPS 1`, then restart Studio, which
/// hands the game its environment) for [`DETAILED_DUMP`]s. Studio never sets
/// it, so players get [`SMALL_DUMP`]s.
const DETAILED_DUMPS_ENV: &str = "DOD_STUDIO_DETAILED_DUMPS";

/// The dump type for [`DETAILED_DUMPS_ENV`]'s value: detailed only for `1`.
fn dump_type(setting: Option<&std::ffi::OsStr>) -> u32 {
    if setting == Some(std::ffi::OsStr::new("1")) {
        DETAILED_DUMP
    } else {
        SMALL_DUMP
    }
}

impl Dumper {
    pub(crate) fn load() -> Option<Self> {
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExA,
        };
        // Safety: loads a system DLL by name; null on failure.
        let module = unsafe {
            LoadLibraryExA(
                c"dbghelp.dll".as_ptr().cast(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return None;
        }
        // Safety: looks up an export; None when it is missing.
        let proc = unsafe { GetProcAddress(module, c"MiniDumpWriteDump".as_ptr().cast()) }?;
        // Safety: MiniDumpWriteDump has this signature on every Windows.
        let write_dump: MiniDumpWriteDumpFn = unsafe { std::mem::transmute(proc) };
        Some(Self {
            write_dump,
            dump_type: dump_type(std::env::var_os(DETAILED_DUMPS_ENV).as_deref()),
        })
    }

    /// Writes a dump of this process; returns its path and size. With
    /// `exception`, the dump opens at that thread's fault in a debugger.
    pub(crate) fn write(
        &self,
        kind: &DumpKind,
        exception: Option<&ExceptionInfo>,
        prune: bool,
    ) -> Result<(std::path::PathBuf, u64), String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};

        let dir = dump_dir().ok_or("no log folder")?;
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        if prune {
            prune_dumps(&dir, kind.prefix, kind.keep.saturating_sub(1));
        }
        // Safety: fills a plain struct we own; cannot fail.
        let mut now = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now) };
        let pid = unsafe { GetCurrentProcessId() };
        let path = dir.join(dump_file_name(kind.prefix, &now, pid));
        // Written under a `.part` name and renamed when whole, so a dump cut
        // off mid-write (the process ending) is never taken for a finished
        // one by Report a problem or Studio's crash prompt.
        let part = path.with_extension(PART_EXTENSION);
        let file = std::fs::File::create(&part)
            .map_err(|e| format!("could not create {}: {e}", part.display()))?;
        let exception = exception.map_or(std::ptr::null(), |e| {
            (e as *const ExceptionInfo).cast::<c_void>()
        });
        // Safety: a valid process pseudo-handle and an open file handle; the
        // exception information, when given, outlives the call, and the
        // other two optional pointers are null.
        let ok = unsafe {
            (self.write_dump)(
                GetCurrentProcess(),
                pid,
                file.as_raw_handle(),
                self.dump_type,
                exception,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if ok == 0 {
            let error = std::io::Error::last_os_error();
            drop(file);
            // Best-effort cleanup of the empty file this wrote.
            let _ = std::fs::remove_file(&part);
            return Err(format!("MiniDumpWriteDump failed: {error}"));
        }
        let bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
        drop(file);
        std::fs::rename(&part, &path).map_err(|e| {
            format!(
                "could not rename {} to {}: {e}",
                part.display(),
                path.display()
            )
        })?;
        Ok((path, bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_setting_1_asks_for_detailed_dumps() {
        use std::ffi::OsStr;
        assert_eq!(dump_type(None), SMALL_DUMP);
        for other in ["", "0", "false", "yes"] {
            assert_eq!(dump_type(Some(OsStr::new(other))), SMALL_DUMP, "{other:?}");
        }
        assert_eq!(dump_type(Some(OsStr::new("1"))), DETAILED_DUMP);
    }

    #[test]
    fn a_small_dump_has_no_data_sections_or_process_blocks_and_a_detailed_one_adds_them() {
        // The data sections make a dump about 42 MB; the process blocks
        // hold the user and PC names.
        assert_eq!(SMALL_DUMP & (0x0000_0001 | 0x0000_0100), 0);
        assert_eq!(DETAILED_DUMP & SMALL_DUMP, SMALL_DUMP);
        assert_eq!(DETAILED_DUMP & 0x0000_0101, 0x0000_0101);
    }

    #[test]
    fn only_an_unfinished_dump_of_the_kind_is_unfinished() {
        assert!(is_unfinished("crash_20261220_090507_42.dmp.part", "crash_"));
        assert!(!is_unfinished("crash_20261220_090507_42.dmp", "crash_"));
        assert!(!is_unfinished("hang_20261220_090507_42.dmp.part", "crash_"));
        assert!(!is_unfinished("crash_notes.txtdmp.part", "crash_"));
    }

    /// `dbghelp.h` packs `MINIDUMP_EXCEPTION_INFORMATION` to 4: a DWORD, a
    /// pointer and a BOOL, 12 bytes on the 32-bit game. The layout only
    /// matters there.
    #[cfg(target_arch = "x86")]
    #[test]
    fn exception_info_has_dbghelps_layout() {
        assert_eq!(std::mem::size_of::<ExceptionInfo>(), 12);
        assert_eq!(std::mem::align_of::<ExceptionInfo>(), 4);
        assert_eq!(std::mem::offset_of!(ExceptionInfo, pointers), 4);
        assert_eq!(std::mem::offset_of!(ExceptionInfo, client_pointers), 8);
    }
}
