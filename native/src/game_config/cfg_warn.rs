//! Reporting what the game's own configs set that the pipeline depends on.

use super::capture_fov::{capture_fov_resolved, capture_fov_stated_by_init, fov_from_game_config};
use super::decal_ring::{ring_limit, ring_limit_stated_by_init};
use super::init_commands::{DecalPin, decal_pin};
use super::{cfg_scan, game_dir_for};
use crate::messages::game_cfgs_line as messages;
use crate::patch::types::PatcherConfig;
use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Report anything the game's configs set that the pipeline depends on.
///
/// Read-only, and advisory: the user's configs are theirs to change. This only
/// makes sure a value the app never hears about does not stay invisible.
pub(crate) fn warn_about_game_cfgs(config: &PatcherConfig) {
    if let Some(line) = game_cfgs_line_once(config) {
        crate::log_markdown(&line);
    }
}

/// The game-configs line for `config`, unless the same line was already
/// written for its game folder. This is called per demo, and a batch of forty
/// would otherwise write the same paragraph into the activity log forty
/// times, which is how a warning worth reading becomes one nobody reads.
/// Keyed by the whole line as well as the folder, not only by what the
/// configs set: the line also names the ring and FOV the batch uses, and
/// those follow Initial Commands and Studio's own ring and FOV settings too.
/// Each batch reads the configs afresh (#2300), so anything the line states
/// that changed between batches is written again in the next one, and a
/// folder whose configs set nothing clears its mark.
fn game_cfgs_line_once(config: &PatcherConfig) -> Option<String> {
    let dir = game_dir_for(config)?;
    let line = found_text(&cfg_scan::scan_cached(&dir)).map(|found| game_cfgs_line(config, &found));
    line_once(&dir, line)
}

