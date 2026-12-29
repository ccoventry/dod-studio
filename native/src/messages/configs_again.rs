//! The activity log on the game's configs running again before each demo of
//! a Seek Between Clips batch (`patch/configs_again.rs`).

use crate::game_config::repeat_risks::RepeatRisk;

/// The batch asks for it.
pub fn configs_run_again() -> String {
    format!(
        "Before each demo the game runs autoexec.cfg and config.cfg again, so every demo starts from the same settings ({} 0 in the console turns this off)",
        crate::patch::configs_again::SETTING
    )
}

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
