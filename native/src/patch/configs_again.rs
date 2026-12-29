//! The game's own configs, run again before each demo of a Seek Between
//! Clips batch, so every demo starts from the same settings.
//!
//! The game runs `autoexec.cfg` and `config.cfg` once, as it starts. What a
//! clip's Scheduled Commands, a demo or the player in an open game (#725)
//! changes after that stays for every later demo, unless an Initial Command
//! states it. So Studio asks the hook DLL, in the batch file, to run both
//! again before each demo loads, and gives it the lines to run after them
//! ([`lines_after`]): what Studio set once for the batch and a config may have
//! set back, and the values Initial Commands set. Those run once the demo has
//! loaded too, as always, but `brightness`, `gamma` and an HD style only fully
//! reach a map that loads after them. The order and its reasons are in goldsrc-hooks
//! `batch/configs_again.rs`.
//!
//! Studio doesn't ask when a config has a line that shouldn't run twice
//! ([`first_repeat_risk`]). A hook DLL older than this skips both lines as
//! comments and plays the batch as it always did, and so does one with
//! `ds_capture_rerun_configs 0`.
//!
//! A patched batch doesn't have this: its next demo loads from a command in
//! the demo before it, not from the hook.

use std::collections::HashSet;
use std::path::Path;

use crate::game_config::cfg_scan::{BANNED_COMMANDS, commands_in, follow_initial_exec};
use crate::game_config::console_line::assignment;
use crate::game_config::repeat_risks::{acts_each_time, first_repeat_risk};
use crate::messages::configs_again as text;
use crate::patch::types::PatcherConfig;
use crate::preview_in_place::dll_has_text;

/// The batch file's line that asks for the rerun (goldsrc-hooks
/// `batch::configs_again::ASK_LINE`).
const ASK_LINE: &str = "//configs";

/// What a line to run after the configs starts with (goldsrc-hooks
/// `batch::configs_again::AFTER_LINE`).
const AFTER_LINE: &str = "//after_configs\t";

/// The hook's switch, which a DLL that can do this carries as text.
pub const SETTING: &str = "ds_capture_rerun_configs";

/// The lines that go between the configs and a demo's load, for a batch of
/// `config`: HLAE's FFmpeg settings and Configuration > Players' box (#428),
/// which the batch sets once; the values Initial Commands set
/// ([`initial_values`]); then what a load needs whatever those say, where the
/// game's window goes (`window`) and, when a demo plays from another drive,
/// the hook's opens (#779).
///
/// Not the helper cfg itself: a config can't clear its aliases, and Studio
/// rewrites that one file for every batch and watch it plans, so a batch
/// that read it again could take over another one's.
pub fn lines_after(
    config: &PatcherConfig,
    game_dir: &Path,
    window: Vec<String>,
    other_drives_in_place: bool,
) -> Vec<String> {
    let lines = crate::patch::builder::helper_cfg::ffmpeg_commands(config);
    let mut lines =
        crate::game_handoff::with_player_overrides(lines, config.player_overrides, true);
    lines.extend(initial_values(&config.init_commands, game_dir));
    lines.extend(window);
    if other_drives_in_place {
        lines.push(crate::preview_in_place::OTHER_DRIVES_ON.to_string());
    }
    lines
}

/// The values Initial Commands set, those in the configs they `exec`
/// included: each setting once, with the value it ends on (a config
/// `exec`'d twice inside another counts at its first place only).
/// `dem_forcehltv` is one, so it counts from a batch's first demo. A value inside an alias is not
/// found, and comes only once the demo has loaded.
fn initial_values(commands: &[String], game_dir: &Path) -> Vec<String> {
    let mut values: Vec<(String, String)> = Vec::new();
    for command in commands.iter().flat_map(|line| commands_in(line)) {
        let found: Vec<(String, String)> = match follow_initial_exec(game_dir, &command) {
            Some(exec) => exec
                .settings
                .into_iter()
                .map(|set| (set.cvar, set.value))
                .collect(),
            None => assignment(&command).into_iter().collect(),
        };
        values.extend(found.into_iter().filter(|(name, _)| sent_early(name)));
    }
    let mut seen = HashSet::new();
    let mut lines: Vec<String> = values
        .into_iter()
        .rev()
        .filter(|(name, _)| seen.insert(name.to_lowercase()))
        .map(|(name, value)| format!("{name} \"{value}\""))
        .collect();
    lines.reverse();
    lines
}

