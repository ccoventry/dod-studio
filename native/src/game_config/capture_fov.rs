//! The FOV a capture will run at: what Initial Commands state, what an
//! executed game config sets, and the configured default, in that order.

use super::console_line::leading_number;
use super::{cfg_scan, game_dir_for, init_stated};
use crate::patch::types::PatcherConfig;

/// The FOV a capture will actually run at.
///
/// An Initial Command such as `mirv_fov 105` is read back here rather than kept
/// as a separate setting, since a separate setting could only ever agree with it
/// or silently disagree with it. Falls back to the configured default when
/// nothing sets it.
pub fn capture_fov(config: &PatcherConfig) -> f32 {
    capture_fov_stated_by_init(config).unwrap_or(config.capture_fov)
}

/// The FOV `config`'s Initial Commands state, if they state one at all: the
/// lines typed there and, in a Seek Between Clips batch, a config they `exec`,
/// in the order they run (#1975; `init_stated`), read by [`fov_from`].
///
/// Separate from `capture_fov` because "stated" and "defaulted" can carry the
/// same number, and only the caller here can tell them apart: collapsing them
/// into one number loses the difference. `capture_fov_resolved` needs it: a
/// user who states `mirv_fov 90` (the line installs before #1820 started with)
/// and has `mirv_fov 105` in a config would otherwise have their explicit 90
/// silently replaced by the config's 105.
pub fn capture_fov_stated_by_init(config: &PatcherConfig) -> Option<f32> {
    let values = init_stated::init_values_for(config, &["mirv_fov", "default_fov"]);
    fov_from(
        values
            .iter()
            .map(|(cvar, value)| (cvar.as_str(), value.as_str())),
    )
}

/// The FOV a run of `(cvar, value)` settings leaves the game drawing at, in
/// the order they run: the last valid `mirv_fov` when there is one, since
/// HLAE's override draws at it whatever `default_fov` says, else the last
/// valid `default_fov`. One rule for Initial Commands (and the configs they
/// `exec`) and for the start-up configs, so the same lines resolve the same
/// way in either place. Values are read unquoted (real .cfg syntax quotes
/// every value) and as the number they start with, as the game reads them
/// (`105//wide` is 105; `console_line::leading_number`); 0, a negative or a
/// word is no FOV.
fn fov_from<'a>(settings: impl Iterator<Item = (&'a str, &'a str)> + Clone) -> Option<f32> {
    let last_valid = |name: &str| {
        settings
            .clone()
            .filter(|(cvar, _)| cvar.eq_ignore_ascii_case(name))
            .filter_map(|(_, value)| leading_number(&cfg_scan::unquote(value)))
            .map(|v| v as f32)
            .filter(|v| v.is_finite() && *v > 0.0)
            .last()
    };
    last_valid("mirv_fov").or_else(|| last_valid("default_fov"))
}

/// The FOV a capture will actually run at, including what the game's own
/// configs set.
///
/// `capture_fov` reads Initial Commands, which was the whole story only
/// as long as nothing else set it. It is not: a `config.cfg` ending in
/// `exec movie.cfg`, with `mirv_fov 105` inside, renders at 105 while the
/// pipeline sizes its on-screen test for the configured default — a cone some
/// seven degrees too narrow, calling in-shot positions hidden.
///
/// So the order is init commands, then an executed config, then the configured
/// default. `ring_limit` (r_decals) follows exactly this same order. Adopting
/// a `movie.cfg`'s `r_decals 0` does not silently stand the flush down: a
/// resolved 0 with Flush Decals on is its own loud, reported fact
/// (`decal_flush_is_noop` in the studio report) rather than something this
/// function would hide by disagreeing with the config.
///
/// Reads config files. Never writes one.
pub fn capture_fov_resolved(config: &PatcherConfig) -> f32 {
    // An init command is the app's own statement and outranks a config —
    // including when it states the same number the default happens to be.
    // Installs before #1820 started with `mirv_fov 90`, so treating that as
    // "nothing was said" would hand each of them over to whatever its
    // movie.cfg says. A fresh install states nothing, and the config's value
    // is the one the game runs at.
    if let Some(stated) = capture_fov_stated_by_init(config) {
        return stated;
    }

    fov_from_game_config(config).unwrap_or(config.capture_fov)
}

