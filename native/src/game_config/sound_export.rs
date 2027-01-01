//! Whether a capture's takes record sound: HLAE's `mirv_movie_export_sound`
//! (#2300).
//!
//! HLAE leaves it at 0, and at 0 it writes no `sound.wav` beside a take's
//! streams, so Studio turns it on with its own capture commands when nothing
//! else states it. What the user states wins, with the precedence
//! `ring_limit` uses: Initial Commands (with a config they `exec` in a seeking
//! batch) first, a config the game runs at start-up next,
//! Studio's own value last. A stated 0 is kept, never overruled, and the
//! batch says in the activity log that its takes will have no sound.
//!
//! Which configs run at start-up, and in which order, is `cfg_scan`'s entry
//! list: the decision reads [`cfg_scan::CfgScan::effective`], so it follows
//! that list when it changes.
//!
//! Read-only, like everything here that reads the user's configs.

use super::console_line::leading_number;
use super::{cfg_scan, game_dir_for, init_stated};
use crate::patch::CaptureMode;
use crate::patch::types::{CommandRelation, PatcherConfig};

/// HLAE's switch for writing a take's `sound.wav`.
pub const SOUND_EXPORT_CVAR: &str = "mirv_movie_export_sound";

/// What Studio sends when nothing states a value. One constant, so the
/// default is a one-line change.
const STUDIO_VALUE: &str = "1";

/// Whether Studio sends a config's own value again with its capture
/// commands, when a config the game runs states one and no Initial Command
/// does. An open game (#725) runs no config again, so without it a 0 an
/// earlier batch's Initial Command left there would stay, and the log would
/// name the config's 1 for takes with no sound. Sending the config's own
/// value overrides nothing the user states. An owner choice (#2300): `false`
/// sends nothing then, as the first version of this did.
const RESEND_CONFIG_VALUE: bool = true;

/// Where a stated `mirv_movie_export_sound` comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundExportSource {
    /// Typed in Initial Commands.
    Initial,
    /// A line of a config an `exec` in Initial Commands runs, in a
    /// seeking batch: the file's name, the line and the `exec`.
    Exec {
        file: String,
        line: usize,
        exec: String,
    },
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
    /// Whether this value turns sound export off.
    pub fn is_off(&self) -> bool {
        is_off(&self.value)
    }
}

/// Whether `value` turns sound export off. The game reads a cvar's text with
/// `atof`, so `0`, `0.0` and a word are all 0.
fn is_off(value: &str) -> bool {
    leading_number(value).is_none_or(|v| v == 0.0)
}

/// A Scheduled Command's `mirv_movie_export_sound`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledSoundExport {
    pub value: String,
    pub offset_seconds: f32,
    pub relation: CommandRelation,
}

/// The Scheduled Commands that set `mirv_movie_export_sound`. HLAE reads it
/// as a recording starts and not again, so a command that runs once the
/// clip is being captured changes only the clips after it (measured in the
/// game: a 0 set 1 s before the kill, inside the 5 s start lead, left that
/// clip its `sound.wav`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScheduledSoundExports {
    /// The last one to run ahead of each clip's recording: the value it sees.
    pub before_clip: Option<ScheduledSoundExport>,
    /// The last one to run once the recording has started, before or after
    /// the highlight: what a later highlight of the same demo starts with.
    pub from_clip_on: Option<ScheduledSoundExport>,
}

