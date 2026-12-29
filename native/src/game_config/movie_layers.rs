//! Which settings make a take more than one plain picture with sound (#1863).
//!
//! A batch that records the finished clip's picture (`CaptureCodec::HevcNvenc`)
//! has nothing left to render, only its sound to add. HLAE's extra layers and a
//! take with no sound both still need the render, so such a batch records in
//! Ut Video instead (`PatcherConfig::settle_capture_codec`).

use super::cfg_scan::{assigned_cvar, commands_in, scan};
use super::console_line::leading_number;
use super::game_dir_for;
use super::init_stated::init_values_for;
use crate::patch::types::{CaptureCodec, CaptureMode, PatcherConfig};

/// HLAE's sound beside the picture: off at 0.
const SOUND: &str = "mirv_movie_export_sound";
/// What is looked for. The layers are on at any value but 0: HLAE writes each
/// as streams of its own beside the picture.
const WATCHED: [&str; 5] = [
    "mirv_movie_separate_hud",
    "mirv_movie_splitstreams",
    "mirv_movie_depthdump",
    "mirv_movie_stereomode",
    SOUND,
];

impl PatcherConfig {
    /// Puts the Capture Codec back to Ut Video when a batch asks for more
    /// than one plain picture with sound, and says which command asked (#1863).
    ///
    /// The layers of `mirv_movie_separate_hud` and `mirv_movie_splitstreams`
    /// go through the render as they always did, and a take with its sound
    /// off has nothing for the finish to add. `None` leaves the codec alone.
    pub fn settle_capture_codec(&mut self) -> Option<&'static str> {
        if self.capture_mode != CaptureMode::DirectToVideo
            || !self.ffmpeg_capture_codec.records_finished_picture()
        {
            return None;
        }
        let why = first_that_needs_a_render(self)?;
        self.ffmpeg_capture_codec = CaptureCodec::UtVideo;
        Some(why)
    }
}

/// The first setting that turns on a layer, or the sound off, by name: in the
/// game's start-up configs, in Initial Commands (the configs they `exec`
/// included), then in Scheduled Commands. Any one counts, also one that a
/// later line turns back: a layer that comes on for part of a batch still
/// needs the render, and Ut Video records every take right.
///
/// The start-up configs are read fresh, not from `scan_cached`: the notice
/// names the setting, so the next batch has to see it taken out.
fn first_that_needs_a_render(config: &PatcherConfig) -> Option<&'static str> {
    let startup = game_dir_for(config).map(|dir| scan(&dir));
    let in_startup = startup
        .iter()
        .flat_map(|scan| &scan.settings)
        .map(|s| (s.cvar.clone(), s.value.clone()));
    let scheduled = config
        .custom_commands
        .iter()
        .flat_map(|c| commands_in(&c.command))
        .filter_map(|command| assigned_cvar(&command));
    in_startup
        .chain(init_values_for(config, &WATCHED))
        .chain(scheduled)
        .find_map(|(name, value)| needs_a_render(&name, &value))
}

fn needs_a_render(name: &str, value: &str) -> Option<&'static str> {
    let watched = WATCHED.into_iter().find(|w| w.eq_ignore_ascii_case(name))?;
    let is_on = leading_number(value)? != 0.0;
    (is_on != (watched == SOUND)).then_some(watched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::types::{CommandRelation, CustomCommand};
    use crate::test_support::fake_game;

    fn initial(line: &str) -> PatcherConfig {
        PatcherConfig {
            init_commands: vec![line.to_string()],
            hook_runs_batch: true,
            ..PatcherConfig::default()
        }
    }

    fn asks(line: &str) -> Option<&'static str> {
        first_that_needs_a_render(&initial(line))
    }

    #[test]
    fn a_layer_that_is_turned_on_needs_a_render() {
        assert_eq!(
            asks("mirv_movie_separate_hud 1"),
            Some("mirv_movie_separate_hud")
        );
        assert_eq!(
            asks("cl_minimap 0; MIRV_movie_splitstreams \"3\""),
            Some("mirv_movie_splitstreams")
        );
    }

    #[test]
    fn so_does_every_other_stream_of_hlaes() {
        for name in ["mirv_movie_depthdump", "mirv_movie_stereomode"] {
            assert_eq!(asks(&format!("{name} 1")), Some(name));
        }
    }

    #[test]
    fn a_start_up_config_edited_between_batches_is_read_again() {
        let (root, exe) = fake_game("layers_edited", "mirv_movie_separate_hud 1\n", None);
        let mut config = initial("cl_minimap 0");
        config.game_path = exe.to_string_lossy().to_string();
        assert!(first_that_needs_a_render(&config).is_some());
        std::fs::write(root.join("dod").join("config.cfg"), "echo hi\n").unwrap();
        assert_eq!(first_that_needs_a_render(&config), None);
    }

    #[test]
    fn a_take_with_its_sound_off_needs_a_render() {
        assert_eq!(asks("mirv_movie_export_sound 0"), Some(SOUND));
        assert_eq!(asks("mirv_movie_export_sound 1"), None);
    }

    #[test]
    fn a_layer_left_off_or_only_named_needs_nothing() {
        for line in [
            "mirv_movie_separate_hud 0",
            "mirv_movie_separate_hud",
            "// mirv_movie_separate_hud 1",
            "echo mirv_movie_splitstreams 3",
            "",
        ] {
            assert_eq!(asks(line), None, "{line}");
        }
    }

    #[test]
    fn a_scheduled_command_counts_too() {
        let config = PatcherConfig {
            custom_commands: vec![CustomCommand {
                command: "mirv_movie_splitstreams 3".to_string(),
                offset: 2.0,
                relation: CommandRelation::Before,
            }],
            ..PatcherConfig::default()
        };
        assert_eq!(
            first_that_needs_a_render(&config),
            Some("mirv_movie_splitstreams")
        );
    }

    #[test]
    fn so_does_a_start_up_config_and_one_an_initial_command_execs() {
        let on = "mirv_movie_separate_hud 1\n";
        let (_root, exe) = fake_game("layers_startup", on, None);
        let mut config = initial("cl_minimap 0");
        config.game_path = exe.to_string_lossy().to_string();
        assert_eq!(
            first_that_needs_a_render(&config),
            Some("mirv_movie_separate_hud")
        );

        let (root, exe) = fake_game("layers_exec", "echo hi\n", None);
        std::fs::write(root.join("dod").join("movie.cfg"), on).unwrap();
        config.game_path = exe.to_string_lossy().to_string();
        assert_eq!(first_that_needs_a_render(&config), None);
        config.init_commands = vec!["exec movie.cfg".to_string()];
        assert_eq!(
            first_that_needs_a_render(&config),
            Some("mirv_movie_separate_hud")
        );
    }
}