/// Whether setting `name` ahead of a demo's load is wanted
/// ([`initial_values`]). Not `r_decals`, which loading a demo replaces
/// (#2057), a command that acts each time it runs, nor one Studio refuses in
/// Initial Commands: only an `exec`'d config can hold that, and it would be in
/// force during the load (`host_framerate`).
fn sent_early(name: &str) -> bool {
    !name.eq_ignore_ascii_case("r_decals")
        && !acts_each_time(name)
        && !BANNED_COMMANDS
            .iter()
            .any(|banned| banned.eq_ignore_ascii_case(name))
}

/// The batch file `batch` asking the hook DLL at `dll` to run the configs in
/// `game_dir` again before each demo and `after` after them. `batch` as it is
/// when the DLL can't, or when a config has a line that shouldn't run twice.
/// The activity log says which.
pub fn batch_with_configs(batch: String, dll: &Path, game_dir: &Path, after: &[String]) -> String {
    match why_not(dll, game_dir) {
        Some(why) => {
            crate::log_markdown(&why);
            batch
        }
        None => {
            crate::log_markdown(&text::configs_run_again());
            asking(&batch, after)
        }
    }
}

/// Why the batch doesn't ask, as the activity log says it; `None` when it does.
fn why_not(dll: &Path, game_dir: &Path) -> Option<String> {
    if !dll_has_text(dll, SETTING) {
        return Some(text::HOOK_DLL_TOO_OLD.to_string());
    }
    first_repeat_risk(game_dir).map(|risk| text::configs_run_once(&risk))
}

