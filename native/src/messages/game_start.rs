//! Why the game, or a batch in it, could not be started: the WMI launch
//! (`sys/wmi_launch.rs`) and the hand-over over the command pipe
//! (`game_handoff.rs`).

use std::fmt::Display;

pub fn powershell_would_not_run(err: impl Display) -> String {
    format!("could not run PowerShell for WMI: {err}")
}

pub fn wmi_timed_out(secs: u64) -> String {
    format!("WMI did not start the process within {secs} s")
}

pub fn wmi_script_failed(text: impl Display) -> String {
    format!("PowerShell's WMI call failed: {text}")
}

pub fn wmi_refused(code: impl Display) -> String {
    format!("Win32_Process.Create refused with return value {code}")
}

pub fn wmi_unreadable(text: &str) -> String {
    format!("unreadable answer from WMI: {text:?}")
}

pub const WMI_CANCELLED: &str = "cancelled while WMI was starting the process";

pub fn stopped_taking_commands(pid: u32) -> String {
    format!("the game (PID {pid}) stopped taking commands before the batch could start")
}

pub fn batch_not_sent(err: impl Display) -> String {
    format!("could not start the batch in the game: {err}")
}

pub fn pipe_never_opened(secs: u64) -> String {
    format!(
        "the game never opened its command pipe in {secs} s, so the batch could not start. \
         Is the DoD Studio hook DLL turned on?"
    )
}
