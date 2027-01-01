//! Finding running processes by executable name (`hl.exe`, `hlae.exe`, OBS).
//!
//! Most callers only need names and pids, so the snapshot refreshes the
//! process list alone -- no command lines, environments, CPU, memory or
//! disks, which `System::new_all()` used to gather on every check. Only
//! [`running_games`] reads more, and only for the games.

use std::time::{Duration, Instant};

use sysinfo::{
    Pid, Process, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind,
};

/// A process list with names and pids only. Call [`refresh`] to update it.
pub fn snapshot() -> System {
    System::new_with_specifics(RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()))
}

/// Re-reads the process list of a [`snapshot`], dropping exited processes.
pub fn refresh(sys: &mut System) {
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
}

/// Whether `process`'s executable is one of `names` (case-insensitive).
pub fn is_named(process: &Process, names: &[&str]) -> bool {
    let name = process.name().to_string_lossy();
    names.iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Whether any process in `sys` is one of `names`.
pub fn any_named(sys: &System, names: &[&str]) -> bool {
    sys.processes().values().any(|p| is_named(p, names))
}

/// Whether a process named one of `names` is running right now.
pub fn is_running(names: &[&str]) -> bool {
    any_named(&snapshot(), names)
}

/// The pids of every running process named one of `names`.
pub fn pids_named(names: &[&str]) -> Vec<u32> {
    pids_named_in(&snapshot(), names)
}

/// The pids of every process in `sys` named one of `names`.
pub fn pids_named_in(sys: &System, names: &[&str]) -> Vec<u32> {
    sys.processes()
        .values()
        .filter(|p| is_named(p, names))
        .map(|p| p.pid().as_u32())
        .collect()
}

/// The pids of every process in `sys` named one of `names` whose parent is
/// `parent`, so one launcher's helpers are told apart from another's.
pub fn children_named_in(sys: &System, names: &[&str], parent: u32) -> Vec<u32> {
    sys.processes()
        .values()
        .filter(|p| is_named(p, names) && p.parent().map(|pp| pp.as_u32()) == Some(parent))
        .map(|p| p.pid().as_u32())
        .collect()
}

/// Whether `parent` has a running child whose name is none of `names`, or
/// `None` when it isn't in the process list itself.
pub fn has_child_besides(parent: u32, names: &[&str]) -> Option<bool> {
    let sys = snapshot();
    let parent = Pid::from_u32(parent);
    let started = sys.process(parent)?.start_time();
    // Linux, where only tests run, lists a process's threads as its children.
    Some(sys.processes().values().any(|p| {
        p.parent() == Some(parent)
            && can_be_child(p.start_time(), started)
            && p.thread_kind().is_none()
            && !is_named(p, names)
    }))
}

/// Whether a process that names a parent's ID can be its child, by when each
/// started: one from before it names an earlier process, which had the ID
/// before Windows gave it out again.
fn can_be_child(started: u64, parent_started: u64) -> bool {
    started >= parent_started
}

/// The game's executable. HLAE starts it, so Studio finds it by name rather
/// than owning a handle to it.
pub const GAME_EXE: &str = "hl.exe";

/// The pids of every running game -- the processes Studio could be talking
/// to. `hlae.exe` is left out: it is the launcher, not the game.
pub fn game_pids() -> Vec<u32> {
    pids_named(&[GAME_EXE])
}

/// The pids of every game in `sys`.
pub fn game_pids_in(sys: &System) -> Vec<u32> {
    pids_named_in(sys, &[GAME_EXE])
}

/// One `hl.exe` in the process list. Its start time tells the game apart
/// from a later process Windows gives the same pid (#1213).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameProcess {
    pub pid: u32,
    /// Seconds since the epoch, as Windows reports it; 0 when it can't be read.
    pub started: u64,
}

