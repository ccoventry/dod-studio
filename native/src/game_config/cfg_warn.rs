//! Reporting what the game's own configs set that the pipeline depends on.

use super::capture_fov::{capture_fov_resolved, fov_from_game_config};
use super::decal_ring::{ring_limit, ring_limit_from_game_config};
use super::init_commands::decal_pin;
use super::{cfg_scan, game_dir_for};
use crate::messages;
use crate::patch::types::PatcherConfig;

/// Report anything the game's configs set that the pipeline depends on.
///
/// Read-only, and advisory: the user's configs are theirs to change. This only
/// makes sure a value the app never hears about does not stay invisible.
pub(crate) fn warn_about_game_cfgs(config: &PatcherConfig) {
    let Some(dir) = game_dir_for(config) else {
        return;
    };
    let scan = cfg_scan::scan_cached(&dir);
    let found = scan.effective_settings();
    if found.is_empty() {
        return;
    }

    // Once per folder per run. This is called per demo, and a batch of forty
    // would otherwise write the same paragraph into the activity log forty
    // times — which is how a warning worth reading becomes one nobody reads.
    {
        static WARNED: std::sync::OnceLock<
            std::sync::RwLock<std::collections::HashSet<std::path::PathBuf>>,
        > = std::sync::OnceLock::new();
        let warned = WARNED.get_or_init(Default::default);
        let Ok(mut w) = warned.write() else {
            return;
        };
        if !w.insert(dir.clone()) {
            return;
        }
    }

    let lines: Vec<String> = found
        .iter()
        .map(|s| {
            format!(
                "`{} {}` in `{}` line {}",
                s.cvar,
                s.value,
                s.file_name(),
                s.line
            )
        })
        .collect();

    crate::log_markdown(&game_cfgs_line(config, &lines.join(", ")));
}

/// The game-configs line for `config`, listing `found`: it says the configs'
/// `r_decals` and FOV are the ones this capture uses only when the pipeline
/// reads them. The scan lists every watched cvar a config sets, but a value
/// such as `r_decals -1` or `mirv_fov 0` is no ring or FOV the pipeline reads,
/// so Studio's own is used instead, and the line names it (#2057's review).
/// Reads the (cached) config scan. Never writes a file.
fn game_cfgs_line(config: &PatcherConfig, found: &str) -> String {
    let ring = if ring_limit_from_game_config(config).is_some() {
        messages::GAME_CFGS_RING_IS_THE_CONFIGS.to_string()
    } else if let Some(pin) = decal_pin(config) {
        messages::game_cfgs_ring_pinned_by_studio(pin)
    } else {
        messages::game_cfgs_ring_is_studios(ring_limit(config))
    };
    let fov = if fov_from_game_config(config).is_some() {
        messages::GAME_CFGS_FOV_IS_THE_CONFIGS.to_string()
    } else {
        messages::game_cfgs_fov_is_studios(capture_fov_resolved(config))
    };
    messages::decal_flush_game_cfgs_set_values(found, ring, fov)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Scratch, fake_game};

    /// A game whose `config.cfg` runs `exec movie.cfg`, holding `movie_cfg`,
    /// with Flush Decals on, a default ring of 128 and no Initial Commands.
    fn game_with_movie_cfg(tag: &str, movie_cfg: &str) -> (Scratch, PatcherConfig) {
        let (root, exe) = fake_game(tag, "exec movie.cfg\n", Some(movie_cfg));
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            decal_ring_limit: 128,
            decal_flush: true,
            ..PatcherConfig::default()
        };
        (root, config)
    }

    #[test]
    fn the_game_cfgs_line_names_studios_r_decals_over_an_unreadable_one() {
        let (_root, config) = game_with_movie_cfg("warn_ring_unread", "r_decals -1\n");

        let line = game_cfgs_line(&config, "`r_decals -1` in `movie.cfg` line 1");

        assert!(line.contains("Studio adds `r_decals 128`"), "{line}");
        assert!(!line.contains("no `r_decals` of Studio's"), "{line}");
    }

    #[test]
    fn the_game_cfgs_line_says_a_readable_configs_r_decals_is_the_ring() {
        let (_root, config) = game_with_movie_cfg("warn_ring_read", "r_decals 300\n");

        let line = game_cfgs_line(&config, "`r_decals 300` in `movie.cfg` line 1");

        assert!(
            line.contains(messages::GAME_CFGS_RING_IS_THE_CONFIGS),
            "{line}"
        );
    }

    #[test]
    fn the_game_cfgs_line_names_the_fov_used_over_an_unreadable_one() {
        let (_root, config) = game_with_movie_cfg("warn_fov_unread", "mirv_fov 0\n");

        let line = game_cfgs_line(&config, "`mirv_fov 0` in `movie.cfg` line 1");

        assert!(
            line.contains(&messages::game_cfgs_fov_is_studios(config.capture_fov)),
            "{line}"
        );
        assert!(
            !line.contains(messages::GAME_CFGS_FOV_IS_THE_CONFIGS),
            "{line}"
        );
    }

    #[test]
    fn the_game_cfgs_line_says_a_readable_configs_fov_is_the_one_used() {
        let (_root, config) = game_with_movie_cfg("warn_fov_read", "mirv_fov 100\n");

        let line = game_cfgs_line(&config, "`mirv_fov 100` in `movie.cfg` line 1");

        assert!(
            line.contains(messages::GAME_CFGS_FOV_IS_THE_CONFIGS),
            "{line}"
        );
    }
}
