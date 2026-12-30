//! What a running process has done so far, and whether it is doing anything
//! now: how `hlcr::ffmpeg_stall` tells an FFmpeg that stands still from one
//! that is only slow.

use std::time::Duration;

/// One look at a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// CPU time used since it started, all threads together.
    pub cpu: Duration,
    /// Bytes read and written since it started, files and pipes.
    pub bytes: u64,
    /// A thread that is at work, by its state and its wait reason as Windows
    /// numbers them. `None` when every thread waits for another thread, a timer
    /// or a program. At work is one that runs, waits for its turn on a busy
    /// CPU, waits inside Windows for a drive (a write to a slow USB stick, a
    /// file being closed, a virus scanner), or is paused.
    pub at_work: Option<(u32, u32)>,
}

/// `pid`'s activity, or `None` when it can't be read. Lists every process on
/// the PC, a few milliseconds: not for every turn of a loop.
pub fn activity(pid: u32) -> Option<Activity> {
    os::activity(pid)
}

/// The parts of Windows' process list used here, by their offset on x64
/// (`SYSTEM_PROCESS_INFORMATION`, and the `SYSTEM_THREAD_INFORMATION`s after
/// it). One call gives all of it, the threads' states included, which nothing
/// documented does without opening every thread.
#[cfg(any(windows, test))]
mod process_list {
    use super::Activity;
    use std::time::Duration;

    const NEXT_ENTRY: usize = 0;
    const THREAD_COUNT: usize = 4;
    const USER_TIME: usize = 40;
    const KERNEL_TIME: usize = 48;
    const PROCESS_ID: usize = 80;
    /// Bytes read, written, and moved by other calls.
    const TRANSFER_COUNTS: [usize; 3] = [232, 240, 248];
    const FIRST_THREAD: usize = 256;
    const THREAD_SIZE: usize = 80;
    const THREAD_STATE: usize = 68;
    const WAIT_REASON: usize = 72;

    /// `KTHREAD_STATE`'s `Waiting`.
    const WAITING: u32 = 5;
    /// The `KWAIT_REASON`s of a thread that waits for something of the
    /// program's own: `DelayExecution`, `UserRequest`, `WrDelayExecution`,
    /// `WrUserRequest`, `WrQueue` (an idle thread pool), `WrKeyedEvent` and
    /// `WrAlertByThreadId` (locks and condition variables). A wait for a
    /// drive is `Executive` or a paging one, and any other counts as work too.
    const OWN_WAITS: [u32; 7] = [4, 6, 11, 13, 15, 21, 37];