/// Every game in `sys`, with its start time.
pub fn games_in(sys: &System) -> Vec<GameProcess> {
    sys.processes()
        .values()
        .filter(|p| is_named(p, &[GAME_EXE]))
        .map(|p| GameProcess {
            pid: p.pid().as_u32(),
            started: p.start_time(),
        })
        .collect()
}

/// One game and the process that started it, as Windows recorded it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameAndParent {
    pub game: GameProcess,
    /// The parent's pid. Windows keeps it after the parent exits, so the
    /// HLAE launcher that started a game still names it once it has gone.
    pub parent: Option<u32>,
}

/// Every game in `sys`, with its start time and parent (#1627).
pub fn games_and_parents_in(sys: &System) -> Vec<GameAndParent> {
    named_with_parents_in(sys, &[GAME_EXE])
}

/// Every process in `sys` named one of `names`, with its start time and
/// parent. The parent comes from the process list (Toolhelp's
/// `th32ParentProcessID` in sysinfo 0.39), which keeps naming a parent that
/// has exited: the launch error-box watcher relies on that to know a game as
/// its launcher's after HLAE is gone.
pub fn named_with_parents_in(sys: &System, names: &[&str]) -> Vec<GameAndParent> {
    sys.processes()
        .values()
        .filter(|p| is_named(p, names))
        .map(|p| GameAndParent {
            game: GameProcess {
                pid: p.pid().as_u32(),
                started: p.start_time(),
            },
            parent: p.parent().map(|pp| pp.as_u32()),
        })
        .collect()
}

/// Every running game, with its start time.
pub fn games() -> Vec<GameProcess> {
    games_in(&snapshot())
}

/// Whether `sys` holds a running game.
pub fn is_game_in(sys: &System) -> bool {
    any_named(sys, &[GAME_EXE])
}

/// The `injector.exe` processes the HLAE launcher `launcher_pid` started to
/// hook the game, while they are still running.
pub fn injector_pids_in(sys: &System, launcher_pid: u32) -> Vec<u32> {
    children_named_in(sys, &["injector.exe"], launcher_pid)
}

/// How long an ended process has to leave the process list: `taskkill /F`
/// returns once Windows accepts the request, not when the process is gone.
pub const KILL_WAIT: Duration = Duration::from_secs(2);

/// Ends `pid` and polls the process list until it is gone, for at most
/// `wait`. True when it is gone (a pid that was not running counts), false
/// when it was still listed after `wait`.
pub fn kill_pid_and_wait(pid: u32, wait: Duration) -> bool {
    kill_pid(pid);
    let mut sys = snapshot();
    wait_until(wait, Duration::from_millis(50), || {
        refresh(&mut sys);
        sys.process(Pid::from_u32(pid)).is_none()
    })
}

/// Calls `is_done` now and every `step` until it says true or `wait` has
/// passed: true when it said true.
fn wait_until(wait: Duration, step: Duration, mut is_done: impl FnMut() -> bool) -> bool {
    let since = Instant::now();
    loop {
        if is_done() {
            return true;
        }
        if since.elapsed() >= wait {
            return false;
        }
        std::thread::sleep(step);
    }
}

/// Asks Windows to end process `pid` (`taskkill /F /PID`), with no console
/// window, and logs a refusal of a process still running (#2148): a game
/// taskkill can't end is left running after its batch, and the log is where
/// that shows. A game already ending refuses too (Windows won't end a process
/// that is terminating): one gone by the time the process list is read isn't
/// logged, but one still there, held open by its error box, is.
pub fn kill_pid(pid: u32) {
    let mut cmd = std::process::Command::new("taskkill");
    cmd.args(["/F", "/PID", &pid.to_string()]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(super::CREATE_NO_WINDOW);
    }
    let still_running = || {
        let mut sys = snapshot();
        refresh(&mut sys);
        sys.process(Pid::from_u32(pid)).is_some()
    };
    let why = match cmd.output() {
        Ok(out) => taskkill_refusal(
            out.status.code(),
            &String::from_utf8_lossy(&out.stderr),
            still_running,
        ),
        Err(e) => Some(e.to_string()),
    };
    if let Some(why) = why {
        crate::log_markdown(&crate::messages::taskkill_failed(pid, why));
    }
}

