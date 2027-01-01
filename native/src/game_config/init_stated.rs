//! What Initial Commands state for a cvar, in the order they run: the lines
//! typed there and, in a seeking batch, the settings of each config
//! an `exec` there runs (#1975).

use super::cfg_scan::{
    self, CfgScan, CvarSetting, assigned_cvar, commands_in, demo_filter_rule, exec_target,
    follow_initial_exec,
};
use super::game_dir_for;
use crate::patch::types::PatcherConfig;
use lock_recover::lock_or_recover;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// The followed `exec`s of one game folder while a batch holds it: how many
/// holds are open, and the settings each `exec` (lowercased) found when the
/// hold first read it.
#[derive(Default)]
struct Held {
    holds: usize,
    execs: HashMap<String, Arc<Vec<CvarSetting>>>,
}

fn held_dirs() -> &'static Mutex<HashMap<PathBuf, Held>> {
    static HELD: OnceLock<Mutex<HashMap<PathBuf, Held>>> = OnceLock::new();
    HELD.get_or_init(Default::default)
}

/// Keeps what each Initial `exec`, and the configs the game runs at start-up,
/// read for one game folder until dropped. A batch holds one while it builds
/// its jobs, flush and recorded settings, so they all read each config once
/// and agree even when the file is saved meanwhile (#1975).
pub struct FollowedExecsHold(Option<PathBuf>);

/// Starts a hold on the game folder `config` plays from (none when there is
/// no such folder: nothing is followed then). Outside every hold each call
/// reads the files fresh, nested ones and the search order included, as the
/// Show Setting Values window does. The first hold reads the start-up configs
/// afresh too: they may have been edited since the last batch.
pub fn hold_followed_execs(config: &PatcherConfig) -> FollowedExecsHold {
    let dir = game_dir_for(config);
    if let Some(dir) = &dir {
        let first = {
            let mut held = lock_or_recover(held_dirs());
            let holds = &mut held.entry(dir.clone()).or_default().holds;
            *holds += 1;
            *holds == 1
        };
        if first {
            cfg_scan::keep_scan(dir, Arc::new(cfg_scan::scan(dir)));
        }
    }
    FollowedExecsHold(dir)
}

/// The start-up configs of `game_dir` read afresh for a report, and kept for
/// the ring, FOV and HUD answers it asks for next (`scan_cached`), so they
/// agree with its own rows. While a batch holds the folder, the batch's own
/// read stays the kept one.
pub(super) fn scan_for_report(game_dir: &Path) -> Arc<CfgScan> {
    let scan = Arc::new(cfg_scan::scan(game_dir));
    let held = lock_or_recover(held_dirs());
    if !held.contains_key(game_dir) {
        cfg_scan::keep_scan(game_dir, Arc::clone(&scan));
    }
    scan
}

impl Drop for FollowedExecsHold {
    fn drop(&mut self) {
        let Some(dir) = &self.0 else { return };
        let mut held = lock_or_recover(held_dirs());
        if let Some(entry) = held.get_mut(dir) {
            entry.holds = entry.holds.saturating_sub(1);
            if entry.holds == 0 {
                held.remove(dir);
            }
        }
    }
}

/// The settings of the config `command` (an `exec`) runs.
fn followed_settings(game_dir: &Path, command: &str) -> Arc<Vec<CvarSetting>> {
    let key = command.trim().to_lowercase();
    if let Some(hit) = lock_or_recover(held_dirs())
        .get(game_dir)
        .and_then(|held| held.execs.get(&key))
    {
        return Arc::clone(hit);
    }
    let settings: Arc<Vec<CvarSetting>> = follow_initial_exec(game_dir, command)
        .map(|followed| Arc::new(followed.settings))
        .unwrap_or_default();
    // Read outside the lock; a hold keeps the first read, even of a name
    // that finds no file, so the batch's calls agree.
    if let Some(held) = lock_or_recover(held_dirs()).get_mut(game_dir) {
        return Arc::clone(held.execs.entry(key).or_insert(settings));
    }
    settings
}

/// The values `config`'s Initial Commands state for any of `names`, as
/// `(name, value)` with the name as written, oldest first, so the caller
/// takes the last one that parses, as the console does. [`init_stated_for`]
/// without where each came from.
pub(super) fn init_values_for(config: &PatcherConfig, names: &[&str]) -> Vec<(String, String)> {
    without_source(init_stated_for(config, names))
}

/// One value Initial or Scheduled Commands state for a cvar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InitValue {
    /// The cvar, as written.
    pub cvar: String,
    pub value: String,
    /// The config line it comes from, when an `exec` there ran it.
    pub from_exec: Option<ExecLine>,
}

/// A line of a config an `exec` ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExecLine {
    /// The file's name (`CvarSetting::file_name`).
    pub file: String,
    pub line: usize,
    /// The `exec` command that ran it, as split there.
    pub exec: String,
}

fn without_source(values: Vec<InitValue>) -> Vec<(String, String)> {
    values.into_iter().map(|v| (v.cvar, v.value)).collect()
}

/// The values `config`'s Initial Commands state for any of `names`, oldest
/// first, each with the config line it comes from when an `exec` ran it.
///
/// Only what the batch delivers counts. A seeking batch
/// (`hook_runs_batch`) runs every Initial Command through the console, so an
/// `exec x.cfg` runs its file (and the files it execs in turn) where the
/// `exec` stands. A patched batch writes them into the demo, where the game's
/// demo filter drops some lines, every `exec` among them
/// ([`demo_filter_rule`]): those state nothing. Each line is split into
/// commands as the console splits it (`;`, quotes, `//` comments), and an
/// assignment is read as the value rules read it ([`assigned_cvar`]: any
/// case, value unquoted). Reads configs; never writes one.
pub(super) fn init_stated_for(config: &PatcherConfig, names: &[&str]) -> Vec<InitValue> {
    values_in(config, config.init_commands.iter(), names)
}

