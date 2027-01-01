//! How many decals the ring holds (`r_decals`): Initial Commands first, an
//! executed game config next, the configured default last (#604).

use super::console_line::leading_number;
use super::{cfg_scan, game_dir_for, init_stated};
use crate::decals::MAX_RENDER_DECALS;
use crate::patch::types::PatcherConfig;

/// `r_decals` as `config`'s Initial Commands state it, if they state it at
/// all: the lines typed there and, in a Seek Between Clips batch, a config
/// they `exec`, in the order they run (#1975; `init_stated`).
///
/// The last one wins, matching the console. Clamped to the engine's own
/// ceiling, because the engine clamps it too and a sweep sized past the ceiling
/// would spend its extra positions turning a ring that had already come round.
pub fn ring_limit_stated_by_init(config: &PatcherConfig) -> Option<u32> {
    init_stated::init_values_for(config, &["r_decals"])
        .iter()
        .rev()
        .find_map(|(_, v)| ring_value(v))
}

/// An `r_decals` value as the game reads it: the number it starts with
/// (`300.0` is 300, `128//old` is 128; `console_line::leading_number`), cut to
/// a whole one, clamped to `0..=MAX_RENDER_DECALS`. `None` for a value that
/// starts with no number or is negative, which the pipeline treats as
/// unstated: what the game draws at a negative ring is unmeasured, so Studio
/// keeps its own `r_decals` and the flush rather than reading it as no ring.
fn ring_value(value: &str) -> Option<u32> {
    let v = leading_number(value).filter(|v| v.is_finite() && *v >= 0.0)?;
    Some((v as u32).min(MAX_RENDER_DECALS))
}

/// How many decals the ring will hold, and so how many positions a full sweep
/// has to turn.
///
/// This is one number, and `r_decals` is where the engine reads it. A separate
/// setting could only ever agree with the cvar or silently disagree with it, so
/// Initial Commands (with a config they `exec` in a Seek Between Clips batch)
/// are the authority when they state it, an executed config is next, and the
/// configured default fills in when neither states it.
/// Same precedence as `capture_fov_resolved` — genuinely the same rule now,
/// not merely similar (see that function's doc comment for the history of why
/// `r_decals` used to be the one exception).
pub fn ring_limit(config: &PatcherConfig) -> u32 {
    ring_limit_stated_by_init(config)
        .or_else(|| ring_limit_from_game_config(config))
        .unwrap_or_else(|| config.decal_ring_limit.min(MAX_RENDER_DECALS))
}