/// What `scan` sets that the pipeline depends on, as the warning lists it, or
/// `None` when it sets nothing.
fn found_text(scan: &cfg_scan::CfgScan) -> Option<String> {
    let found = scan.effective_settings();
    if found.is_empty() {
        return None;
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
    Some(lines.join(", "))
}

/// `line` unless it is the one last written for `dir`. `None` (the configs
/// set nothing) clears the folder's mark, so a value set again is written
/// again.
fn line_once(dir: &Path, line: Option<String>) -> Option<String> {
    static WARNED: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    let mut warned = lock_or_recover(WARNED.get_or_init(Default::default));
    let Some(line) = line else {
        warned.remove(dir);
        return None;
    };
    if warned.get(dir) == Some(&line) {
        return None;
    }
    warned.insert(dir.to_path_buf(), line.clone());
    Some(line)
}

/// The game-configs line for `config`, listing `found`: it says the configs'
/// `r_decals` and FOV are the ones this capture uses only when the pipeline
/// reads them. The scan lists every watched cvar a config sets, but a value
/// such as `r_decals -1` or `mirv_fov 0` is no ring or FOV the pipeline reads,
/// so Studio's own is used instead, and the line names it (#2057's review).
/// The ring clause follows [`decal_pin`], the `r_decals` the batch really
/// sends: a readable config value is named with the command that sends it
/// again after the demo loads, and when Initial Commands state one, Studio
/// sends none and the line names their ring, the one the flush is sized to.
/// The FOV clause follows `capture_fov_resolved`'s order the same way: a FOV
/// Initial Commands state outranks the configs', and the line names it
/// (#2213's review). Reads the (cached) config scan. Never writes a file.
fn game_cfgs_line(config: &PatcherConfig, found: &str) -> String {
    let ring = match decal_pin(config) {
        Some(pin @ DecalPin::ConfigsValue(_)) => {
            messages::game_cfgs_ring_is_the_configs(pin.command())
        }
        Some(pin @ DecalPin::StudiosDefault(_)) => {
            messages::game_cfgs_ring_pinned_by_studio(pin.command())
        }
        None => match ring_limit_stated_by_init(config) {
            Some(ring) => messages::game_cfgs_ring_is_initial_commands(ring),
            None => messages::game_cfgs_ring_is_studios(ring_limit(config)),
        },
    };
    let fov = if let Some(fov) = capture_fov_stated_by_init(config) {
        messages::game_cfgs_fov_is_initial_commands(fov)
    } else if fov_from_game_config(config).is_some() {
        messages::GAME_CFGS_FOV_IS_THE_CONFIGS.to_string()
    } else {
        messages::game_cfgs_fov_is_studios(capture_fov_resolved(config))
    };
    messages::decal_flush_game_cfgs_set_values(found, ring, fov)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_config::final_init_commands;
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
        assert!(
            !line.contains("the config's `r_decals` is the decal ring"),
            "{line}"
        );
    }

    #[test]
    fn the_game_cfgs_line_says_a_readable_configs_r_decals_is_sent_again_after_the_demo_loads() {
        let (_root, config) = game_with_movie_cfg("warn_ring_read", "r_decals 300\n");

        let line = game_cfgs_line(&config, "`r_decals 300` in `movie.cfg` line 1");

        assert!(
            line.contains(&messages::game_cfgs_ring_is_the_configs("r_decals 300")),
            "{line}"
        );
        assert!(
            line.contains("Studio sends `r_decals 300` again after the demo loads"),
            "{line}"
        );
        assert!(
            final_init_commands(&config).contains(&"r_decals 300".to_string()),
            "the line names the command the batch sends"
        );
    }

    #[test]
    fn the_game_cfgs_line_names_the_command_a_fractional_r_decals_is_sent_as() {
        // The game reads `300.5` as 300; that is the value the flush is sized
        // to and the one sent again.
        let (_root, config) = game_with_movie_cfg("warn_ring_fraction", "r_decals 300.5\n");

        let line = game_cfgs_line(&config, "`r_decals 300.5` in `movie.cfg` line 1");

        assert!(line.contains("Studio sends `r_decals 300` again"), "{line}");
    }

    /// The line for a game whose `movie.cfg` states `movie_cfg`, with Initial
    /// Commands `r_decals 64`, and the commands the batch sends.
    fn line_with_initial_commands_r_decals_64(tag: &str, movie_cfg: &str) -> (String, Vec<String>) {
        let (_root, mut config) = game_with_movie_cfg(tag, movie_cfg);
        config.init_commands = vec!["r_decals 64".to_string()];
        let found = format!("`{}` in `movie.cfg` line 1", movie_cfg.trim());
        (
            game_cfgs_line(&config, &found),
            final_init_commands(&config),
        )
    }

    /// The `r_decals` commands in `commands`.
    fn r_decals_commands(commands: &[String]) -> Vec<&str> {
        commands
            .iter()
            .map(String::as_str)
            .filter(|c| c.starts_with("r_decals"))
            .collect()
    }

    #[test]
    fn the_game_cfgs_line_names_initial_commands_ring_over_a_readable_configs_r_decals() {
        // #2213's review: Initial Commands' `r_decals 64` suppresses the pin,
        // and the flush is sized to 64, so the config's 300 is never sent.
        let (line, sent) =
            line_with_initial_commands_r_decals_64("warn_ring_init_read", "r_decals 300\n");

        assert!(!line.contains("`r_decals 300` again"), "{line}");
        assert!(!line.contains("Studio adds"), "{line}");
        assert!(
            line.contains(&messages::game_cfgs_ring_is_initial_commands(64)),
            "{line}"
        );
        assert!(line.contains("ring of 64"), "{line}");
        assert_eq!(r_decals_commands(&sent), ["r_decals 64"]);
    }

    #[test]
    fn the_game_cfgs_line_names_initial_commands_ring_over_an_unreadable_configs_r_decals() {
        let (line, sent) =
            line_with_initial_commands_r_decals_64("warn_ring_init_unread", "r_decals -1\n");

        assert!(!line.contains("Studio adds"), "{line}");
        assert!(!line.contains("again after the demo loads"), "{line}");
        assert!(line.contains("ring of 64"), "{line}");
        assert_eq!(r_decals_commands(&sent), ["r_decals 64"]);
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
    fn the_game_cfgs_line_names_initial_commands_fov_over_a_readable_configs_fov() {
        // #2213's review: Initial Commands' `mirv_fov 110` outranks movie.cfg's
        // 100 (`capture_fov_resolved`), so the line names 110 as theirs.
        let (_root, mut config) = game_with_movie_cfg("warn_fov_init", "mirv_fov 100\n");
        config.init_commands = vec!["mirv_fov 110".to_string()];

        let line = game_cfgs_line(&config, "`mirv_fov 100` in `movie.cfg` line 1");

        assert_eq!(capture_fov_resolved(&config), 110.0);
        assert!(
            line.contains(&messages::game_cfgs_fov_is_initial_commands(110)),
            "{line}"
        );
        assert!(line.contains("the on-screen test uses their 110"), "{line}");
        assert!(
            !line.contains(messages::GAME_CFGS_FOV_IS_THE_CONFIGS),
            "{line}"
        );
        assert!(!line.contains("unless"), "{line}");
    }

    #[test]
    fn the_game_cfgs_line_names_initial_commands_fov_over_an_unreadable_configs_fov() {
        let (_root, mut config) = game_with_movie_cfg("warn_fov_init_unread", "mirv_fov 0\n");
        config.init_commands = vec!["mirv_fov 110".to_string()];

        let line = game_cfgs_line(&config, "`mirv_fov 0` in `movie.cfg` line 1");

        assert!(line.contains("the on-screen test uses their 110"), "{line}");
        assert!(!line.contains("the configs state no FOV"), "{line}");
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

    #[test]
    fn a_value_changed_between_batches_is_warned_about_again() {
        let (root, config) = game_with_movie_cfg("cfg_warn_changed", "r_decals 512\n");
        let first = game_cfgs_line_once(&config).expect("first batch writes the line");
        assert!(
            first.contains("`r_decals 512` in `movie.cfg` line 1"),
            "{first}"
        );
        assert_eq!(game_cfgs_line_once(&config), None, "once per batch's demos");

        std::fs::write(root.join("dod").join("movie.cfg"), "r_decals 0\n").unwrap();
        let second = game_cfgs_line_once(&config).expect("a changed value is written again");
        assert!(
            second.contains("`r_decals 0` in `movie.cfg` line 1"),
            "{second}"
        );
    }

    #[test]
    fn a_value_removed_and_set_again_is_warned_about_again() {
        let (root, config) = game_with_movie_cfg("cfg_warn_back", "r_decals 512\n");
        let movie_cfg = root.join("dod").join("movie.cfg");
        assert!(game_cfgs_line_once(&config).is_some());
        std::fs::write(&movie_cfg, "echo hi\n").unwrap();
        assert_eq!(game_cfgs_line_once(&config), None);
        std::fs::write(&movie_cfg, "r_decals 512\n").unwrap();
        assert!(game_cfgs_line_once(&config).is_some());
    }

    #[test]
    fn a_ring_changed_in_initial_commands_between_batches_is_written_again() {
        // Row 18 of #2307's review: the configs are the same in both batches,
        // but the line names the ring the batch uses, and Initial Commands'
        // `r_decals 64` changes it.
        let (_root, mut config) = game_with_movie_cfg("cfg_warn_init_ring", "r_decals 300\n");
        let first = game_cfgs_line_once(&config).expect("first batch writes the line");
        assert!(
            first.contains(&messages::game_cfgs_ring_is_the_configs("r_decals 300")),
            "{first}"
        );

        config.init_commands = vec!["r_decals 64".to_string()];
        let second = game_cfgs_line_once(&config).expect("the ring changed, so the line is new");
        assert!(
            second.contains(&messages::game_cfgs_ring_is_initial_commands(64)),
            "{second}"
        );
        assert_eq!(
            game_cfgs_line_once(&config),
            None,
            "the same line is not written twice"
        );
    }

    #[test]
    fn studios_ring_changed_between_batches_writes_the_line_again() {
        // #2307's review: with Flush Decals off no line is written at all
        // (`prepare_flushed_source` returns first), but Studio's own ring can
        // change between batches. The configs state no `r_decals`, so the ring
        // clause is Studio's pin.
        let (_root, mut config) = game_with_movie_cfg("cfg_warn_studio_ring", "mirv_fov 100\n");
        let first = game_cfgs_line_once(&config).expect("first batch writes the line");
        assert!(
            first.contains(&messages::game_cfgs_ring_pinned_by_studio("r_decals 128")),
            "{first}"
        );

        config.decal_ring_limit = 256;
        let second =
            game_cfgs_line_once(&config).expect("Studio's ring changed, so the line is new");
        assert!(
            second.contains(&messages::game_cfgs_ring_pinned_by_studio("r_decals 256")),
            "{second}"
        );
    }

    #[test]
    fn a_fov_changed_in_initial_commands_between_batches_is_written_again() {
        let (_root, mut config) = game_with_movie_cfg("cfg_warn_init_fov", "mirv_fov 100\n");
        assert!(game_cfgs_line_once(&config).is_some());

        config.init_commands = vec!["mirv_fov 110".to_string()];
        let second = game_cfgs_line_once(&config).expect("the FOV changed, so the line is new");
        assert!(
            second.contains(&messages::game_cfgs_fov_is_initial_commands(110)),
            "{second}"
        );
    }
}
