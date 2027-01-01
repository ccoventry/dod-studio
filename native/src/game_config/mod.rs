//! What the game's own configs and the app's init commands say about a
//! capture: the read-only `.cfg` scan, the report built from it, and the
//! values a batch resolves from both (the capture FOV, the decal ring,
//! separate HUD streams, sound export, the final init commands) (#604).
//!
//! The game's `.cfg` files are the user's: everything here detects and warns,
//! nothing writes one.

pub mod capture_fov;
pub mod cfg_report;
pub mod cfg_scan;
pub mod cfg_warn;
pub mod command_mask;
pub mod console_line;
pub mod console_prefix;
pub mod cvar_defaults;
pub mod decal_ring;
pub mod init_commands;
mod init_stated;
pub mod separate_hud;
pub mod sound_export;
pub mod values_view;

use crate::patch::types::PatcherConfig;

pub use capture_fov::{capture_fov, capture_fov_resolved, capture_fov_stated_by_init};
pub use cfg_scan::{CfgScan, CvarSetting, WATCHED_CVARS, scan as scan_game_cfgs};
pub use decal_ring::{ring_limit, ring_limit_from_game_config, ring_limit_stated_by_init};
pub use init_commands::{final_init_commands, fit_jobs_to_patched_batch, too_long_commands};
pub use init_stated::{FollowedExecsHold, hold_followed_execs};
pub use separate_hud::separate_hud;

/// The mod folder holding the game's configs, for a configured `hl.exe`.
pub(super) fn game_dir_for(config: &PatcherConfig) -> Option<std::path::PathBuf> {
    let dir = crate::shared::paths::mod_dir_for_exe(std::path::Path::new(&config.game_path))?;
    dir.is_dir().then_some(dir)
}
