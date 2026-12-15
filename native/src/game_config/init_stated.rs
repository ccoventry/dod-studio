//! What Initial Commands state for a cvar, in the order they run: the lines
//! typed there and, in a Seek Between Clips batch, the settings of each config
//! an `exec` there runs (#1975).

use super::cfg_scan::{
    assigned_cvar, commands_in, demo_filter_rule, exec_target, follow_initial_exec,
};
use super::game_dir_for;
use crate::patch::types::PatcherConfig;

/// The values `config`'s Initial Commands state for any of `names`, as
/// `(name, value)` with the name as written, oldest first, so the caller
/// takes the last one that parses, as the console does.
///
/// Only what the batch delivers counts. A Seek Between Clips batch
/// (`hook_runs_batch`) runs every Initial Command through the console, so an
/// `exec x.cfg` runs its file (and the files it execs in turn) where the
/// `exec` stands. A patched batch writes them into the demo, where the game's
/// demo filter drops some lines, every `exec` among them
/// ([`demo_filter_rule`]): those state nothing. Each line is split into
/// commands as the console splits it (`;`, quotes, `//` comments), and an
/// assignment is read as the value rules read it ([`assigned_cvar`]: any
/// case, value unquoted). Reads configs; never writes one.
pub(super) fn init_values_for(config: &PatcherConfig, names: &[&str]) -> Vec<(String, String)> {
    let seeking = config.hook_runs_batch;
    let game_dir = if seeking { game_dir_for(config) } else { None };
    let wanted = |cvar: &str| names.iter().any(|n| cvar.eq_ignore_ascii_case(n));
    let mut out = Vec::new();
    for line in &config.init_commands {
        if !seeking && demo_filter_rule(line).is_some() {
            continue;
        }
        for command in commands_in(line) {
            if exec_target(&command).is_some() {
                let followed = game_dir
                    .as_deref()
                    .and_then(|dir| follow_initial_exec(dir, &command));
                out.extend(
                    followed
                        .into_iter()
                        .flat_map(|f| f.settings)
                        .filter(|s| wanted(&s.cvar))
                        .map(|s| (s.cvar, s.value)),
                );
            } else if let Some((cvar, value)) = assigned_cvar(&command)
                && wanted(&cvar)
            {
                out.push((cvar, value));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Scratch, fake_game};

    /// A seeking batch whose game folder has `dice.cfg` holding `body`, with
    /// `init` as its Initial Commands.
    fn seeking(tag: &str, body: &str, init: &[&str]) -> (Scratch, PatcherConfig) {
        let (root, exe) = fake_game(&format!("init_stated_{tag}"), "echo hi\n", None);
        std::fs::write(root.join("dod").join("dice.cfg"), body).unwrap();
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            hook_runs_batch: true,
            init_commands: init.iter().map(|s| s.to_string()).collect(),
            ..PatcherConfig::default()
        };
        (root, config)
    }

    fn values(config: &PatcherConfig) -> Vec<String> {
        init_values_for(config, &["r_decals"])
            .into_iter()
            .map(|(_, v)| v)
            .collect()
    }

    #[test]
    fn a_seeking_batch_reads_the_execd_file_where_the_exec_stands() {
        let (_root, config) = seeking(
            "order",
            "r_decals 512\n",
            &["r_decals 64", "exec dice.cfg", "r_decals 32"],
        );
        assert_eq!(values(&config), ["64", "512", "32"]);
    }

    #[test]
    fn a_patched_batch_reads_no_execd_file() {
        let (_root, mut config) = seeking("patched", "r_decals 512\n", &["exec dice.cfg"]);
        config.hook_runs_batch = false;
        assert!(values(&config).is_empty());
    }

    #[test]
    fn a_patched_batch_skips_a_line_the_demo_filter_drops() {
        // The filter drops the whole line for its `exec`, the typed value too.
        let (_root, mut config) = seeking("patched_line", "", &["exec dice.cfg; r_decals 64"]);
        config.hook_runs_batch = false;
        assert!(values(&config).is_empty());
    }

    #[test]
    fn a_line_with_several_commands_is_read_command_by_command() {
        let (_root, config) = seeking("split", "r_decals 512\n", &["exec dice.cfg; r_decals 64"]);
        assert_eq!(values(&config), ["512", "64"]);
        let (_root, config) = seeking(
            "split_rev",
            "r_decals 512\n",
            &["r_decals 64; exec dice.cfg"],
        );
        assert_eq!(values(&config), ["64", "512"]);
    }

    #[test]
    fn a_trailing_comment_and_any_case_still_state_the_value() {
        let (_root, config) = seeking("comment", "", &["R_DECALS \"64\" // mine"]);
        assert_eq!(values(&config), ["64"]);
    }

    #[test]
    fn a_nested_exec_is_followed_in_file_order() {
        let (root, config) = seeking(
            "nested",
            "r_decals 1\nexec inner.cfg\nr_decals 3\n",
            &["exec dice.cfg"],
        );
        std::fs::write(root.join("dod").join("inner.cfg"), "r_decals 2\n").unwrap();
        assert_eq!(values(&config), ["1", "2", "3"]);
    }

    #[test]
    fn an_exec_loop_ends() {
        let (_root, config) = seeking("loop", "r_decals 400\nexec dice.cfg\n", &["exec dice.cfg"]);
        assert_eq!(values(&config), ["400"]);
    }

    #[test]
    fn a_missing_file_or_a_name_the_game_refuses_states_nothing() {
        let (_root, config) = seeking("missing", "r_decals 512\n", &["exec gone.cfg", "exec dice"]);
        assert!(values(&config).is_empty());
    }

    #[test]
    fn a_file_only_in_the_addon_folder_is_found() {
        let (root, config) = seeking("addon", "", &["exec addon.cfg"]);
        let addon = root.join("dod_addon");
        std::fs::create_dir_all(&addon).unwrap();
        std::fs::write(addon.join("addon.cfg"), "r_decals 300\n").unwrap();
        assert_eq!(values(&config), ["300"]);
    }

    #[test]
    fn the_game_folders_copy_wins_over_the_addon_folders() {
        let (root, config) = seeking("dod_first", "r_decals 512\n", &["exec dice.cfg"]);
        let addon = root.join("dod_addon");
        std::fs::create_dir_all(&addon).unwrap();
        std::fs::write(addon.join("dice.cfg"), "r_decals 300\n").unwrap();
        assert_eq!(values(&config), ["512"]);
    }

    #[test]
    fn an_exec_in_capitals_or_quotes_is_followed() {
        let (_root, config) = seeking(
            "case",
            "r_decals 512\n",
            &["EXEC DICE.CFG", "exec \"dice.cfg\""],
        );
        assert_eq!(values(&config), ["512", "512"]);
    }

    #[test]
    fn only_the_names_asked_for_are_returned_with_their_spelling() {
        let (_root, config) = seeking(
            "names",
            "mirv_fov 105\nr_decals 512\n",
            &["exec dice.cfg", "Default_Fov 90"],
        );
        assert_eq!(
            init_values_for(&config, &["mirv_fov", "default_fov"]),
            [
                ("mirv_fov".to_string(), "105".to_string()),
                ("Default_Fov".to_string(), "90".to_string())
            ]
        );
    }
}
