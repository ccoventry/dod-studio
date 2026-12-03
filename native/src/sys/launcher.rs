//! Starts the HLAE launcher so the game outlives a dev Studio (#545), and
//! tracks the launcher however it was started.
//!
//! An installed Studio spawns HLAE as its child, as it always has. A Studio
//! in a job that ends its processes when it closes (`cargo run`, so every
//! `npm run tauri dev`; `sys::job`) would take the game down with it, since
//! hl.exe joins the job through HLAE. There the launcher is started outside
//! the job: with `CREATE_BREAKAWAY_FROM_JOB` when the job allows it (cargo's
//! doesn't), else through WMI (`sys::wmi_launch`). A WMI-started launcher is
//! not Studio's child, so it is tracked by its pid in the process list, the
//! way hl.exe already is.

use std::process::{Child, Command};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use sysinfo::{Pid, System};

/// `CREATE_BREAKAWAY_FROM_JOB`.
#[cfg(windows)]
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
/// `ERROR_ACCESS_DENIED`: what a job without `BREAKAWAY_OK` answers.
#[cfg(windows)]
const ACCESS_DENIED: i32 = 5;
/// How long a killed launcher Studio doesn't own has to leave the list.
const KILL_WAIT: Duration = Duration::from_secs(2);

/// Why [`Launcher::spawn_unless_cancelled`] failed when the launch was
/// cancelled, inside its [`std::io::ErrorKind::Interrupted`] error: the
/// launcher WMI had started by then (already ended), if any. A caller ends a
/// game that launcher may have started only when there was one: with none,
/// any new hl.exe is someone else's (#1213).
#[derive(Debug)]
pub struct LaunchCancelled {
    pub started: Option<u32>,
}

impl LaunchCancelled {
    /// The cancel `error` carries, when it is one.
    pub fn of(error: &std::io::Error) -> Option<&Self> {
        error.get_ref()?.downcast_ref()
    }
}

impl std::fmt::Display for LaunchCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cancelled while the launcher was starting")
    }
}

impl std::error::Error for LaunchCancelled {}

/// The HLAE launcher a launch started.
pub struct Launcher {
    kind: Kind,
}

enum Kind {
    /// Studio's own child: waited on through its handle.
    Child(Child),
    /// Started through WMI: found by pid and executable name. `_hold` keeps
    /// the pid from going to another process while Studio goes by it.
    Detached {
        pid: u32,
        exe_name: String,
        _hold: PidHold,
    },
}

impl Launcher {
    /// Starts `cmd`, outside Studio's job when that job would end it when
    /// Studio closes. May set `cmd`'s creation flags, so callers set none.
    ///
    /// This is the launch that brings the game forward, for a game the user
    /// opened (Launch Game, Review, Launch Preview): when the launcher was
    /// started through WMI, the game it starts is brought to the front once
    /// its window shows, as Studio's own child would come
    /// (`sys::bring_forward`). [`Launcher::spawn_unless_cancelled`] never
    /// does.
    pub fn spawn(cmd: &mut Command) -> std::io::Result<Self> {
        let launch = crate::sys::bring_forward::ThisLaunch::starting_now();
        let launcher = Self::spawn_unless_cancelled(cmd, &AtomicBool::new(false))?;
        if let Kind::Detached { pid, exe_name, .. } = &launcher.kind {
            crate::sys::bring_forward::when_shown(launch, *pid, exe_name.clone());
        }
        Ok(launcher)
    }