/// taskkill's exit code for a process that isn't running: the usual case
/// for a game that closed on its own moments before, and no failure.
const TASKKILL_NOT_FOUND: i32 = 128;

/// Why a taskkill that ended with `code` and printed `stderr` did not end a
/// process `still_running` says is there, or `None` when it did, the process
/// was already gone, or it is gone now. The exit code is always given: the
/// message is in the PC's own language, and may not decode as UTF-8.
fn taskkill_refusal(
    code: Option<i32>,
    stderr: &str,
    still_running: impl FnOnce() -> bool,
) -> Option<String> {
    if matches!(code, Some(0 | TASKKILL_NOT_FOUND)) || !still_running() {
        return None;
    }
    let code = code.map_or_else(|| "no exit code".to_string(), |c| format!("exit code {c}"));
    let text = stderr.trim();
    Some(if text.is_empty() {
        code
    } else {
        format!("{text} ({code})")
    })
}

/// The pids of the other processes running the very file `exe`: this
/// Studio's other windows, when `exe` is its own. Copies of Studio elsewhere
/// (another install, a build of the source) don't count, and nor does one
/// whose path Windows won't say, such as another account's.
pub fn others_running(exe: &std::path::Path) -> Vec<u32> {
    let Some(name) = exe.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Vec::new();
    };
    // The file itself: one started through a link or a `subst` drive has
    // another path, and is the same one to an installer.
    let file = |path: &std::path::Path| {
        let found = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        found.to_string_lossy().to_lowercase()
    };
    let own = file(exe);
    launches_of(&[&name])
        .into_iter()
        .filter(|p| p.pid != std::process::id())
        .filter(|p| {
            p.exe
                .as_ref()
                .is_some_and(|e| file(std::path::Path::new(e)) == own)
        })
        .map(|p| p.pid)
        .collect()
}

/// Every running game with its image path, command line and environment,
/// which say what it was launched with (#666; the environment carries the
/// hook's data folder, #1923). Those are read for the games alone: reading
/// them opens each process, which is not worth doing for every one.
pub fn running_games() -> Vec<crate::patch::launch_settings::RunningGame> {
    launches_of(&[GAME_EXE])
}

/// [`running_games`] for any process names: a test reads itself, and a WMI
/// launch looks for the launcher it may have started (`sys::wmi_launch`).
pub(crate) fn launches_of(names: &[&str]) -> Vec<crate::patch::launch_settings::RunningGame> {
    let mut sys = snapshot();
    let pids: Vec<Pid> = pids_named_in(&sys, names)
        .into_iter()
        .map(Pid::from_u32)
        .collect();
    if pids.is_empty() {
        return Vec::new();
    }
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::Always)
            .with_cmd(UpdateKind::Always)
            .with_environ(UpdateKind::Always),
    );
    pids.iter()
        .filter_map(|pid| sys.process(*pid))
        .map(|p| crate::patch::launch_settings::RunningGame {
            pid: p.pid().as_u32(),
            exe: p.exe().map(|e| e.to_string_lossy().into_owned()),
            cmd: p
                .cmd()
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
            // Read by `launch_settings::check_running_game`, only when Studio
            // launches with a hook DLL.
            hook: Default::default(),
            data_dir: crate::patch::launch_settings::hook_data_dir_in(p.environ()),
        })
        .collect()
}