/// `r_decals` as an executed config states it, if one does and the value
/// actually parses — same reading as `ring_limit_stated_by_init`, just for the
/// other place a value can come from.
///
/// Read-only, like everything touching the user's configs — this decides what
/// the pipeline treats as the standing value, never what the config says.
/// See [`cfg_scan`].
pub fn ring_limit_from_game_config(config: &PatcherConfig) -> Option<u32> {
    let dir = game_dir_for(config)?;
    ring_value(&cfg_scan::scan_cached(&dir).effective("r_decals")?.value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_game;

    #[test]
    fn a_config_that_switches_decals_off_is_now_adopted_like_fov_is() {
        // Regression: this used to assert the opposite — that a config's
        // `r_decals 0` was ignored in favor of the app's own default, on the
        // reasoning that adopting it would silently stand the flush down.
        // Now that stand-down is its own loud, reported fact
        // (decal_flush_is_noop) rather than something to hide by disagreeing
        // with the config, so r_decals follows mirv_fov's precedence exactly:
        // init commands, then an executed config, then the app's default.
        let (_root, exe) = fake_game("decals_off", "exec movie.cfg\n", Some("r_decals \"0\"\n"));
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };

        assert_eq!(
            ring_limit(&config),
            0,
            "the config's own value now wins, same as mirv_fov's would"
        );
    }

    #[test]
    fn a_nonzero_r_decals_the_game_config_sets_is_adopted() {
        let (_root, exe) = fake_game(
            "decals_from_config",
            "exec movie.cfg\n",
            Some("r_decals \"512\"\n"),
        );
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            decal_ring_limit: 128,
            ..PatcherConfig::default()
        };

        assert_eq!(
            ring_limit(&config),
            512,
            "the config's value, not the app's own default"
        );
    }

    #[test]
    fn an_init_command_still_outranks_a_game_config_for_r_decals() {
        let (_root, exe) = fake_game(
            "decals_init_outranks",
            "exec movie.cfg\n",
            Some("r_decals \"0\"\n"),
        );
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            init_commands: vec!["r_decals 512".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(
            ring_limit(&config),
            512,
            "stated in Initial Commands, so it wins outright"
        );
    }

    #[test]
    fn the_last_r_decals_wins_like_the_console_does() {
        let config = PatcherConfig {
            init_commands: vec!["r_decals 512".to_string(), "r_decals 64".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(ring_limit(&config), 64);
    }

    #[test]
    fn a_quoted_r_decals_in_init_commands_is_still_recognised() {
        // Real .cfg syntax quotes every value, and "Load from .cfg file…"
        // carries that straight into Initial Commands — a raw, unquoted
        // parse would silently read `r_decals "512"` as unstated and fall
        // through to the app's own default instead of the user's value.
        let config = PatcherConfig {
            decal_ring_limit: 128,
            init_commands: vec!["r_decals \"512\"".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(ring_limit_stated_by_init(&config), Some(512));
        assert_eq!(ring_limit(&config), 512);
    }

    #[test]
    fn the_configured_default_fills_in_when_nothing_states_it() {
        let config = PatcherConfig {
            decal_ring_limit: 128,
            init_commands: vec!["mirv_fov 105".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(ring_limit_stated_by_init(&config), None);
        assert_eq!(ring_limit(&config), 128);
    }

    #[test]
    fn a_ring_past_the_engine_ceiling_is_clamped_to_it() {
        // The engine clamps r_decals to MAX_RENDER_DECALS, so positions beyond
        // that would be spent turning a ring that had already come round.
        let config = PatcherConfig {
            init_commands: vec!["r_decals 99999".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(ring_limit(&config), crate::decals::MAX_RENDER_DECALS);
    }

    #[test]
    fn a_longer_command_that_merely_starts_the_same_is_not_the_ring() {
        let config = PatcherConfig {
            decal_ring_limit: 256,
            init_commands: vec!["r_decals_enabled 1".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(ring_limit_stated_by_init(&config), None);
        assert_eq!(ring_limit(&config), 256);
    }

    /// A seeking batch whose Initial Commands `exec` `dice.cfg`, holding `body`, and
    /// whose start-up configs say nothing about `r_decals`. The tag it gives
    /// `fake_game` starts `ring_`, so its folders differ from `capture_fov`'s
    /// `exec_` games: every `fake_game` caller shares the `fov_cfg_` names.
    fn game_with_exec_cfg(tag: &str, body: &str) -> (crate::test_support::Scratch, PatcherConfig) {
        let (root, exe) = fake_game(&format!("ring_{tag}"), "echo hi\n", None);
        std::fs::write(root.join("dod").join("dice.cfg"), body).unwrap();
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            decal_ring_limit: 128,
            decal_flush: true,
            // Seek Between Clips, where the `exec` runs.
            hook_runs_batch: true,
            init_commands: vec!["exec dice.cfg".to_string()],
            ..PatcherConfig::default()
        };
        (root, config)
    }

    #[test]
    fn an_r_decals_in_a_config_initial_commands_exec_is_the_ring() {
        let (_root, config) = game_with_exec_cfg("exec_ring", "r_decals \"512\"\n");

        assert_eq!(ring_limit_stated_by_init(&config), Some(512));
        assert_eq!(ring_limit(&config), 512, "not the app's 128");
    }

    #[test]
    fn the_command_studio_adds_does_not_overrule_the_execd_configs_r_decals() {
        let (_root, config) = game_with_exec_cfg("exec_no_pin", "r_decals 512\n");

        let commands = crate::game_config::final_init_commands(&config);
        assert!(
            !commands.iter().any(|c| c.starts_with("r_decals")),
            "{commands:?}"
        );
    }

    #[test]
    fn exec_and_typed_lines_are_weighed_in_the_order_they_run() {
        let (_root, mut config) = game_with_exec_cfg("exec_order", "r_decals 512\n");
        config.init_commands.push("r_decals 64".to_string());
        assert_eq!(ring_limit(&config), 64, "typed after the exec");

        config.init_commands = vec!["r_decals 64".to_string(), "exec dice.cfg".to_string()];
        assert_eq!(
            ring_limit(&config),
            512,
            "the exec runs after the typed line"
        );
    }

    #[test]
    fn an_exec_that_states_no_r_decals_leaves_the_ring_unstated() {
        let (_root, config) = game_with_exec_cfg("exec_silent", "mirv_movie_fps 120\n");

        assert_eq!(ring_limit_stated_by_init(&config), None);
        assert_eq!(ring_limit(&config), 128);
    }

    #[test]
    fn a_patched_batch_does_not_count_the_execd_configs_r_decals() {
        // The demo filter drops the `exec` in a patched batch, so the file
        // never runs: the app's own ring stands and its command is added.
        let (_root, mut config) = game_with_exec_cfg("exec_patched", "r_decals 512\n");
        config.hook_runs_batch = false;

        assert_eq!(ring_limit_stated_by_init(&config), None);
        assert_eq!(ring_limit(&config), 128);
        let commands = crate::game_config::final_init_commands(&config);
        assert!(
            commands.contains(&"r_decals 128".to_string()),
            "{commands:?}"
        );
    }

    #[test]
    fn a_seeking_batch_counts_the_execd_configs_r_decals() {
        let (_root, mut config) = game_with_exec_cfg("exec_seeking", "r_decals 512\n");
        config.hook_runs_batch = true;

        assert_eq!(ring_limit(&config), 512);
    }

    #[test]
    fn a_negative_r_decals_is_unstated_and_studio_keeps_its_own() {
        let (_root, config) = game_with_exec_cfg("exec_negative", "r_decals -1\n");

        assert_eq!(ring_limit_stated_by_init(&config), None);
        assert_eq!(ring_limit(&config), 128);
        let commands = crate::game_config::final_init_commands(&config);
        assert!(
            commands.contains(&"r_decals 128".to_string()),
            "{commands:?}"
        );
    }

    #[test]
    fn a_start_up_r_decals_with_a_comment_glued_on_is_the_number_in_front() {
        let (_root, exe) = fake_game(
            "glued_comment",
            "exec movie.cfg\n",
            Some("r_decals 300//old\n"),
        );
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            decal_ring_limit: 128,
            decal_flush: true,
            ..PatcherConfig::default()
        };

        assert_eq!(ring_limit(&config), 300, "not the app's 128");
    }

    #[test]
    fn an_r_decals_with_a_fraction_is_read_as_the_game_reads_it() {
        let (_root, config) = game_with_exec_cfg("exec_fraction", "r_decals 300.0\n");

        assert_eq!(ring_limit(&config), 300);
        let commands = crate::game_config::final_init_commands(&config);
        assert!(
            !commands.iter().any(|c| c.starts_with("r_decals")),
            "{commands:?}"
        );
    }
}