    /// [`Launcher::spawn`] for a launch the user can cancel (a capture
    /// batch). A cancel while WMI is starting the launcher ends whatever it
    /// started and fails with [`std::io::ErrorKind::Interrupted`]; it never
    /// falls back to starting another (follows #1198).
    ///
    /// Never brings the game forward: it opens wherever Windows puts it, and
    /// a batch keeps it behind (#434). [`Launcher::spawn`] is the one that
    /// brings it forward. Ends an older launch's bring-forward watch first,
    /// so that watch never brings this launch's game forward.
    pub fn spawn_unless_cancelled(cmd: &mut Command, cancel: &AtomicBool) -> std::io::Result<Self> {
        crate::sys::bring_forward::end_older_watches();
        if !crate::sys::job::kills_children_on_close() {
            return cmd.spawn().map(Self::child);
        }
        if let Some(child) = spawn_breaking_away(cmd)? {
            crate::log_markdown(crate::messages::LAUNCH_OUTSIDE_JOB);
            return Ok(Self::child(child));
        }
        let exe_name = crate::sys::wmi_launch::exe_name(cmd);
        match crate::sys::wmi_launch::spawn(cmd, cancel) {
            Ok(pid) => {
                let hold = PidHold::open(pid);
                crate::log_markdown(&crate::messages::launch_through_wmi(pid));
                Ok(Self {
                    kind: Kind::Detached {
                        pid,
                        exe_name,
                        _hold: hold,
                    },
                })
            }
            Err(crate::sys::wmi_launch::WmiLaunchError::Cancelled(started)) => {
                if let Some(pid) = started {
                    kill_detached(pid, &exe_name);
                }
                crate::log_markdown(&crate::messages::launch_cancelled_in_wmi(
                    std::path::Path::new(cmd.get_program()).display(),
                    started,
                ));
                Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    LaunchCancelled { started },
                ))
            }
            Err(e) => {
                crate::log_markdown(&crate::messages::launch_wmi_failed_fell_back(
                    std::path::Path::new(cmd.get_program()).display(),
                    e,
                ));
                cmd.spawn().map(Self::child)
            }
        }
    }

    fn child(child: Child) -> Self {
        Self {
            kind: Kind::Child(child),
        }
    }

    /// The launcher's process id.
    pub fn id(&self) -> u32 {
        match &self.kind {
            Kind::Child(child) => child.id(),
            Kind::Detached { pid, .. } => *pid,
        }
    }

    /// How the launcher exited, once it has; `None` while it runs. A launcher
    /// Studio doesn't own is looked for in `sys`, which the caller refreshes.
    pub fn exit_status(&mut self, sys: &System) -> std::io::Result<Option<String>> {
        match &mut self.kind {
            Kind::Child(child) => Ok(child.try_wait()?.map(|status| status.to_string())),
            Kind::Detached { pid, exe_name, .. } => Ok((!is_running_in(sys, *pid, exe_name))
                .then(|| "unknown: started through WMI".to_string())),
        }
    }

    /// Ends the launcher and waits for it to go.
    pub fn kill(&mut self) {
        match &mut self.kind {
            Kind::Child(child) => {
                // A launcher that already exited can't be killed, and that is
                // the outcome wanted.
                let _ = child.kill();
                let _ = child.wait();
            }
            Kind::Detached { pid, exe_name, .. } => kill_detached(*pid, exe_name),
        }
    }
}