/// The `mirv_movie_export_sound` the user states for `config`'s batch, if
/// anything does: the last one Initial Commands state (as the batch delivers
/// them, `init_stated`), else the one a config the game runs leaves in
/// effect. Reads configs; never writes one.
pub fn stated_sound_export(config: &PatcherConfig) -> Option<StatedSoundExport> {
    if let Some(stated) = init_stated::init_stated_for(config, &[SOUND_EXPORT_CVAR]).pop() {
        let source = match stated.from_exec {
            Some(at) => SoundExportSource::Exec {
                file: at.file,
                line: at.line,
                exec: at.exec,
            },
            None => SoundExportSource::Initial,
        };
        return Some(StatedSoundExport {
            value: stated.value,
            source,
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

/// What `config`'s Scheduled Commands set `mirv_movie_export_sound` to, in
/// the order the engine reaches them; a line the demo filter drops sets
/// nothing in a patched batch. Studio never overrides one: it runs after
/// Studio's own capture commands.
pub fn scheduled_sound_export(config: &PatcherConfig) -> ScheduledSoundExports {
    let mut out = ScheduledSoundExports::default();
    for scheduled in super::cfg_report::application_order(&config.custom_commands) {
        if !config.hook_runs_batch && cfg_scan::demo_filter_rule(&scheduled.command).is_some() {
            continue;
        }
        for command in cfg_scan::commands_in(&scheduled.command) {
            let Some((cvar, value)) = cfg_scan::assigned_cvar(&command) else {
                continue;
            };
            if !cvar.eq_ignore_ascii_case(SOUND_EXPORT_CVAR) {
                continue;
            }
            let found = Some(ScheduledSoundExport {
                value,
                offset_seconds: scheduled.offset,
                relation: scheduled.relation,
            });
            // One at the record start itself is moved a tick past it
            // (`schedule::custom_command_tick`).
            let ahead = scheduled.relation == CommandRelation::Before
                && scheduled.offset > config.record_start_lead;
            if ahead {
                out.before_clip = found;
            } else {
                out.from_clip_on = found;
            }
        }
    }
    out
}

/// The command `final_init_commands` adds so takes have sound, if it adds
/// one: none in OBS mode, where HLAE records nothing and OBS its own audio.
pub(super) fn sound_export_default(config: &PatcherConfig) -> Option<String> {
    if config.capture_mode == CaptureMode::Obs {
        return None;
    }
    studio_command(stated_sound_export(config).as_ref())
}

/// Studio's command when all it does is send a config's own value again
/// ([`RESEND_CONFIG_VALUE`]), else `None`. It changes nothing the configs
/// set, so the Commands tab's conflict rule doesn't count it as Studio's.
pub(super) fn resent_config_command(config: &PatcherConfig) -> Option<String> {
    if config.capture_mode == CaptureMode::Obs {
        return None;
    }
    let stated = stated_sound_export(config)?;
    match stated.source {
        SoundExportSource::Config { .. } => studio_command(Some(&stated)),
        _ => None,
    }
}

/// What Studio sends for what the user states: its own value when nothing
/// does, the config's own value again when only a config does
/// ([`RESEND_CONFIG_VALUE`]), and nothing when Initial Commands do.
fn studio_command(stated: Option<&StatedSoundExport>) -> Option<String> {
    let Some(stated) = stated else {
        return Some(format!("{SOUND_EXPORT_CVAR} {STUDIO_VALUE}"));
    };
    match stated.source {
        SoundExportSource::Config { .. } if RESEND_CONFIG_VALUE => Some(format!(
            "{SOUND_EXPORT_CVAR} {}",
            resent_value(&stated.value)
        )),
        _ => None,
    }
}

/// A config's value as Studio sends it again: as written when it is a plain
/// number, else the 0 or 1 the game reads it as, so the command stays one
/// short word whatever the config holds.
fn resent_value(value: &str) -> &str {
    let plain = value.len() <= 16 && value.parse::<f64>().is_ok();
    match (plain, is_off(value)) {
        (true, _) => value,
        (false, true) => "0",
        (false, false) => "1",
    }
}

/// Where `source` is, as the activity log names it.
fn source_text(source: &SoundExportSource) -> String {
    use crate::messages::sound_export as text;
    match source {
        SoundExportSource::Initial => text::INITIAL_COMMANDS.to_string(),
        SoundExportSource::Exec { file, line, exec } => text::exec_line(file, *line, exec),
        SoundExportSource::Config { file, line } => text::config_line(file, *line),
    }
}

/// The activity-log line for a batch in `mode` whose user states `stated`
/// and whose Scheduled Commands set `scheduled`: whether its takes record
/// sound and what decided it. `None` for an OBS batch, which records its own
/// audio while HLAE's movie recorder never starts.
pub fn sound_export_line(
    mode: CaptureMode,
    stated: Option<&StatedSoundExport>,
    scheduled: &ScheduledSoundExports,
) -> Option<String> {
    use crate::messages::sound_export as text;
    let agr = match mode {
        CaptureMode::Obs => return None,
        CaptureMode::Agr => true,
        CaptureMode::FrameSequence | CaptureMode::DirectToVideo => false,
    };
    let cvar = SOUND_EXPORT_CVAR;
    // The value recording sees, and where it comes from: a Scheduled Command
    // ahead of each clip runs after everything else.
    let line = match (&scheduled.before_clip, stated) {
        (None, None) => text::on_by_studio(cvar, STUDIO_VALUE, agr),
        (Some(before), _) => {
            let source = text::scheduled_before(before.offset_seconds);
            on_or_off(&before.value, &source, agr)
        }
        (None, Some(stated)) => on_or_off(&stated.value, &source_text(&stated.source), agr),
    };
    let on = match (&scheduled.before_clip, stated) {
        (Some(before), _) => !is_off(&before.value),
        (None, Some(stated)) => !stated.is_off(),
        (None, None) => true,
    };
    // A value left for a later clip matters only when it turns sound the
    // other way, and only when no command ahead of that clip sets it again.
    Some(match (&scheduled.before_clip, &scheduled.from_clip_on) {
        (None, Some(left)) if is_off(&left.value) == on => {
            let when = text::once_capturing(left.relation, left.offset_seconds);
            text::turned_for_later_clips(&line, cvar, &left.value, when, !on)
        }
        _ => line,
    })
}

/// The on or off line for a stated `value` from `source`.
fn on_or_off(value: &str, source: &str, agr: bool) -> String {
    use crate::messages::sound_export as text;
    if is_off(value) {
        text::off(SOUND_EXPORT_CVAR, value, source, agr)
    } else {
        text::on_as_stated(SOUND_EXPORT_CVAR, value, source)
    }
}

/// [`sound_export_line`] for `config`'s batch.
fn line_for(config: &PatcherConfig) -> Option<String> {
    sound_export_line(
        config.capture_mode,
        stated_sound_export(config).as_ref(),
        &scheduled_sound_export(config),
    )
}

/// Writes `config`'s batch's sound line to the activity log, once per
/// capture batch (`build_batch_queue`; a Watch in Game records nothing, so
/// it writes none).
pub(crate) fn log_sound_export(config: &PatcherConfig) {
    if let Some(line) = line_for(config) {
        crate::log_markdown(&line);
    }
}

/// For a batch planned seeking that falls back to patching (`config` has
/// `hook_runs_batch` off already): writes the sound line again when the
/// patched batch's differs from the one the seeking plan wrote.
pub fn log_again_for_patched(config: &PatcherConfig) {
    let seeking = PatcherConfig {
        hook_runs_batch: true,
        ..config.clone()
    };
    let patched = line_for(config);
    if patched != line_for(&seeking)
        && let Some(line) = patched
    {
        crate::log_markdown(&line);
    }
}

#[cfg(test)]
#[path = "sound_export_tests.rs"]
mod tests;
