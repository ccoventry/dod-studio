//! The game's own configs, run again before each demo of a Seek Between
//! Clips batch, so every demo starts from the same settings.
//!
//! The game runs `autoexec.cfg` and `config.cfg` once, as it starts. What a
//! clip's Scheduled Commands, a demo or the player in an open game (#725)
//! changes after that stays for every later demo, unless an Initial Command
//! states it. So Studio asks the hook DLL, in the batch file, to run both
//! again before each demo loads, and gives it the lines to run after them:
//! what Studio set once for the batch and a config may have set back
//! ([`lines_after`]). Initial Commands still come last, once the demo has
//! loaded. The order and its reasons are in goldsrc-hooks
//! `batch/configs_again.rs`.
//!
//! Studio doesn't ask when a config has a line that shouldn't run twice
//! ([`first_repeat_risk`]). A hook DLL older than this skips both lines as
//! comments and plays the batch as it always did, and so does one with
//! `ds_capture_rerun_configs 0`.
//!
//! A patched batch doesn't have this: its next demo loads from a command in
//! the demo before it, not from the hook.

use std::path::Path;

use crate::game_config::repeat_risks::first_repeat_risk;
use crate::messages::configs_again as text;

/// The batch file's line that asks for the rerun (goldsrc-hooks
/// `batch::configs_again::ASK_LINE`).
const ASK_LINE: &str = "//configs";

/// What a line to run after the configs starts with (goldsrc-hooks
/// `batch::configs_again::AFTER_LINE`).
const AFTER_LINE: &str = "//after_configs\t";

/// The hook's switch, which a DLL that can do this carries as text.
pub const SETTING: &str = "ds_capture_rerun_configs";

/// Whether the hook DLL at `dll` runs the configs again when asked. An older
/// one, or one that can't be read, doesn't.
fn hook_reruns_configs(dll: &Path) -> bool {
    std::fs::read(dll).is_ok_and(|bytes| {
        bytes
            .windows(SETTING.len())
            .any(|w| w == SETTING.as_bytes())
    })
}

/// What a batch sets once and a config could set back, sent again after the
/// configs: the helper cfg (the batch's aliases and HLAE's FFmpeg settings),
/// where the game's window goes (`window`), Configuration > Players' box
/// (#428) and, when a demo plays from another drive, the hook's opens (#779).
pub fn lines_after(
    window: Vec<String>,
    player_overrides: Option<bool>,
    other_drives_in_place: bool,
) -> Vec<String> {
    let mut lines = vec![crate::patch::batch_reuse::HELPER_CFG_LINE.to_string()];
    lines.extend(window);
    let mut lines = crate::game_handoff::with_player_overrides(lines, player_overrides, true);
    if other_drives_in_place {
        lines.push(crate::preview_in_place::OTHER_DRIVES_ON.to_string());
    }
    lines
}

/// The batch file `text` asking the hook DLL at `dll` to run the configs in
/// `game_dir` again before each demo and `after` after them. `text` as it is
/// when the DLL can't, or when a config has a line that shouldn't run twice.
/// The activity log says which.
pub fn batch_with_configs(text: String, dll: &Path, game_dir: &Path, after: &[String]) -> String {
    if !hook_reruns_configs(dll) {
        return text;
    }
    if let Some(risk) = first_repeat_risk(game_dir) {
        crate::log_markdown(&text::configs_run_once(&risk));
        return text;
    }
    crate::log_markdown(&text::configs_run_again());
    asking(&text, after)
}

/// `text` with the two kinds of line below its first line, the header.
fn asking(text: &str, after: &[String]) -> String {
    let (header, rest) = text.split_once('\n').unwrap_or((text, ""));
    let after: String = after
        .iter()
        .map(|line| format!("{AFTER_LINE}{line}\n"))
        .collect();
    format!("{header}\n{ASK_LINE}\n{after}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn an_older_hook_dll_is_not_asked() {
        assert_eq!(
            asked("configs_old_dll", "gamma 3\n", "ds_capture_batch"),
            FILE
        );
    }

    #[test]
    fn studios_own_settings_go_back_on_top_of_the_configs() {
        let window = vec!["ds_capture_stay_behind 1".to_string()];
        assert_eq!(
            lines_after(window.clone(), Some(true), true),
            [
                "exec dodstudio_helper.cfg",
                "ds_capture_stay_behind 1",
                "ds_player_overrides 1",
                "ds_demo_other_drives 1",
            ]
        );
        assert_eq!(
            lines_after(window, None, false),
            ["exec dodstudio_helper.cfg", "ds_capture_stay_behind 1"]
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