/// Spawns `cmd` with `CREATE_BREAKAWAY_FROM_JOB`. `Ok(None)` when the job
/// doesn't allow it, so another route is tried.
#[cfg(windows)]
fn spawn_breaking_away(cmd: &mut Command) -> std::io::Result<Option<Child>> {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(CREATE_BREAKAWAY_FROM_JOB);
    match cmd.spawn() {
        Ok(child) => Ok(Some(child)),
        Err(e) if e.raw_os_error() == Some(ACCESS_DENIED) => {
            cmd.creation_flags(0);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

#[cfg(not(windows))]
fn spawn_breaking_away(_cmd: &mut Command) -> std::io::Result<Option<Child>> {
    Ok(None)
}

/// Whether `pid` is still the process named `exe_name`. A pid now held by
/// another process means the launcher has gone.
pub(crate) fn is_running_in(sys: &System, pid: u32, exe_name: &str) -> bool {
    sys.process(Pid::from_u32(pid))
        .is_some_and(|process| crate::sys::process::is_named(process, &[exe_name]))
}

/// Ends launcher `pid` and polls until it has left the process list, for at
/// most [`KILL_WAIT`]. A pid that is no longer the launcher is left alone.
fn kill_detached(pid: u32, exe_name: &str) {
    let mut sys = crate::sys::process::snapshot();
    if !is_running_in(&sys, pid, exe_name) {
        return;
    }
    crate::sys::process::kill_pid(pid);
    let since = Instant::now();
    while since.elapsed() < KILL_WAIT {
        crate::sys::process::refresh(&mut sys);
        if !is_running_in(&sys, pid, exe_name) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    crate::log_markdown(&crate::messages::launcher_still_running(
        pid,
        KILL_WAIT.as_secs(),
    ));
}

/// An open handle to a launcher Studio started through WMI and so has no
/// handle to (#1627). Windows doesn't give a pid to another process while a
/// handle to it is open, so a launcher that exits can't hand its pid, and
/// with it the games and injectors Studio reads as that launcher's, to
/// another `hlae.exe`. Null when the process couldn't be opened (gone
/// already): the pid is then tracked by name alone, as before.
struct PidHold(isize);

impl PidHold {
    #[cfg(windows)]
    fn open(pid: u32) -> Self {
        /// All a handle needs to keep the process object, and its pid.
        const SYNCHRONIZE: u32 = 0x0010_0000;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            // The signature `child_job.rs` declares: one per import.
            fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
        }
        // SAFETY: a plain open; the handle is closed in `Drop`.
        Self(unsafe { OpenProcess(SYNCHRONIZE, 0, pid) } as isize)
    }

    #[cfg(not(windows))]
    fn open(_pid: u32) -> Self {
        Self(0)
    }

    /// Whether the handle is open.
    #[cfg(test)]
    fn is_held(&self) -> bool {
        self.0 != 0
    }
}

impl Drop for PidHold {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.0 != 0 {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
            }
            // SAFETY: our own handle, closed once.
            unsafe { CloseHandle(self.0 as *mut std::ffi::c_void) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WMI-started launcher's pid is held open from the start (#1627); a
    /// pid with no process holds nothing.
    #[test]
    fn a_detached_launchers_pid_is_held() {
        assert!(PidHold::open(std::process::id()).is_held());
        assert!(!PidHold::open(u32::MAX - 2).is_held());
    }

    /// A detached launcher is running while its pid has its name, and gone
    /// once the pid has another name: the test binary stands in for it.
    #[test]
    fn tracks_a_detached_launcher_by_pid_and_name() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let sys = crate::sys::process::snapshot();
        let mut running = Launcher {
            kind: Kind::Detached {
                pid: std::process::id(),
                exe_name: name,
                _hold: PidHold::open(std::process::id()),
            },
        };
        assert_eq!(running.exit_status(&sys).unwrap(), None);
        assert_eq!(running.id(), std::process::id());
        let mut renamed = Launcher {
            kind: Kind::Detached {
                pid: std::process::id(),
                exe_name: "no-such-launcher-dodstudio.exe".to_string(),
                _hold: PidHold::open(std::process::id()),
            },
        };
        assert!(renamed.exit_status(&sys).unwrap().is_some());
        // Not this process's name, so it is never ended.
        renamed.kill();
    }

    /// A batch's launch ends an older launch's bring-forward watch, even when
    /// the launcher fails to start: a missing program stands in for it.
    #[test]
    fn a_batch_launch_ends_an_older_bring_forward_watch() {
        let before = crate::sys::bring_forward::current_turn();
        let missing = std::env::temp_dir().join("no-such-launcher-dodstudio.exe");
        let started =
            Launcher::spawn_unless_cancelled(&mut Command::new(missing), &AtomicBool::new(false));
        assert!(started.is_err());
        assert!(crate::sys::bring_forward::current_turn() > before);
    }
}
