//! The setting values view (#478): every setting, its value, and where the
//! value came from.
//!
//! With the game open (one Studio started, from the configured install) the
//! values are the game's own, asked over its cvars pipe
//! (`sys::game_cvars`): every cvar, defaults and whatever a bind, an `exec` or
//! the console set included. With it closed, they are what the config files
//! and Studio's lists state (`cfg_report::stated_for_view`, the same commands
//! the value warnings weigh). Either way, each row says which configs and
//! lists state a value for it.
//!
//! Read-only: nothing here writes a config file or sets anything in the game.

use serde::{Deserialize, Serialize};

use crate::game_config::cfg_report::{CfgReportRequest, StatedForView, ValueSourceRow};
use crate::game_config::cfg_scan::{StatedValue, ValueSource, same_value};
use crate::sys::game_cvars::{CvarAnswer, LiveCvar};

/// One setting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingValueRow {
    pub name: String,
    /// The game's value (live), or the value in effect when a highlight
    /// records (from files). `None` for a password the game didn't send.
    pub value: Option<String>,
    /// A password (`FCVAR_PROTECTED`): its value is never shown.
    pub protected: bool,
    /// Every value the configs and Studio's lists state, in the order the
    /// engine runs them; Scheduled `After`s last. Empty when nothing does.
    pub stated: Vec<ValueSourceRow>,
    /// The stated value in effect when a highlight records: the last one
    /// before it.
    pub applies: Option<ValueSourceRow>,
    /// Live only: the game's value is not what the last config line that
    /// sets it says, so a bind, the console or a later `exec` changed it.
    pub changed_since_configs: bool,
}

/// Why the values came from the files although a game is running.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NotLive {
    /// The running game is another install's.
    OtherInstall,
    /// The game wasn't started by Studio, or its hook is older than #478.
    NotListening,
    /// The game ran no frame in time (a map loading).
    Busy,
    /// Asking failed; `SettingValues::error` says how.
    Failed,
}

/// The view, as the frontend draws it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingValues {
    /// The values are the running game's.
    pub live: bool,
    /// The game that answered.
    pub pid: Option<u32>,
    /// Why a running game didn't give the values; `None` when it did or no
    /// game runs.
    pub not_live: Option<NotLive>,
    /// What went wrong asking, for [`NotLive::Failed`].
    pub error: Option<String>,
    /// The game folder beside the configured `hl.exe` was found.
    pub game_dir_found: bool,
    /// Sorted by name.
    pub rows: Vec<SettingValueRow>,
    /// Live only: names the configs or lists state that the game has no
    /// setting for (commands such as `echo`, HLAE's `mirv_` commands, or a
    /// typo), sorted.
    pub not_settings: Vec<String>,
}

/// The last value a config file states (not an Initial `exec`'s file: that
/// runs only in a batch).
fn last_config_value(values: &[StatedValue]) -> Option<&str> {
    values
        .iter()
        .rfind(|v| matches!(v.source, ValueSource::Config { .. }))
        .map(|v| v.value.as_str())
}

fn stated_rows(pool: &[StatedValue], afters: &[&StatedValue]) -> Vec<ValueSourceRow> {
    pool.iter()
        .chain(afters.iter().copied())
        .map(ValueSourceRow::from)
        .collect()
}

/// What the view knows from the files about one name: its pool values and
/// its `After`s.
fn stated_for<'a>(
    view: &'a StatedForView,
    name: &str,
) -> (&'a [StatedValue], Vec<&'a StatedValue>) {
    let pool = view
        .pool
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(name))
        .map_or(&[][..], |(_, v)| v.as_slice());
    let afters = view
        .afters
        .iter()
        .filter(|(c, _)| c.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
        .collect();
    (pool, afters)
}

fn sort_rows(rows: &mut [SettingValueRow]) {
    rows.sort_by_key(|r| r.name.to_ascii_lowercase());
}

/// Every name the files and lists state a value for, in first-seen order.
fn stated_names(view: &StatedForView) -> Vec<&str> {
    let mut names: Vec<&str> = view.pool.iter().map(|(c, _)| c.as_str()).collect();
    for (cvar, _) in &view.afters {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(cvar)) {
            names.push(cvar);
        }
    }
    names
}

/// The view from the files alone: one row per name they state a value for.
pub(crate) fn rows_from_files(view: &StatedForView) -> Vec<SettingValueRow> {
    let mut rows: Vec<SettingValueRow> = stated_names(view)
        .into_iter()
        .map(|name| {
            let (pool, afters) = stated_for(view, name);
            let applies = pool.last().or(afters.last().copied());
            SettingValueRow {
                name: name.to_string(),
                value: applies.map(|v| v.value.clone()),
                protected: false,
                stated: stated_rows(pool, &afters),
                applies: applies.map(ValueSourceRow::from),
                changed_since_configs: false,
            }
        })
        .collect();
    sort_rows(&mut rows);
    rows
}