/// `batch` with the two kinds of line below its first line, the header.
fn asking(batch: &str, after: &[String]) -> String {
    let (header, rest) = batch.split_once('\n').unwrap_or((batch, ""));
    let after: String = after
        .iter()
        .map(|line| format!("{AFTER_LINE}{line}\n"))
        .collect();
    format!("{header}\n{ASK_LINE}\n{after}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::CaptureMode;
    use crate::test_support::Scratch;

    const FILE: &str = "dodstudio-batch 1\ndemo\ta.dem\nnext\t10.000\n";

    /// A game folder with this `config.cfg`, and a hook DLL that holds `dll`.
    fn asked(tag: &str, config: &str, dll: &str) -> String {
        let scratch = Scratch::new(tag);
        let dod = scratch.path().join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        std::fs::write(dod.join("config.cfg"), config).unwrap();
        let hook = scratch.path().join("hook.dll");
        std::fs::write(&hook, dll).unwrap();
        batch_with_configs(FILE.into(), &hook, &dod, &["exec x.cfg".to_string()])
    }

    #[test]
    fn a_batch_asks_for_the_configs_ahead_of_its_demos() {
        assert_eq!(
            asked("configs_asked", "gamma 3\n", "..ds_capture_rerun_configs.."),
            "dodstudio-batch 1\n//configs\n//after_configs\texec x.cfg\n\
             demo\ta.dem\nnext\t10.000\n"
        );
    }

    #[test]
    fn a_config_that_connects_leaves_the_batch_as_it_was() {
        let text = asked(
            "configs_risky",
            "connect 10.0.0.1\n",
            "ds_capture_rerun_configs",
        );
        assert_eq!(text, FILE);
    }

    #[test]
    fn the_log_says_why_a_batch_does_not_ask() {
        let scratch = Scratch::new("configs_why_not");
        let dod = scratch.path().join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        std::fs::write(dod.join("config.cfg"), "gamma 3\nquit\n").unwrap();
        let hook = scratch.path().join("hook.dll");
        std::fs::write(&hook, "ds_capture_batch").unwrap();
        let why = why_not(&hook, &dod).unwrap();
        assert!(why.contains("hook DLL is an older one"), "{why}");
        std::fs::write(&hook, SETTING).unwrap();
        let why = why_not(&hook, &dod).unwrap();
        assert!(
            why.contains("line 2 of") && why.contains("runs quit"),
            "{why}"
        );
        std::fs::write(dod.join("config.cfg"), "gamma 3\n").unwrap();
        assert_eq!(why_not(&hook, &dod), None);
    }

    #[test]
    fn an_older_hook_dll_is_not_asked() {
        assert_eq!(
            asked("configs_old_dll", "gamma 3\n", "ds_capture_batch"),
            FILE
        );
    }

    /// A game folder whose `look.cfg` an Initial Command can `exec`.
    fn lines_for(tag: &str, config: &PatcherConfig, other_drives: bool) -> Vec<String> {
        let scratch = Scratch::new(tag);
        let dod = scratch.path().join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        std::fs::write(
            dod.join("look.cfg"),
            "brightness 1\nbrightness 2\nr_decals 100\nhost_framerate 0.1\n",
        )
        .unwrap();
        let window = vec!["ds_capture_stay_behind 1".to_string()];
        lines_after(config, &dod, window, other_drives)
    }

    #[test]
    fn studios_own_settings_go_back_on_top_of_the_configs() {
        let mut config = PatcherConfig {
            capture_mode: CaptureMode::FrameSequence,
            player_overrides: Some(true),
            ..PatcherConfig::default()
        };
        config.init_commands.clear();
        assert_eq!(
            lines_for("after_studio", &config, true),
            [
                "mirv_movie_ffmpeg all enabled 0",
                "ds_player_overrides 1",
                "ds_capture_stay_behind 1",
                "ds_demo_other_drives 1",
            ]
        );
    }

    /// The helper cfg is one file every plan rewrites, so no demo reads it
    /// again; its FFmpeg lines go in the batch file, for each capture mode.
    #[test]
    fn hlaes_ffmpeg_lines_go_back_without_the_helper_cfg() {
        for (mode, enabled) in [
            (CaptureMode::DirectToVideo, 1),
            (CaptureMode::Agr, 1),
            (CaptureMode::FrameSequence, 0),
            (CaptureMode::Obs, 0),
        ] {
            let config = PatcherConfig {
                capture_mode: mode,
                ..PatcherConfig::default()
            };
            let lines = lines_for("after_ffmpeg", &config, false);
            assert_eq!(lines[0], format!("mirv_movie_ffmpeg all enabled {enabled}"));
            assert_eq!(
                lines.iter().any(|l| l.contains("all options")),
                enabled == 1,
                "{lines:?}"
            );
            assert!(!lines.iter().any(|l| l.starts_with("exec ")), "{lines:?}");
        }
    }

    /// `gamma` in Initial Commands has to be in force as the map loads: set
    /// after it, only a part of it shows (goldsrc-hooks `map_cfgs.rs`).
    #[test]
    fn a_value_initial_commands_set_is_there_as_the_map_loads() {
        let config = PatcherConfig {
            capture_mode: CaptureMode::FrameSequence,
            init_commands: [
                "Gamma 1; echo x",
                "exec look.cfg",
                "r_decals 256",
                "jump_look",
                "gamma 3",
                "dem_forcehltv 1",
            ]
            .map(str::to_string)
            .to_vec(),
            ..PatcherConfig::default()
        };
        assert_eq!(
            lines_for("after_initial", &config, false),
            [
                "mirv_movie_ffmpeg all enabled 0",
                "brightness \"2\"",
                "gamma \"3\"",
                "dem_forcehltv \"1\"",
                "ds_capture_stay_behind 1",
            ]
        );
    }

    /// The hook reads the lines by these texts.
    #[test]
    fn the_hook_reads_the_lines_studio_writes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../goldsrc-hooks/src/batch/configs_again.rs");
        let hook = std::fs::read_to_string(path).unwrap();
        for (name, line) in [("ASK_LINE", ASK_LINE), ("AFTER_LINE", AFTER_LINE)] {
            let line = line.escape_default();
            assert!(
                hook.contains(&format!("const {name}: &str = \"{line}\";")),
                "{name}"
            );
        }
        let name = SETTING.strip_prefix("ds_").unwrap();
        assert!(hook.contains(&format!("console_name!(\"{name}\")")));
    }
}
