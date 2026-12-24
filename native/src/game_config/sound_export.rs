//! Whether a capture's takes record sound: HLAE's `mirv_movie_export_sound`
//! (#2300).
//!
//! HLAE leaves it at 0, and at 0 it writes no `sound.wav` beside a take's
//! streams, so Studio turns it on with its own capture commands when nothing
//! else states it. What the user states wins, with the precedence
//! `ring_limit` uses: Initial Commands (with a config they `exec` in a Seek
//! Between Clips batch) first, a config the game runs at start-up next,
//! Studio's own value last. A stated 0 is kept, never overruled, and the
//! batch says in the activity log that its takes will have no sound.
//!
//! Read-only, like everything here that reads the user's configs.

use super::console_line::leading_number;
use super::{cfg_scan, game_dir_for, init_stated};
use crate::patch::CaptureMode;
use crate::patch::types::PatcherConfig;

/// HLAE's switch for writing a take's `sound.wav`.
pub const SOUND_EXPORT_CVAR: &str = "mirv_movie_export_sound";

/// What Studio sends when nothing states a value. One constant, so the
/// default is a one-line change.
const STUDIO_VALUE: &str = "1";

/// Where a stated `mirv_movie_export_sound` comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundExportSource {
    /// Initial Commands, or a config they `exec` in a Seek Between Clips
    /// batch.
    Initial,
    /// A config the game runs at start-up: its file name and line.
    Config { file: String, line: usize },
}

/// A `mirv_movie_export_sound` value the user stated, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatedSoundExport {
    pub value: String,
    pub source: SoundExportSource,
}

impl StatedSoundExport {
    /// Whether this value turns sound export off. The game reads a cvar's
    /// text with `atof`, so `0`, `0.0` and a word are all 0.
    pub fn is_off(&self) -> bool {
        leading_number(&self.value).is_none_or(|v| v == 0.0)
    }
}

/// The `mirv_movie_export_sound` the user states for `config`'s batch, if
/// anything does: the last one Initial Commands state (as the batch delivers
/// them, `init_stated`), else the one a config the game runs leaves in
/// effect. Reads configs; never writes one.
pub fn stated_sound_export(config: &PatcherConfig) -> Option<StatedSoundExport> {
    if let Some((_, value)) = init_stated::init_values_for(config, &[SOUND_EXPORT_CVAR]).pop() {
        return Some(StatedSoundExport {
            value,
            source: SoundExportSource::Initial,
        });
    }
    let dir = game_dir_for(config)?;
    let scan = cfg_scan::scan_cached(&dir);
    let setting = scan.effective(SOUND_EXPORT_CVAR)?;
    Some(StatedSoundExport {
        value: setting.value.clone(),
        source: SoundExportSource::Config {
            file: setting.file_name(),
            line: setting.line,
        },
    })
}

/// The command `final_init_commands` adds so takes have sound: `None` when
/// the user states a value, which is then the one that applies.
pub(super) fn sound_export_default(config: &PatcherConfig) -> Option<String> {
    stated_sound_export(config)
        .is_none()
        .then(|| format!("{SOUND_EXPORT_CVAR} {STUDIO_VALUE}"))
}

/// Writes one activity-log line saying whether `config`'s batch records
/// sound and what decided it. Nothing for an OBS batch: OBS records its own
/// audio and HLAE's movie recorder never starts.
pub(crate) fn log_sound_export(config: &PatcherConfig) {
    if config.capture_mode == CaptureMode::Obs {
        return;
    }
    let line = match stated_sound_export(config) {
        None => crate::messages::sound_export::on_by_studio(SOUND_EXPORT_CVAR, STUDIO_VALUE),
        Some(stated) => {
            let source = match &stated.source {
                SoundExportSource::Initial => {
                    crate::messages::sound_export::INITIAL_COMMANDS.to_string()
                }
                SoundExportSource::Config { file, line } => {
                    crate::messages::sound_export::config_line(file, *line)
                }
            };
            if stated.is_off() {
                crate::messages::sound_export::off(SOUND_EXPORT_CVAR, &stated.value, source)
            } else {
                crate::messages::sound_export::on_as_stated(
                    SOUND_EXPORT_CVAR,
                    &stated.value,
                    source,
                )
            }
        }
    };
    crate::log_markdown(&line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_game;

    fn config_for(exe: &std::path::Path, init: &[&str]) -> PatcherConfig {
        PatcherConfig {
            game_path: exe.to_string_lossy().to_string(),
            init_commands: init.iter().map(|s| s.to_string()).collect(),
            ..PatcherConfig::default()
        }
    }

    #[test]
    fn with_nothing_stating_it_studio_turns_sound_export_on() {
        let (_root, exe) = fake_game("sound_unstated", "echo hi\n", None);
        let config = config_for(&exe, &[]);
        assert_eq!(stated_sound_export(&config), None);
        assert_eq!(
            sound_export_default(&config).as_deref(),
            Some("mirv_movie_export_sound 1")
        );
    }

    #[test]
    fn a_config_that_turns_sound_off_is_kept_and_named() {
        let (_root, exe) = fake_game(
            "sound_config_off",
            "exec movie.cfg\n",
            Some("mirv_movie_export_sound 0\n"),
        );
        let config = config_for(&exe, &[]);
        let stated = stated_sound_export(&config).unwrap();
        assert!(stated.is_off());
        assert_eq!(
            stated.source,
            SoundExportSource::Config {
                file: "movie.cfg".to_string(),
                line: 1
            }
        );
        assert_eq!(sound_export_default(&config), None, "the config's 0 stands");
    }

    #[test]
    fn a_config_nothing_runs_states_nothing() {
        let (_root, exe) = fake_game(
            "sound_config_unrun",
            "echo hi\n",
            Some("mirv_movie_export_sound 0\n"),
        );
        let config = config_for(&exe, &[]);
        assert_eq!(stated_sound_export(&config), None);
        assert!(sound_export_default(&config).is_some());
    }

    #[test]
    fn initial_commands_outrank_a_config() {
        let (_root, exe) = fake_game("sound_init_outranks", "mirv_movie_export_sound 0\n", None);
        let config = config_for(&exe, &["mirv_movie_export_sound 1"]);
        let stated = stated_sound_export(&config).unwrap();
        assert_eq!(stated.source, SoundExportSource::Initial);
        assert!(!stated.is_off());
        assert_eq!(sound_export_default(&config), None);
    }

    #[test]
    fn the_last_initial_command_wins_like_the_console_does() {
        let config = PatcherConfig {
            init_commands: vec![
                "mirv_movie_export_sound 1".to_string(),
                "mirv_movie_export_sound 0".to_string(),
            ],
            ..PatcherConfig::default()
        };
        assert!(stated_sound_export(&config).unwrap().is_off());
    }

    #[test]
    fn a_word_or_zero_point_zero_reads_as_off_like_atof() {
        let stated = |value: &str| StatedSoundExport {
            value: value.to_string(),
            source: SoundExportSource::Initial,
        };
        assert!(stated("0").is_off());
        assert!(stated("0.0").is_off());
        assert!(stated("off").is_off());
        assert!(!stated("1").is_off());
    }
}