/// The view from the game: one row per cvar it has, with what the files say
/// about each, and the names the files state that the game has no cvar for.
pub(crate) fn rows_from_game(
    cvars: &[LiveCvar],
    view: Option<&StatedForView>,
) -> (Vec<SettingValueRow>, Vec<String>) {
    let empty = StatedForView {
        pool: Vec::new(),
        afters: Vec::new(),
    };
    let view = view.unwrap_or(&empty);
    let mut rows: Vec<SettingValueRow> = cvars
        .iter()
        .map(|cvar| {
            let (pool, afters) = stated_for(view, &cvar.name);
            let protected = cvar.is_protected();
            let value = (!protected).then(|| cvar.value.clone());
            let changed_since_configs = match (&value, last_config_value(pool)) {
                (Some(live), Some(config)) => !same_value(live, config),
                _ => false,
            };
            SettingValueRow {
                name: cvar.name.clone(),
                value,
                protected,
                stated: stated_rows(pool, &afters),
                applies: pool
                    .last()
                    .or(afters.last().copied())
                    .map(ValueSourceRow::from),
                changed_since_configs,
            }
        })
        .collect();
    sort_rows(&mut rows);
    let mut not_settings: Vec<String> = stated_names(view)
        .into_iter()
        .filter(|name| !cvars.iter().any(|c| c.name.eq_ignore_ascii_case(name)))
        .map(str::to_string)
        .collect();
    not_settings.sort_by_key(|n| n.to_ascii_lowercase());
    (rows, not_settings)
}

/// What asking the running games gave.
#[derive(Debug, PartialEq)]
enum Asked {
    /// No game runs.
    NoGame,
    Live(u32, Vec<LiveCvar>),
    NotLive(NotLive, Option<String>),
}

/// Whether a running game's image is the configured `hl.exe`. A game whose
/// image Windows didn't give is asked anyway: its answer is still the game's.
fn same_install(exe: Option<&str>, hl_path: &str) -> bool {
    let Some(exe) = exe else {
        return true;
    };
    let canonical = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    canonical(exe) == canonical(hl_path.trim().trim_matches('"'))
        || exe.eq_ignore_ascii_case(hl_path.trim().trim_matches('"'))
}

/// Asks each running game of the configured install, first answer wins.
fn ask_games(hl_path: &str) -> Asked {
    let games = crate::sys::process::running_games();
    if games.is_empty() {
        return Asked::NoGame;
    }
    let ours: Vec<u32> = games
        .iter()
        .filter(|g| same_install(g.exe.as_deref(), hl_path))
        .map(|g| g.pid)
        .collect();
    if ours.is_empty() {
        return Asked::NotLive(NotLive::OtherInstall, None);
    }
    let mut why = (NotLive::NotListening, None);
    for pid in ours {
        match crate::sys::game_cvars::read_cvars(pid) {
            Ok(CvarAnswer::Values(cvars)) => return Asked::Live(pid, cvars),
            Ok(CvarAnswer::NotListening) => {}
            Ok(CvarAnswer::Busy) => why = (NotLive::Busy, None),
            Err(e) => why = (NotLive::Failed, Some(e)),
        }
    }
    Asked::NotLive(why.0, why.1)
}

/// The view for `request`: live when a game of the configured install answers,
/// else from the files.
pub fn setting_values(request: &CfgReportRequest) -> SettingValues {
    let view = crate::game_config::cfg_report::stated_for_view(request);
    let asked = ask_games(&request.game_path);
    build(asked, view)
}

fn build(asked: Asked, view: Option<StatedForView>) -> SettingValues {
    let game_dir_found = view.is_some();
    match asked {
        Asked::Live(pid, cvars) => {
            let (rows, not_settings) = rows_from_game(&cvars, view.as_ref());
            SettingValues {
                live: true,
                pid: Some(pid),
                game_dir_found,
                rows,
                not_settings,
                ..SettingValues::default()
            }
        }
        other => {
            let (not_live, error) = match other {
                Asked::NotLive(why, error) => (Some(why), error),
                _ => (None, None),
            };
            SettingValues {
                not_live,
                error,
                game_dir_found,
                rows: view.as_ref().map(rows_from_files).unwrap_or_default(),
                ..SettingValues::default()
            }
        }
    }
}

#[cfg(test)]
#[path = "values_view_tests.rs"]
mod tests;