    fn u32_at(list: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(list.get(at..at + 4)?.try_into().ok()?))
    }

    fn u64_at(list: &[u8], at: usize) -> Option<u64> {
        Some(u64::from_le_bytes(list.get(at..at + 8)?.try_into().ok()?))
    }

    /// `pid`'s activity in `list`, or `None` when it isn't there whole.
    pub(super) fn find(list: &[u8], pid: u32) -> Option<Activity> {
        let mut at = 0;
        while u64_at(list, at + PROCESS_ID)? != u64::from(pid) {
            match u32_at(list, at + NEXT_ENTRY)? {
                0 => return None,
                next => at += next as usize,
            }
        }
        // In units of 100 ns.
        let ticks = u64_at(list, at + USER_TIME)?.saturating_add(u64_at(list, at + KERNEL_TIME)?);
        let mut bytes = 0u64;
        for count in TRANSFER_COUNTS {
            bytes = bytes.saturating_add(u64_at(list, at + count)?);
        }
        let mut at_work = None;
        for n in 0..u32_at(list, at + THREAD_COUNT)? as usize {
            let thread = at + FIRST_THREAD + n * THREAD_SIZE;
            let state = u32_at(list, thread + THREAD_STATE)?;
            let reason = u32_at(list, thread + WAIT_REASON)?;
            if state != WAITING || !OWN_WAITS.contains(&reason) {
                at_work = Some((state, reason));
            }
        }
        Some(Activity {
            cpu: Duration::from_micros(ticks / 10),
            bytes,
            at_work,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A process entry with threads in these (state, wait reason)s.
        fn entry(pid: u64, next: u32, threads: &[(u32, u32)]) -> Vec<u8> {
            let mut out = vec![0; FIRST_THREAD + threads.len() * THREAD_SIZE];
            let mut put = |at: usize, value: &[u8]| {
                out[at..at + value.len()].copy_from_slice(value);
            };
            put(NEXT_ENTRY, &next.to_le_bytes());
            put(THREAD_COUNT, &(threads.len() as u32).to_le_bytes());
            put(USER_TIME, &20_000_000u64.to_le_bytes());
            put(KERNEL_TIME, &5_000_000u64.to_le_bytes());
            put(PROCESS_ID, &pid.to_le_bytes());
            for (count, bytes) in TRANSFER_COUNTS.into_iter().zip([100u64, 20, 3]) {
                put(count, &bytes.to_le_bytes());
            }
            for (n, (state, reason)) in threads.iter().enumerate() {
                let thread = FIRST_THREAD + n * THREAD_SIZE;
                put(thread + THREAD_STATE, &state.to_le_bytes());
                put(thread + WAIT_REASON, &reason.to_le_bytes());
            }
            out
        }

        #[test]
        fn a_process_is_found_past_the_others_with_what_it_did() {
            let mut list = entry(4, 256 + 80, &[(2, 0)]);
            list.extend(entry(70, 0, &[(5, 6), (5, 37), (5, 15)]));
            assert_eq!(
                find(&list, 70),
                Some(Activity {
                    cpu: Duration::from_millis(2500),
                    bytes: 123,
                    at_work: None
                })
            );
            assert_eq!(find(&list, 71), None);
            assert_eq!(find(&list[..list.len() - 20], 70), None);
        }

        /// One thread at work is enough: running, ready for a CPU that others
        /// hold, waiting for a drive (`Executive`), for memory paged out
        /// (`WrPageOut`), or suspended.
        #[test]
        fn a_thread_at_work_or_kept_from_it_is_no_rest() {
            for busy in [(2, 6), (1, 6), (5, 0), (5, 19), (5, 5)] {
                let list = entry(70, 0, &[(5, 6), busy, (5, 37)]);
                assert_eq!(find(&list, 70).unwrap().at_work, Some(busy));
            }
        }
    }
}

#[cfg(windows)]
mod os {
    use super::{Activity, process_list};

    /// `SystemProcessInformation`.
    const PROCESS_INFORMATION: i32 = 5;
    /// `STATUS_INFO_LENGTH_MISMATCH`: the list didn't fit.
    const DID_NOT_FIT: i32 = 0xC000_0004_u32 as i32;
    /// The list's room at first, and what is added to the size Windows asks
    /// for, since processes start between two calls.
    const ROOM: usize = 1024 * 1024;

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(
            class: i32,
            information: *mut std::ffi::c_void,
            length: u32,
            needed: *mut u32,
        ) -> i32;
    }

    pub fn activity(pid: u32) -> Option<Activity> {
        let mut room = ROOM;
        for _ in 0..4 {
            // u64s, for the alignment Windows wants.
            let mut list = vec![0u64; room / 8];
            let mut needed = 0u32;
            // SAFETY: `list` is as long as the length passed, and both
            // pointers outlive the call.
            let status = unsafe {
                NtQuerySystemInformation(
                    PROCESS_INFORMATION,
                    list.as_mut_ptr().cast(),
                    (list.len() * 8) as u32,
                    &raw mut needed,
                )
            };
            if status == DID_NOT_FIT {
                room = needed as usize + ROOM;
                continue;
            }
            if status < 0 {
                return None;
            }
            // SAFETY: any initialised u64 is eight valid bytes.
            let bytes =
                unsafe { std::slice::from_raw_parts(list.as_ptr().cast::<u8>(), list.len() * 8) };
            return process_list::find(bytes, pid);
        }
        None
    }
}