/// [`init_values_for`] for the batch's Scheduled Commands, in the order they
/// are listed. The batch delivers them the same way: through the console when
/// the hook runs it, else inside the demo, past the same filter.
pub(super) fn scheduled_values_for(
    config: &PatcherConfig,
    names: &[&str],
) -> Vec<(String, String)> {
    without_source(values_in(
        config,
        config.custom_commands.iter().map(|c| &c.command),
        names,
    ))
}

fn values_in<'a>(
    config: &PatcherConfig,
    lines: impl Iterator<Item = &'a String>,
    names: &[&str],
) -> Vec<InitValue> {
    let seeking = config.hook_runs_batch;
    let game_dir = if seeking { game_dir_for(config) } else { None };
    let wanted = |cvar: &str| names.iter().any(|n| cvar.eq_ignore_ascii_case(n));
    let mut out = Vec::new();
    for line in lines {
        if !seeking && demo_filter_rule(line).is_some() {
            continue;
        }
        for command in commands_in(line) {
            if exec_target(&command).is_some() {
                if let Some(dir) = game_dir.as_deref() {
                    out.extend(
                        followed_settings(dir, &command)
                            .iter()
                            .filter(|s| wanted(&s.cvar))
                            .map(|s| InitValue {
                                cvar: s.cvar.clone(),
                                value: s.value.clone(),
                                from_exec: Some(ExecLine {
                                    file: s.file_name(),
                                    line: s.line,
                                    exec: command.clone(),
                                }),
                            }),
                    );
                }
            } else if let Some((cvar, value)) = assigned_cvar(&command)
                && wanted(&cvar)
            {
                out.push(InitValue {
                    cvar,
                    value,
                    from_exec: None,
                });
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

    /// Saves `body` over `file` with a later modified time, as an editor does.
    fn save(file: &Path, body: &str) {
        std::fs::write(file, body).unwrap();
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
    }

    #[test]
    fn a_batch_reads_a_config_once_while_it_holds_it_even_when_saved() {
        let (root, config) = seeking("once", "r_decals 512\n", &["exec dice.cfg"]);
        let hold = hold_followed_execs(&config);
        assert_eq!(values(&config), ["512"]);
        save(&root.join("dod").join("dice.cfg"), "\n");
        assert_eq!(values(&config), ["512"]);
        drop(hold);
        assert!(values(&config).is_empty());
    }

    /// The start-up configs' `r_decals`, as the batch's readers get it.
    fn at_start_up(config: &PatcherConfig) -> Option<u32> {
        crate::game_config::ring_limit_from_game_config(config)
    }

    #[test]
    fn each_batch_reads_the_start_up_configs_afresh_and_once() {
        let (root, exe) = fake_game("init_stated_start_up", "r_decals 512\n", None);
        let config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };
        let cfg = root.join("dod").join("config.cfg");
        let first = hold_followed_execs(&config);
        assert_eq!(at_start_up(&config), Some(512));
        save(&cfg, "r_decals 100\n");
        // Neither a second hold nor the page's report moves a batch's read.
        let second = hold_followed_execs(&config);
        scan_for_report(&root.join("dod"));
        assert_eq!(at_start_up(&config), Some(512));
        drop((first, second));
        let _next = hold_followed_execs(&config);
        assert_eq!(at_start_up(&config), Some(100));
    }

    #[test]
    fn a_hold_ends_only_when_its_last_holder_drops_it() {
        let (root, config) = seeking("two_holds", "r_decals 512\n", &["exec dice.cfg"]);
        let first = hold_followed_execs(&config);
        let second = hold_followed_execs(&config);
        assert_eq!(values(&config), ["512"]);
        save(&root.join("dod").join("dice.cfg"), "r_decals 100\n");
        drop(first);
        assert_eq!(values(&config), ["512"]);
        drop(second);
        assert_eq!(values(&config), ["100"]);
    }

    #[test]
    fn a_report_outside_a_batch_sees_an_edited_config() {
        let (root, config) = seeking("edited", "r_decals 512\n", &["exec dice.cfg"]);
        assert_eq!(values(&config), ["512"]);
        save(&root.join("dod").join("dice.cfg"), "r_decals 100\n");
        assert_eq!(values(&config), ["100"]);
    }

    #[test]
    fn a_report_outside_a_batch_sees_an_edited_nested_config() {
        let (root, config) = seeking("edited_nested", "exec inner.cfg\n", &["exec dice.cfg"]);
        let inner = root.join("dod").join("inner.cfg");
        std::fs::write(&inner, "r_decals 512\n").unwrap();
        assert_eq!(values(&config), ["512"]);
        save(&inner, "r_decals 100\n");
        assert_eq!(values(&config), ["100"]);
    }

    #[test]
    fn a_report_outside_a_batch_sees_a_config_that_now_comes_first() {
        let (root, config) = seeking("now_first", "", &["exec addon.cfg"]);
        let addon = root.join("dod_addon");
        std::fs::create_dir_all(&addon).unwrap();
        std::fs::write(addon.join("addon.cfg"), "r_decals 300\n").unwrap();
        assert_eq!(values(&config), ["300"]);
        std::fs::write(root.join("dod").join("addon.cfg"), "r_decals 700\n").unwrap();
        assert_eq!(values(&config), ["700"]);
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
