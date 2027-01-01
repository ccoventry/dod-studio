// messages/sound_export.rs
// Whether a batch's takes record sound (`game_config::sound_export`, #2300):
// the one activity-log line each capture batch writes. Each function returns
// the text only.

use std::fmt::Display;

use crate::patch::types::CommandRelation;

/// Where a value came from, for a value Initial Commands state.
pub const INITIAL_COMMANDS: &str = "Initial Commands";

/// Where a value came from, for a config the game runs.
pub fn config_line(file: impl Display, line: usize) -> String {
    format!("`{file}` line {line}")
}

/// Where a value came from, for a config an `exec` in Initial Commands runs
/// in a seeking batch. The `exec` in brackets, so the sentence it
/// sits in still reads.
pub fn exec_line(file: impl Display, line: usize, exec: impl Display) -> String {
    format!("`{file}` line {line} (run by `{exec}` in Initial Commands)")
}

/// Where a value came from, for a Scheduled Command before each highlight.
pub fn scheduled_before(offset_seconds: f32) -> String {
    format!("Scheduled Commands ({offset_seconds} s before each highlight)")
}

/// What sound export gives a take, by capture mode: AGR mode puts the sound
/// beside the clip's `.agr`; the other modes keep it in the take.
fn what_a_take_gets(agr: bool) -> &'static str {
    if agr {
        "each `.agr` gets its sound beside it"
    } else {
        "each take gets its `sound.wav`"
    }
}

/// Nothing stated a value, so Studio sent its own.
pub fn on_by_studio(cvar: &str, value: &str, agr: bool) -> String {
    let gets = what_a_take_gets(agr);
    format!(
        "🔊 **Sound**: on. Nothing in Initial Commands or the game's configs sets `{cvar}`, so Studio sends `{cvar} {value}` and {gets}."
    )
}

/// The user's own value turns sound export on.
pub fn on_as_stated(cvar: &str, value: &str, source: impl Display) -> String {
    format!("🔊 **Sound**: on, from `{cvar} {value}` in {source}.")
}

/// The user's own value turns sound export off, and Studio keeps it.
pub fn off(cvar: &str, value: &str, source: impl Display, agr: bool) -> String {
    let lost = if agr {
        "no `.agr` gets its sound beside it as a `.wav`"
    } else {
        "no take gets a `sound.wav`, and Render Studio gives each clip a silent sound track"
    };
    format!(
        "⚠️ **No sound in this batch's takes**: `{cvar} {value}` in {source} turns HLAE's sound \
         export off, so {lost}. Studio keeps the value as set. To record sound, remove that line \
         or set it to 1."
    )
}

/// When a Scheduled Command that runs once the clip is being captured does.
pub fn once_capturing(relation: CommandRelation, offset_seconds: f32) -> String {
    match relation {
        CommandRelation::Before => {
            format!("{offset_seconds} s before each highlight, once its capture has started,")
        }
        CommandRelation::After => format!("{offset_seconds} s after each highlight"),
    }
}

/// `line` with a note added for a Scheduled Command that runs `when`
/// ([`once_capturing`]) and turns sound the other way for a later highlight of
/// the same demo.
pub fn turned_for_later_clips(
    line: &str,
    cvar: &str,
    value: &str,
    when: impl Display,
    on: bool,
) -> String {
    let turns = if on { "on" } else { "off" };
    format!(
        "{line} A Scheduled Command {when} then sets `{cvar} \
         {value}`, which turns sound {turns} for any later highlight of the same demo."
    )
}
