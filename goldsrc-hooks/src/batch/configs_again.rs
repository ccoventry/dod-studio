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
//! 1. `exec autoexec.cfg`, and a frame later `exec config.cfg`, the order the
//!    game runs them in at start (`docs/goldsrc_dod_quirks.md`, "Command
//!    Precedence");
//! 2. [`SETTLE_FRAMES`] frames, so they have run. The engine runs what is
//!    left in its buffer first when a long config doesn't fit beside it: the
//!    next config, or the demo's load, if they were sent together;
//! 3. the DoD Studio window's saved settings, which the game got once, after
//!    its configs;
//! 4. Studio's own lines for the batch ([`AFTER_LINE`]), the values Initial
//!    Commands set among them, at most [`FRAME_BYTES`] a frame: the engine
//!    drops what doesn't fit its buffer, and the load would be last in it;
//! 5. the demo's `viewdemo`, whose map cfgs (`map_cfgs.rs`) still run after
//!    all of these, and once it has loaded its init commands.
//!
//! The rerun belongs to the batch, not to `viewdemo`, so a config that plays
//! a demo can't start it again.
//!
//! Studio asks for it with a line in the batch file, and only for configs
//! with no line that shouldn't run twice (`native::game_config::repeat_risks`).
//! Both lines are comments to a hook DLL without this.

use super::{BATCH, Batch, Phase, load, run, trace};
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

/// The most Studio's lines take of the engine's 16,384 byte command buffer in
/// one frame, with room left for the saved settings, the load and whatever
/// else is in it.
const FRAME_BYTES: usize = 8 * 1024;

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

/// The configs the game folder or its `_addon` has, so a missing one prints
/// no "couldn't exec".
fn present() -> Vec<&'static str> {
    #[cfg(test)]
    return super::tests::present_configs();
    #[cfg(not(test))]
    {
        let folders = crate::map_cfgs::search_folders(&crate::texture_hires::game_dir());
        CONFIGS
            .into_iter()
            .filter(|cfg| folders.iter().any(|dir| dir.join(cfg).is_file()))
            .collect()
    }
}

/// The configs to run: those [`present`], or none while the setting isn't
/// `on`.
pub(super) fn to_run(on: bool, present: impl FnOnce() -> Vec<&'static str>) -> Vec<&'static str> {
    if on { present() } else { Vec::new() }
}

/// Starts sending the configs ahead of `batch`'s current demo, whose load
/// then waits for them ([`poll`]). False when there is nothing to send: the
/// batch didn't ask, the setting is off or the game has neither config.
pub(super) fn send(batch: &mut Batch) -> bool {
    if batch.plan.after_configs.is_none() {
        return false;
    }
    let on = SETTING.on();
    let configs = to_run(on, present);
    if configs.is_empty() {
        // Once a batch, at its first demo.
        if batch.at == 0 {
            trace(&not_run_again(on));
        }
        return false;
    }
    trace(&format!(
        "demo {} of {}: running {} again",
        batch.at + 1,
        batch.plan.demos.len(),
        configs.join(", ")
    ));
    send_next(batch, configs);
    true
}

/// The log's line for a batch that asked and doesn't get the configs: the
/// setting is off, or `on` with no config to run.
pub(super) fn not_run_again(on: bool) -> String {
    let why = if on {
        "the game folder has neither".to_string()
    } else {
        format!("{NAME} is 0")
    };
    format!(
        "{} don't run again before each demo: {why}",
        CONFIGS.join(" and ")
    )
}

/// Sends the first of `configs`; the rest wait for their own frame.
fn send_next(batch: &mut Batch, mut configs: Vec<&'static str>) {
    if !configs.is_empty() {
        run(&format!("exec {}", configs.remove(0)));
    }
    batch.phase = Phase::Configs {
        left: configs,
        frames: 0,
    };
}

/// One frame of the wait: sends the next config of `left`, or `frames` frames
/// after the last one starts on the settings that go on top of them.
pub(super) fn poll(guard: &mut Option<Batch>, left: Vec<&'static str>, frames: u32) {
    let Some(batch) = guard.as_mut() else { return };
    if !left.is_empty() {
        send_next(batch, left);
        return;
    }
    if frames < SETTLE_FRAMES {
        batch.phase = Phase::Configs { left, frames };
        return;
    }
    let saved = crate::studio_panel::send_saved_settings_again();
    trace(&format!(
        "then the DoD Studio window's saved settings ({saved}) and Studio's lines ({})",
        batch.plan.after_configs.iter().flatten().count()
    ));
    send_after(guard, 0);
}

/// Sends a frame's worth of the batch's lines, past the first `sent` that are
/// out already, and the demo's load with the last of them.
pub(super) fn send_after(guard: &mut Option<Batch>, sent: usize) {
    let Some(batch) = guard.as_mut() else { return };
    let lines = batch.plan.after_configs.as_deref().unwrap_or_default();
    let left = lines.get(sent..).unwrap_or_default();
    let now = fits_a_frame(left);
    for line in &left[..now] {
        run(line);
    }
    if now < left.len() {
        batch.phase = Phase::AfterConfigs { sent: sent + now };
    } else {
        load(guard);
    }
}

/// How many of `lines` go in one frame: up to [`FRAME_BYTES`], and always at
/// least one, so a long line can't stop the batch.
fn fits_a_frame(lines: &[String]) -> usize {
    let mut bytes = 0;
    lines
        .iter()
        .take_while(|line| {
            let first = bytes == 0;
            bytes += line.len() + 1;
            first || bytes <= FRAME_BYTES
        })
        .count()
}

/// Whether the configs are on their way, or the lines after them are, so a
/// setting Studio keeps on for the batch can read as a config left it.
pub(crate) fn settling() -> bool {
    BATCH.try_lock().is_ok_and(|guard| {
        guard
            .as_ref()
            .is_some_and(|batch| settles(&batch.phase, batch.plan.after_configs.is_some()))
    })
}

/// [`settling`] for a batch in `phase` that `asked` for the configs. The last
/// lines run on the frame after the load is sent, so its first frame counts.
pub(super) fn settles(phase: &Phase, asked: bool) -> bool {
    match phase {
        Phase::Configs { .. } | Phase::AfterConfigs { .. } => true,
        Phase::Loading { frames, .. } => asked && *frames < SETTLE_FRAMES,
        _ => false,
    }
}