/// Ends game `pid` and polls until it has left the process list, so a launch
/// straight after does not meet the engine's one-instance check. True once it
/// is gone, false if it is still there after `timeout`. A pid that is no
/// longer a game is left alone: Windows may have given it to another process.
pub fn close_game(pid: u32, timeout: Duration) -> bool {
    let is_game = |sys: &System| {
        sys.process(Pid::from_u32(pid))
            .is_some_and(|p| is_named(p, &[GAME_EXE]))
    };
    let mut sys = snapshot();
    if !is_game(&sys) {
        return true;
    }
    kill_pid(pid);
    let since = Instant::now();
    loop {
        refresh(&mut sys);
        if !is_game(&sys) {
            // The mouse it confined stays confined otherwise (#1095).
            if !is_game_in(&sys) {
                crate::sys::cursor_clip::release();
            }
            return true;
        }
        if since.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_for_a_process_to_go_stops_at_the_cap() {
        let step = Duration::from_millis(5);
        let mut looks = 0;
        assert!(wait_until(Duration::from_secs(5), step, || {
            looks += 1;
            looks == 3
        }));
        assert_eq!(looks, 3);
        let started = Instant::now();
        assert!(!wait_until(Duration::from_millis(60), step, || false));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    /// The pid is gone from the list when the call returns, not just asked
    /// to end (#1624).
    #[test]
    fn an_ended_process_is_gone_when_the_call_returns() {
        let child = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("ping starts");
        let pid = child.id();
        // Closes Studio's handle: an open one keeps a dead process's pid.
        drop(child);
        assert!(snapshot().process(Pid::from_u32(pid)).is_some());
        assert!(kill_pid_and_wait(pid, KILL_WAIT));
        assert!(snapshot().process(Pid::from_u32(pid)).is_none());
        // Already gone: true at once.
        assert!(kill_pid_and_wait(pid, KILL_WAIT));
    }

    /// The test binary itself is a running process, found by its own name.
    #[test]
    fn finds_this_process_by_name() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().to_uppercase();
        let pids = pids_named(&[&name]);
        assert!(pids.contains(&std::process::id()), "{name}: {pids:?}");
        assert!(!is_running(&["no-such-process-dodstudio.exe"]));
    }

    /// The image path and command line are read: the test binary finds
    /// its own.
    #[test]
    fn reads_a_process_image_and_command_line() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let me = launches_of(&[&name])
            .into_iter()
            .find(|p| p.pid == std::process::id())
            .expect("the test process is listed");
        let read = std::path::PathBuf::from(me.exe.expect("an image path"));
        assert_eq!(
            read.file_name().map(|n| n.to_ascii_lowercase()),
            exe.file_name().map(|n| n.to_ascii_lowercase())
        );
        assert!(!me.cmd.is_empty());
    }

    /// A second window of this very program is found, and this one isn't
    /// counted: a copy of the test binary stands in for both.
    #[test]
    fn finds_another_process_of_the_same_file() {
        const AS_SECOND: &str = "DODSTUDIO_TEST_SECOND_WINDOW";
        if std::env::var_os(AS_SECOND).is_some() {
            std::thread::sleep(Duration::from_secs(20));
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let mut second = std::process::Command::new(&exe)
            .args([
                "--exact",
                "sys::process::tests::finds_another_process_of_the_same_file",
            ])
            .env(AS_SECOND, "1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let found = others_running(&exe);
        // The same file by another path.
        let folder = exe.parent().unwrap();
        let round = folder.join("..").join(folder.file_name().unwrap());
        let found_round = others_running(&round.join(exe.file_name().unwrap()));
        let elsewhere = others_running(&exe.with_file_name("no-such-folder").join("x.exe"));
        second.kill().unwrap();
        second.wait().unwrap();
        assert!(found.contains(&second.id()), "{found:?}");
        assert_eq!(found_round, found);
        assert!(!found.contains(&std::process::id()));
        assert!(elsewhere.is_empty());
    }

    /// A pid that isn't a game is never ended: this test binary survives
    /// being named, and counts as already closed.
    #[test]
    fn close_game_leaves_other_processes_alone() {
        assert!(close_game(std::process::id(), Duration::from_millis(10)));
    }

    /// Children are matched by parent pid as well as name: the test binary
    /// is a child of its own parent, and of no other process.
    #[test]
    fn finds_children_by_name_and_parent() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let sys = snapshot();
        let me = std::process::id();
        let parent = sys
            .process(sysinfo::Pid::from_u32(me))
            .and_then(|p| p.parent())
            .map(|p| p.as_u32())
            .expect("the test process has a parent");
        assert!(children_named_in(&sys, &[&name], parent).contains(&me));
        assert!(!children_named_in(&sys, &[&name], me).contains(&me));
        assert!(children_named_in(&sys, &["no-such-process-dodstudio.exe"], parent).is_empty());
        assert!(pids_named_in(&sys, &[&name]).contains(&me));
        assert_eq!(has_child_besides(parent, &[]), Some(true));
        // No process has this ID (`process_activity`'s tests say why).
        assert_eq!(has_child_besides(u32::MAX, &[]), None);
    }

    #[test]
    fn a_process_older_than_its_parent_is_no_child_of_it() {
        assert!(can_be_child(100, 100));
        assert!(can_be_child(101, 100));
        assert!(!can_be_child(99, 100));
    }

    /// The parent and start time read with a process are the ones Windows
    /// has for it (#1627): the test binary and the process that ran it.
    #[test]
    fn reads_a_process_with_its_parent_and_start_time() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let sys = snapshot();
        let me = std::process::id();
        let found = named_with_parents_in(&sys, &[&name]);
        let mine = found
            .iter()
            .find(|p| p.game.pid == me)
            .expect("the test process is listed");
        let process = sys.process(sysinfo::Pid::from_u32(me)).unwrap();
        assert_eq!(mine.parent, process.parent().map(|p| p.as_u32()));
        assert!(mine.parent.is_some());
        assert!(mine.game.started > 0);
        assert!(games_and_parents_in(&sys).iter().all(|g| g.game.pid != me));
    }

    #[test]
    fn a_taskkill_refusal_is_reported_and_a_process_already_gone_is_not() {
        let running = || true;
        assert_eq!(taskkill_refusal(Some(0), "", running), None);
        assert_eq!(
            taskkill_refusal(
                Some(TASKKILL_NOT_FOUND),
                "ERROR: The process \"42\" not found.",
                running
            ),
            None
        );
        assert_eq!(
            taskkill_refusal(Some(1), "ERROR: Access is denied.\r\n", running).as_deref(),
            Some("ERROR: Access is denied. (exit code 1)")
        );
        assert_eq!(
            taskkill_refusal(Some(1), "  ", running).as_deref(),
            Some("exit code 1")
        );
        assert_eq!(
            taskkill_refusal(None, "", running).as_deref(),
            Some("no exit code")
        );
    }

    /// A process already terminating refuses taskkill and is gone a moment
    /// later: nothing to report.
    #[test]
    fn a_refusal_of_a_process_now_gone_is_not_reported() {
        assert_eq!(
            taskkill_refusal(Some(1), "ERROR: Access is denied.", || false),
            None
        );
    }

    /// The exit code [`kill_pid`] reads as "already gone" is the one taskkill
    /// gives for a pid that isn't running.
    #[cfg(windows)]
    #[test]
    fn taskkill_says_128_for_a_process_that_is_not_running() {
        use std::os::windows::process::CommandExt;
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "exit", "0"])
            .creation_flags(super::super::CREATE_NO_WINDOW)
            .spawn()
            .expect("cmd starts");
        let pid = child.id();
        child.wait().expect("cmd ends");
        drop(child);
        let out = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .creation_flags(super::super::CREATE_NO_WINDOW)
            .output()
            .expect("taskkill runs");
        assert_eq!(out.status.code(), Some(TASKKILL_NOT_FOUND));
    }
}
