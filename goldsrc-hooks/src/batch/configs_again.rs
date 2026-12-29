//! `ds_capture_rerun_configs`: runs the game's own start-up configs again
//! before each demo of a capture batch, so every demo starts from the same
//! settings.
//!
//! ## Why
//!
//! The game runs `autoexec.cfg` and `config.cfg` once, as it starts. A
//! setting only they state stays changed for every later demo once a clip's
//! Scheduled Commands, the player in the open game (#725) or a demo's own
//! recorded commands (#1441) change it: nothing sends the config's value again.
//!
//! ## Where it goes
//!
//! Before the demo loads, not with its init commands: `brightness` and
//! `gamma` only partly reach a map that has loaded (`map_cfgs.rs`). In order:
//!
//! 1. `exec autoexec.cfg`, then `exec config.cfg`, the order the game runs
//!    them in at start (`docs/goldsrc_dod_quirks.md`, "Command Precedence");
//! 2. [`SETTLE_FRAMES`] frames, so they have run. The engine runs what is
//!    left in its buffer first when a long config doesn't fit beside it, which
//!    would otherwise be the demo's load;
//! 3. the DoD Studio window's saved settings, which the game got once, after
//!    its configs;
//! 4. Studio's own lines for the batch ([`AFTER_LINE`]);
//! 5. the demo's `viewdemo`, whose map cfgs (`map_cfgs.rs`) still run after
//!    all of these, and once it has loaded its init commands.
//!
//! The rerun belongs to the batch, not to `viewdemo`, so a config that plays
//! a demo can't start it again.
//!
//! Studio asks for it with a line in the batch file, and only for configs
//! with no line that shouldn't run twice (`native::game_config::repeat_risks`).
//! Both lines are comments to a hook DLL without this.

use super::{Batch, Phase, load, run, trace};
use crate::names::console_name;
use crate::setting::Setting;

pub const NAME: &str = console_name!("capture_rerun_configs");

/// `ds_capture_rerun_configs`, or its default when the cvar could not be
/// registered. On by default: it runs only files a fresh game runs anyway,
/// and only in a batch whose file asks for it.
pub static SETTING: Setting = Setting::new(NAME, true);

/// The batch file's line that asks for the rerun
/// (`native::patch::configs_again::ASK_LINE`).
pub(super) const ASK_LINE: &str = "//configs";

/// What a line to run after the configs starts with
/// (`native::patch::configs_again::AFTER_LINE`).
pub(super) const AFTER_LINE: &str = "//after_configs\t";

/// The configs, in the order they run.
const CONFIGS: [&str; 2] = ["autoexec.cfg", "config.cfg"];

/// Frames between the configs and the demo's load. The engine runs its
/// command buffer once a frame, before the hook's own turn.
const SETTLE_FRAMES: u32 = 2;

/// Reads one of this module's lines into the plan's `lines`: `None` until the
/// batch asks for the rerun, then the lines to run after it. True when
/// `line` was one, so the batch file's reader is done with it.
pub(super) fn read_line(line: &str, lines: &mut Option<Vec<String>>) -> bool {
    if line == ASK_LINE {
        lines.get_or_insert_default();
        return true;
    }
    let Some(after) = line.strip_prefix(AFTER_LINE) else {
        return false;
    };
    if let Some(lines) = lines {
        lines.push(after.trim().to_string());
    }
    true
}

/// The `exec` lines to run now: one for each config the game folder or its
/// `_addon` has, so a missing one prints no "couldn't exec". None while the
/// setting is off.
fn exec_lines() -> Vec<String> {
    if !SETTING.on() {
        return Vec::new();
    }
    let folders = crate::map_cfgs::search_folders(&crate::texture_hires::game_dir());
    exec_lines_in(&folders)
}

/// [`exec_lines`], looking in `folders`.
fn exec_lines_in(folders: &[std::path::PathBuf]) -> Vec<String> {
    CONFIGS
        .iter()
        .filter(|cfg| folders.iter().any(|dir| dir.join(cfg).is_file()))
        .map(|cfg| format!("exec {cfg}"))
        .collect()
}

/// Sends the configs ahead of `batch`'s current demo, whose load then waits
/// for them ([`poll`]). False when there is nothing to send: the batch didn't
/// ask, the setting is off or the game has neither config.
pub(super) fn send(batch: &mut Batch) -> bool {
    if batch.plan.after_configs.is_none() {
        return false;
    }
    let configs = exec_lines();
    if configs.is_empty() {
        return false;
    }
    for line in &configs {
        run(line);
    }
    trace(&format!(
        "demo {} of {}: {} again, so it starts from their settings",
        batch.at + 1,
        batch.plan.demos.len(),
        configs.join(", ")
    ));
    batch.phase = Phase::Configs { frames: 0 };
    true
}

/// `frames` frames after [`send`]: waits, or once the configs have run sends
/// the settings that go on top of them and loads the demo.
pub(super) fn poll(guard: &mut Option<Batch>, frames: u32) {
    let Some(batch) = guard.as_mut() else { return };
    if frames < SETTLE_FRAMES {
        batch.phase = Phase::Configs { frames };
        return;
    }
    crate::studio_panel::send_saved_settings_again();
    for line in batch.plan.after_configs.iter().flatten() {
        run(line);
    }
    load(guard);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_configs_that_are_there_run_and_autoexec_first() {
        let root = std::env::temp_dir().join(format!("ds_configs_again_{}", std::process::id()));
        let folders = [root.join("dod_addon"), root.join("dod")];
        for folder in &folders {
            std::fs::create_dir_all(folder).unwrap();
        }
        assert!(exec_lines_in(&folders).is_empty());
        std::fs::write(folders[1].join("config.cfg"), "").unwrap();
        assert_eq!(exec_lines_in(&folders), ["exec config.cfg"]);
        std::fs::write(folders[0].join("autoexec.cfg"), "").unwrap();
        assert_eq!(
            exec_lines_in(&folders),
            ["exec autoexec.cfg", "exec config.cfg"]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
