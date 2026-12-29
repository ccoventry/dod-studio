//! The activity log on the game's configs running again before each demo of
//! a Seek Between Clips batch (`patch/configs_again.rs`).

use crate::game_config::repeat_risks::RepeatRisk;

/// The batch asks for it. The hook's own log says what ran at each demo.
pub fn configs_run_again() -> String {
    format!(
        "Asked the game to run autoexec.cfg and config.cfg again before each demo, so every demo starts from the same settings ({} 0 typed in the game turns this off until the game closes)",
        crate::patch::configs_again::SETTING
    )
}

/// The hook DLL is from before this.
pub const HOOK_DLL_TOO_OLD: &str = "The game doesn't run its configs again before each demo of this batch: the hook DLL is an older one that can't. A setting changed in one demo can stay on in the next";

/// The batch leaves the configs as the game ran them at its start, because
/// of `risk`.
pub fn configs_run_once(risk: &RepeatRisk) -> String {
    let why = match risk {
        RepeatRisk::Command {
            command,
            file,
            line,
        } => format!(
            "line {line} of {} runs {command}, which shouldn't run at every demo",
            file.display()
        ),
        RepeatRisk::Unread { file } => {
            format!("{} could not be checked", file.display())
        }
    };
    format!(
        "The game doesn't run its configs again before each demo of this batch: {why}. A setting changed in one demo can stay on in the next"
    )
}
