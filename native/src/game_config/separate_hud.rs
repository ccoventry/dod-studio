//! Whether a capture writes the HUD as streams of its own
//! (`mirv_movie_separate_hud`): what the batch's own commands state, else
//! what an executed game config sets.

use super::console_line::leading_number;
use super::{cfg_scan, game_dir_for, init_stated};
use crate::patch::types::PatcherConfig;

const SEPARATE_HUD: &str = "mirv_movie_separate_hud";

/// Whether HLAE will write `hudcolor` and `hudalpha` beside each take's
/// picture, so the free-space planning counts all three.
///
/// Initial Commands outrank an executed config, as `ring_limit` and
/// `capture_fov_resolved` read theirs. A Scheduled Command that turns it on
/// counts too, whatever the others say: it is on for the clips it runs
/// before, and what a later "off" does to a clip is unmeasured
/// (`cfg_scan::MID_DEMO_HAZARDS`), so the planning goes by the larger take.
///
/// Reads config files. Never writes one.
pub fn separate_hud(config: &PatcherConfig) -> bool {
    let scheduled_on = init_stated::scheduled_values_for(config, &[SEPARATE_HUD])
        .iter()
        .any(|(_, value)| is_on(value));
    scheduled_on || stated_by_init(config).unwrap_or_else(|| on_in_game_config(config))
}

/// The last value Initial Commands state, if they state one.
fn stated_by_init(config: &PatcherConfig) -> Option<bool> {
    init_stated::init_values_for(config, &[SEPARATE_HUD])
        .last()
        .map(|(_, value)| is_on(value))
}

/// The console line that gives a game that is already open the value it would
/// have had at a launch: what the configs it runs then set, else off. The open
/// game keeps what an earlier batch, a config edited since or the console left
/// on, and HLAE would then write streams the batch planned no room for, with
/// the HUD missing from the picture. The batch's own commands run after it.
pub fn at_launch_line(config: &PatcherConfig) -> String {
    format!("{SEPARATE_HUD} {}", u8::from(on_in_game_config(config)))
}

fn on_in_game_config(config: &PatcherConfig) -> bool {
    game_dir_for(config).is_some_and(|dir| {
        cfg_scan::scan_cached(&dir)
            .effective(SEPARATE_HUD)
            .is_some_and(|setting| is_on(&setting.value))
    })
}

/// Any number but 0 is on; a word reads as 0, as the engine's `atof` has it.
fn is_on(value: &str) -> bool {
    leading_number(&cfg_scan::unquote(value)).is_some_and(|number| number != 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::{CommandRelation, CustomCommand};
    use crate::test_support::fake_game;

    fn typed(init: &[&str], scheduled: &[&str]) -> PatcherConfig {
        PatcherConfig {
            init_commands: init.iter().map(|s| s.to_string()).collect(),
            custom_commands: scheduled
                .iter()
                .map(|command| CustomCommand {
                    command: command.to_string(),
                    offset: 2.0,
                    relation: CommandRelation::Before,
                })
                .collect(),
            ..PatcherConfig::default()
        }
    }

    #[test]
    fn off_unless_something_turns_it_on() {
        assert!(!separate_hud(&typed(&[], &[])));
        assert!(!separate_hud(&typed(&["mirv_movie_separate_hud 0"], &[])));
        assert!(!separate_hud(&typed(&["mirv_movie_separate_hud"], &[])));
    }

    #[test]
    fn the_last_initial_command_decides() {
        let on = "mirv_movie_separate_hud 1";
        let off = "mirv_movie_separate_hud 0";
        assert!(separate_hud(&typed(&[on], &[])));
        assert!(separate_hud(&typed(
            &["MIRV_Movie_Separate_Hud \"1\""],
            &[]
        )));
        assert!(!separate_hud(&typed(&[on, off], &[])));
        assert!(separate_hud(&typed(&[off, on], &[])));
    }

    #[test]
    fn a_scheduled_command_turns_it_on_over_an_initial_one() {
        assert!(separate_hud(&typed(
            &["mirv_movie_separate_hud 0"],
            &["mirv_movie_separate_hud 1"]
        )));
    }

    /// A Seek Between Clips batch runs both lists through the console, so an
    /// `exec` there runs its config; a patched batch's demo filter drops it.
    #[test]
    fn a_config_a_command_execs_counts_only_when_the_batch_runs_it() {
        let (root, exe) = fake_game("separate_hud_exec", "echo hi\n", None);
        std::fs::write(
            root.join("dod").join("hud.cfg"),
            "mirv_movie_separate_hud 1\n",
        )
        .unwrap();
        for (init, scheduled) in [
            (&["exec hud.cfg"][..], &[][..]),
            (&[][..], &["exec hud.cfg"][..]),
        ] {
            let mut config = typed(init, scheduled);
            config.game_path = exe.to_string_lossy().to_string();
            config.hook_runs_batch = true;
            assert!(separate_hud(&config), "{init:?} {scheduled:?}");
            config.hook_runs_batch = false;
            assert!(!separate_hud(&config), "{init:?} {scheduled:?}");
        }
    }

    #[test]
    fn a_config_the_game_runs_turns_it_on_until_initial_commands_say_otherwise() {
        let (_root, exe) = fake_game(
            "separate_hud",
            "exec movie.cfg\n",
            Some("mirv_movie_separate_hud \"1\"\n"),
        );
        let mut config = PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            ..PatcherConfig::default()
        };
        assert!(separate_hud(&config));
        config.init_commands = vec!["mirv_movie_separate_hud 0".to_string()];
        assert!(!separate_hud(&config));
        assert_eq!(at_launch_line(&config), "mirv_movie_separate_hud 1");
    }
}