/// The FOV the configs the game executes leave it drawing at, if they state
/// one [`fov_from`] reads: `capture_fov_resolved`'s config step, on its own so
/// the game-configs log line can tell an adopted FOV from an unreadable one
/// (#2057). Reads config files. Never writes one.
pub fn fov_from_game_config(config: &PatcherConfig) -> Option<f32> {
    let dir = game_dir_for(config)?;
    let scan = cfg_scan::scan_cached(&dir);
    let executed = scan
        .settings
        .iter()
        .filter(|s| s.auto_executed)
        .map(|s| (s.cvar.as_str(), s.value.as_str()));
    fov_from(executed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Scratch, fake_game};

    #[test]
    fn a_fov_the_game_config_sets_is_found_rather_than_assumed() {
        // The real shape, and the reason this exists: config.cfg ends with
        // `exec movie.cfg`, movie.cfg carries `mirv_fov 105`, and the app was
        // never told. Sizing the cone for the default 90 makes it ~7 degrees
        // too narrow and calls in-shot positions hidden.
        let (_root, exe) = fake_game("found", "exec movie.cfg\n", Some("mirv_fov \"105\"\n"));
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };

        assert_eq!(
            capture_fov(&config),
            config.capture_fov,
            "Initial Commands say nothing; capture_fov reads only them"
        );
        assert_eq!(capture_fov_resolved(&config), 105.0, "the config does");
    }

    #[test]
    fn an_init_command_stating_the_default_value_still_outranks_the_config() {
        // The trap: `mirv_fov 90` is what installs before #1820 started with
        // in their init commands, and 90 is also the configured default. Deciding
        // "was one stated?" by comparing against the default would read that as
        // silence and hand every defaulted install to its movie.cfg — here,
        // rendering the cone for 105 when the user asked for 90.
        let (_root, exe) = fake_game(
            "states_default",
            "exec movie.cfg\n",
            Some("mirv_fov \"105\"\n"),
        );
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            init_commands: vec!["mirv_fov 90".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(
            config.capture_fov, 90.0,
            "the default this could be confused with"
        );
        assert_eq!(capture_fov_stated_by_init(&config), Some(90.0));
        assert_eq!(capture_fov_resolved(&config), 90.0, "the user asked for 90");
    }

    #[test]
    fn an_init_command_outranks_the_game_config() {
        let (_root, exe) = fake_game("outrank", "exec movie.cfg\n", Some("mirv_fov \"105\"\n"));
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            init_commands: vec!["mirv_fov 120".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(capture_fov_resolved(&config), 120.0);
    }

    #[test]
    fn a_quoted_mirv_fov_in_init_commands_is_still_recognised() {
        let config = PatcherConfig {
            capture_fov: 90.0,
            init_commands: vec!["mirv_fov \"105\"".to_string()],
            ..PatcherConfig::default()
        };

        assert_eq!(capture_fov_stated_by_init(&config), Some(105.0));
        assert_eq!(capture_fov(&config), 105.0);
    }

    #[test]
    fn mirv_fov_in_the_init_commands_wins() {
        // The capture runs at whatever the console was last told, so reading it
        // from there is the only way the two cannot disagree.
        let mut config = PatcherConfig {
            capture_fov: 90.0,
            ..PatcherConfig::default()
        };
        assert_eq!(capture_fov(&config), 90.0);

        config.init_commands = vec!["exec autoexec".to_string(), "mirv_fov 105".to_string()];
        assert_eq!(capture_fov(&config), 105.0);

        // Last one wins, as at the console.
        config.init_commands.push("mirv_fov 100".to_string());
        assert_eq!(capture_fov(&config), 100.0);
    }

    #[test]
    fn an_infinite_mirv_fov_is_unstated() {
        let config = PatcherConfig {
            capture_fov: 90.0,
            init_commands: vec!["mirv_fov 105".to_string(), "mirv_fov inf".to_string()],
            ..PatcherConfig::default()
        };
        assert_eq!(capture_fov_stated_by_init(&config), Some(105.0));
        assert_eq!(capture_fov(&config), 105.0);
    }

    #[test]
    fn a_command_that_merely_starts_the_same_is_not_mistaken_for_it() {
        let config = PatcherConfig {
            capture_fov: 90.0,
            init_commands: vec!["mirv_fov_something_else 12".to_string()],
            ..PatcherConfig::default()
        };
        assert_eq!(capture_fov(&config), 90.0);
    }

    /// A seeking batch whose Initial Commands are `init`, in a game whose
    /// `dice.cfg` holds `body` and whose start-up configs say nothing.
    fn seeking_with_dice(tag: &str, body: &str, init: &[&str]) -> (Scratch, PatcherConfig) {
        let (root, exe) = fake_game(&format!("exec_{tag}"), "echo hi\n", None);
        std::fs::write(root.join("dod").join("dice.cfg"), body).unwrap();
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            capture_fov: 90.0,
            hook_runs_batch: true,
            init_commands: init.iter().map(|s| s.to_string()).collect(),
            ..PatcherConfig::default()
        };
        (root, config)
    }

    #[test]
    fn a_mirv_fov_only_a_config_initial_commands_exec_states_is_the_capture_fov() {
        // #1975: the config is read in order with the typed lines, not only
        // as the start-up configs.
        let (_root, config) = seeking_with_dice("mirv", "mirv_fov \"105\"\n", &["exec dice.cfg"]);

        assert_eq!(capture_fov_stated_by_init(&config), Some(105.0));
        assert_eq!(capture_fov_resolved(&config), 105.0);
        assert_eq!(capture_fov(&config), 105.0);
    }

    #[test]
    fn a_default_fov_only_a_config_initial_commands_exec_states_is_the_capture_fov() {
        let (_root, config) = seeking_with_dice("default", "default_fov 105\n", &["exec dice.cfg"]);

        assert_eq!(capture_fov_stated_by_init(&config), Some(105.0));
        assert_eq!(capture_fov_resolved(&config), 105.0);
    }

    #[test]
    fn a_patched_batch_does_not_count_the_execd_configs_fov() {
        // The demo filter drops the `exec` in a patched batch.
        let (_root, mut config) =
            seeking_with_dice("patched", "mirv_fov 105\n", &["exec dice.cfg"]);
        config.hook_runs_batch = false;

        assert_eq!(capture_fov_stated_by_init(&config), None);
        assert_eq!(capture_fov_resolved(&config), 90.0);
    }

    #[test]
    fn a_typed_fov_after_the_exec_outranks_the_execd_configs() {
        // A guard, not the #1975 fix: it passes with the `exec` unread too.
        let (_root, config) = seeking_with_dice(
            "then_typed",
            "mirv_fov 105\n",
            &["exec dice.cfg", "mirv_fov 100"],
        );

        assert_eq!(capture_fov_resolved(&config), 100.0);
    }

    #[test]
    fn mirv_fov_beats_default_fov_in_an_execd_config_whatever_the_order() {
        // HLAE's mirv_fov draws whatever default_fov says, as in a start-up
        // config (`fov_from`).
        for body in [
            "mirv_fov 105\ndefault_fov 90\n",
            "default_fov 90\nmirv_fov 105\n",
        ] {
            let (_root, config) = seeking_with_dice("both", body, &["exec dice.cfg"]);
            assert_eq!(capture_fov_resolved(&config), 105.0, "{body:?}");
        }
    }

    #[test]
    fn mirv_fov_beats_default_fov_when_typed_too() {
        let config = PatcherConfig {
            init_commands: vec!["mirv_fov 105".to_string(), "default_fov 90".to_string()],
            ..PatcherConfig::default()
        };
        assert_eq!(capture_fov(&config), 105.0);
    }

    #[test]
    fn the_same_fov_lines_resolve_alike_in_a_start_up_config_and_an_execd_one() {
        let body = "mirv_fov 105\ndefault_fov 90\n";
        let (_root, execd) = seeking_with_dice("alike_exec", body, &["exec dice.cfg"]);
        let (_root2, exe) = fake_game("alike_start", body, None);
        let start_up = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };
        assert_eq!(
            capture_fov_resolved(&execd),
            capture_fov_resolved(&start_up)
        );
    }

    #[test]
    fn a_start_up_mirv_fov_with_a_comment_glued_on_is_the_number_in_front() {
        let (_root, exe) = fake_game("glued_fov", "mirv_fov 105//wide\n", None);
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };

        assert_eq!(capture_fov_resolved(&config), 105.0);
    }
}