/// Only for tests: Studio runs on Windows. A thread that waits for a pipe
/// counts as at rest here, unlike there.
#[cfg(target_os = "linux")]
mod os {
    use super::Activity;
    use std::time::Duration;

    pub fn activity(pid: u32) -> Option<Activity> {
        let read = |name: &str| std::fs::read_to_string(format!("/proc/{pid}/{name}")).ok();
        // Past the name, which may hold spaces: the state, and the 12th and
        // 13th fields after it, the CPU time in 1/100 s.
        let stat = read("stat")?;
        let fields: Vec<&str> = stat.rsplit_once(") ")?.1.split(' ').collect();
        let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
        let bytes = read("io")?
            .lines()
            .filter_map(|l| l.strip_prefix("rchar: ").or(l.strip_prefix("wchar: ")))
            .filter_map(|n| n.parse::<u64>().ok())
            .sum();
        let mut at_work = None;
        for thread in std::fs::read_dir(format!("/proc/{pid}/task")).ok()? {
            // One that has ended since it was listed is no thread of it.
            if let Ok(stat) = std::fs::read_to_string(thread.ok()?.path().join("stat")) {
                let state = stat.rsplit_once(") ")?.1.chars().next()?;
                if state != 'S' {
                    at_work = Some((state.into(), 0));
                }
            }
        }
        Some(Activity {
            cpu: Duration::from_millis(ticks * 10),
            bytes,
            at_work,
        })
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    pub fn activity(_pid: u32) -> Option<super::Activity> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::activity;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    /// Whether `child` comes to be at rest, or not, as `wanted`, soon.
    fn settles(child: &Child, wanted: bool) -> bool {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            if activity(child.id()).is_some_and(|a| a.at_work.is_none() == wanted) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn shell(line: &str) -> Command {
        #[cfg(windows)]
        let (shell, flag) = ("cmd", "/c");
        #[cfg(not(windows))]
        let (shell, flag) = ("sh", "-c");
        let mut cmd = Command::new(shell);
        cmd.args([flag, line]).stdout(Stdio::null());
        cmd
    }

    /// This process: it has read its own files, uses more CPU as it goes, and
    /// the thread that asks runs.
    #[test]
    fn this_process_is_at_work() {
        let before = activity(std::process::id()).expect("this process can be read");
        assert!(before.bytes > 0 && before.at_work.is_some(), "{before:?}");
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            let now = activity(std::process::id()).unwrap();
            if now.cpu >= before.cpu + Duration::from_millis(100) {
                return;
            }
        }
        panic!("20 s of asking used no CPU");
    }

    #[test]
    fn a_program_that_waits_for_another_is_at_rest() {
        #[cfg(windows)]
        let line = "ping -n 20 127.0.0.1";
        #[cfg(not(windows))]
        let line = "sleep 20; true";
        let mut child = shell(line).stdin(Stdio::null()).spawn().unwrap();
        let rested = settles(&child, true);
        let _ = child.kill();
        let _ = child.wait();
        assert!(rested);
    }

    /// `set /p` waits inside Windows for a pipe, as a write waits for a drive.
    #[cfg(windows)]
    #[test]
    fn a_program_that_waits_for_windows_is_not_at_rest() {
        let mut child = shell("set /p x=").stdin(Stdio::piped()).spawn().unwrap();
        // Past its start-up, when it may be at rest or not.
        std::thread::sleep(Duration::from_secs(1));
        let seen: Vec<_> = (0..5)
            .map(|_| {
                std::thread::sleep(Duration::from_millis(50));
                activity(child.id())
            })
            .collect();
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            seen.iter()
                .all(|a| a.as_ref().is_some_and(|a| a.at_work.is_some())),
            "{seen:?}"
        );
    }

    #[test]
    fn a_process_that_is_not_there_cannot_be_read() {
        // Windows' process IDs are multiples of 4; Linux's stop below this.
        assert_eq!(activity(u32::MAX), None);
    }
}
