//! The setting values view (#478): every setting, its value, and where the
//! value came from.
//!
//! With the game open (one Studio started, from the configured install) the
//! values are the game's own, asked over its cvars pipe
//! (`sys::game_cvars`): every cvar, defaults and whatever a bind, an `exec` or
//! the console set included. With it closed, they are what the config files
//! and Studio's lists state (`cfg_report::stated_for_view`, the same commands
//! the value warnings weigh). Either way, each row says which configs and
//! lists state a value for it, and its default in the install's build when
//! that is known (`cvar_defaults`, #1980).
//!
//! Read-only: nothing here writes a config file or sets anything in the game.
//! A password's value is never listed ([`is_secret_name`]).

use serde::{Deserialize, Serialize};

use crate::game_config::cfg_report::{
    CfgReportRequest, StatedForView, ValueSourceRow, game_mod_dir, hl_exe,
};
use crate::game_config::cfg_scan::{StatedValue, same_value};
use crate::game_config::cvar_defaults::{CvarDefaults, GameBuild, SettingDefault, is_set_by_game};
use crate::sys::game_cvars::{CvarAnswer, CvarAskError, LiveCvar};

/// One setting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingValueRow {
    pub name: String,
    /// The game's value (live), or the value in effect when a highlight
    /// records (from files). `None` for a password or protected setting.
    pub value: Option<String>,
    /// A password or protected setting ([`is_secret_name`], or flagged so
    /// by the game): no value of it is listed anywhere in the row.
    pub protected: bool,
    /// Every value the configs and Studio's lists state, in the order the
    /// engine runs them; Scheduled `After`s last. Empty when nothing does.
    pub stated: Vec<ValueSourceRow>,
    /// Where the value shown came from. Live: the stated source whose value
    /// is the game's ([`attribute`]); `None` when none is, and for a
    /// protected setting, whose value isn't known. From files: the last value
    /// stated before a highlight, the one it records at.
    pub applies: Option<ValueSourceRow>,
    /// Live only: what a capture batch sets this to (the last value stated
    /// before a highlight, when one of the batch's own commands states it),
    /// when that is not the value the game has.
    pub batch_sets: Option<ValueSourceRow>,
    /// Live only, in place of [`Self::batch_sets`] when no batch command
    /// states it: what a newly started game sets this to, when that is not
    /// [`Self::applies`]. Not counted as what a batch sets: a Seek Between
    /// Clips batch runs the configs again before each demo, but not when one
    /// has a line that shouldn't run twice (`patch::configs_again`), and a
    /// patched batch never does.
    pub start_sets: Option<ValueSourceRow>,
    /// Live only: the configs or the in-game settings state this setting, and
    /// the game has neither the value they ended on nor one of a batch's
    /// commands, so something else changed it: a bind, the console, or a file
    /// DoD Studio doesn't read. Never for a setting only a batch's commands
    /// state: before a batch it keeps its default.
    pub changed_in_game: bool,
    /// The setting's default in the install's build. `None` when it isn't
    /// known, and for a protected setting.
    pub default: Option<SettingDefault>,
    /// [`Self::value`] is not [`Self::default`]: as numbers when both are
    /// whole numbers or decimals, else as text ([`same_value`]). Never when
    /// the default isn't known, nor when [`Self::set_by_game`].
    pub differs_from_default: bool,
    /// Only the other build of the game has this setting.
    pub only_in_other_build: bool,
    /// From files only: the game replaces whatever a config sets this to
    /// ([`is_set_by_game`]), so [`Self::value`] is not what it records at.
    pub set_by_game: bool,
}

/// Whether a setting is a password by its name: one holding `password`,
/// `passwd`, `rcon` or `secret`, or with `pw`, `pwd`, `pass`, `key` or `token`
/// as one of its `_`-separated words (`_pw`, `cl_pass2`). The game flags only
/// some of them (`FCVAR_PROTECTED`), so the name decides too, and it errs
/// towards hiding. Must match `goldsrc-hooks`' `cvar_list::is_secret_name`;
/// both are tested on `test-fixtures/secret_cvar_names.txt`.
pub fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["password", "passwd", "rcon", "secret"]
        .iter()
        .any(|part| name.contains(part))
        || name.split('_').any(|word| {
            let word = word.trim_end_matches(|c: char| c.is_ascii_digit());
            ["pw", "pwd", "pass", "key", "token"].contains(&word)
        })
}

/// Why the values came from the files although a game is running.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NotLive {
    /// The running game is another install's.
    OtherInstall,
    /// No `hl.exe` is set in Configuration, so no game is asked.
    NoPath,
    /// Windows didn't say which install the running game is (it runs
    /// elevated?), so it isn't asked.
    UnknownInstall,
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
    /// The build whose defaults the rows carry; `None` when the install's
    /// `hw.dll` is one whose defaults aren't known.
    pub defaults_of: Option<GameBuild>,
    /// The hook DLL in use is one whose `ds_` defaults are known: it holds
    /// this Studio's table.
    pub studio_defaults_known: bool,
    /// Sorted by name.
    pub rows: Vec<SettingValueRow>,
    /// Live only: names the configs or lists state that the game has no
    /// setting for (commands such as `echo`, HLAE's `mirv_` commands, or a
    /// typo), sorted.
    pub not_settings: Vec<String>,
}

/// A stated value as the row lists it: without its value when the setting
/// is a secret.
fn source_row(v: &StatedValue, secret: bool) -> ValueSourceRow {
    let mut row = ValueSourceRow::from(v);
    if secret {
        row.value.clear();
    }
    row
}

fn stated_rows(pool: &[StatedValue], afters: &[&StatedValue], secret: bool) -> Vec<ValueSourceRow> {
    pool.iter()
        .chain(afters.iter().copied())
        .map(|v| source_row(v, secret))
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
            let secret = is_secret_name(name);
            SettingValueRow {
                name: name.to_string(),
                value: applies.filter(|_| !secret).map(|v| v.value.clone()),
                protected: secret,
                stated: stated_rows(pool, &afters, secret),
                applies: applies.map(|v| source_row(v, secret)),
                batch_sets: None,
                start_sets: None,
                changed_in_game: false,
                default: None,
                differs_from_default: false,
                only_in_other_build: false,
                set_by_game: is_set_by_game(name),
            }
        })
        .collect();
    sort_rows(&mut rows);
    rows
}

/// Where a live value came from ([`attribute`]).
struct Attribution<'a> {
    /// The likeliest stated source whose value is the game's.
    now: Option<&'a StatedValue>,
    /// The last value stated before a highlight, when that is not the game's
    /// value: a batch's, or a newly started game's (`ValueSource::runs_at_start`).
    next: Option<&'a StatedValue>,
    /// Start-up sets it, and nothing that can have set the game's value does.
    changed: bool,
}

/// Attributes the game's `live` value (`None` for a secret) to the sources
/// that state the setting: `pool` (run order up to a highlight) then
/// `afters`. With several at the game's value, the one start-up ended on
/// comes first (this game has certainly run it, and a batch may not have
/// run), then the last batch command. Never a start-up line a later one
/// replaced: this game ran the later one too, so something else set it back.
fn attribute<'a>(
    live: Option<&str>,
    pool: &'a [StatedValue],
    afters: &[&'a StatedValue],
) -> Attribution<'a> {
    let Some(live) = live else {
        return Attribution {
            now: None,
            next: pool.last(),
            changed: false,
        };
    };
    let at_live = |v: &&StatedValue| same_value(&v.value, live);
    let start_ended_on = pool.iter().rfind(|v| v.source.runs_at_start());
    let now = start_ended_on.filter(at_live).or_else(|| {
        pool.iter()
            .chain(afters.iter().copied())
            .filter(|v| !v.source.runs_at_start())
            .rfind(at_live)
    });
    Attribution {
        now,
        next: pool.last().filter(|next| !at_live(next)),
        changed: start_ended_on.is_some() && now.is_none(),
    }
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
            let protected = cvar.is_protected() || is_secret_name(&cvar.name);
            let value = (!protected).then(|| cvar.value.clone());
            let attribution = attribute(value.as_deref(), pool, &afters);
            let next_if = |at_start: bool| {
                attribution
                    .next
                    .filter(|v| v.source.runs_at_start() == at_start)
                    .map(|v| source_row(v, protected))
            };
            SettingValueRow {
                name: cvar.name.clone(),
                value,
                protected,
                stated: stated_rows(pool, &afters, protected),
                applies: attribution.now.map(|v| source_row(v, protected)),
                batch_sets: next_if(false),
                start_sets: next_if(true),
                changed_in_game: attribution.changed,
                default: None,
                differs_from_default: false,
                only_in_other_build: false,
                set_by_game: false,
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

/// Gives each row its default and whether its value differs from it.
fn add_defaults(rows: &mut [SettingValueRow], defaults: &CvarDefaults) {
    for row in rows.iter_mut().filter(|row| !row.protected) {
        row.default = defaults.get(&row.name).cloned();
        row.only_in_other_build = defaults.is_only_in_other_build(&row.name);
        row.differs_from_default = match (&row.value, &row.default) {
            (Some(value), Some(default)) => !row.set_by_game && !same_value(value, &default.value),
            _ => false,
        };
    }
}

/// What asking the running games gave.
#[derive(Debug, PartialEq)]
enum Asked {
    /// No game runs.
    NoGame,
    Live(u32, Vec<LiveCvar>),
    NotLive(NotLive, Option<String>),
}

/// Whether a running game's image is the configured `hl.exe`.
fn same_install(exe: &str, hl_path: &str) -> bool {
    let wanted = hl_path.trim().trim_matches('"');
    let canonical = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    canonical(exe) == canonical(wanted) || exe.eq_ignore_ascii_case(wanted)
}

/// Which running games to ask: those whose image is the configured `hl.exe`.
/// `Err` says why none is asked although games run: no path set, a game
/// whose image Windows withholds (it may be another install's), or only
/// other installs' games.
fn games_to_ask(
    games: &[crate::patch::launch_settings::RunningGame],
    hl_path: &str,
) -> Result<Vec<u32>, NotLive> {
    if hl_path.trim().trim_matches('"').is_empty() {
        return Err(NotLive::NoPath);
    }
    let ours: Vec<u32> = games
        .iter()
        .filter(|g| {
            g.exe
                .as_deref()
                .is_some_and(|exe| same_install(exe, hl_path))
        })
        .map(|g| g.pid)
        .collect();
    if !ours.is_empty() {
        Ok(ours)
    } else if games.iter().any(|g| g.exe.is_none()) {
        Err(NotLive::UnknownInstall)
    } else {
        Err(NotLive::OtherInstall)
    }
}

/// Asks each of `games` that is the configured install's with `read`
/// (`game_cvars::read_cvars`), first answer wins.
fn ask_games(
    games: &[crate::patch::launch_settings::RunningGame],
    hl_path: &str,
    mut read: impl FnMut(u32) -> Result<CvarAnswer, CvarAskError>,
) -> Asked {
    if games.is_empty() {
        return Asked::NoGame;
    }
    let ours = match games_to_ask(games, hl_path) {
        Ok(ours) => ours,
        Err(why) => return Asked::NotLive(why, None),
    };
    let mut why = (NotLive::NotListening, None);
    for pid in ours {
        match read(pid) {
            Ok(CvarAnswer::Values(cvars)) => return Asked::Live(pid, cvars),
            Ok(CvarAnswer::NotListening) => {}
            Ok(CvarAnswer::Busy) => why = (NotLive::Busy, None),
            Err(e) => why = (NotLive::Failed, Some(e.to_string())),
        }
    }
    Asked::NotLive(why.0, why.1)
}

/// The most of the in-game window's saved settings file read.
const MAX_STUDIO_SETTINGS_BYTES: u64 = 64 * 1024;

/// The in-game DoD Studio window's saved settings (`name value` per line,
/// with its line number), from `settings.cfg` in the folder the hook picks
/// (`studio_panel::res_dir`, in a game started with `-addons` as Studio's
/// are): `<mod>/dodstudio_ui` while only `<mod>` has one, else
/// `<mod>_addon/dodstudio_ui`. Read-only; empty when there is none.
pub(crate) fn studio_settings(mod_dir: &std::path::Path) -> Vec<(String, String, usize)> {
    const UI_DIR: &str = "dodstudio_ui";
    let Some(name) = mod_dir.file_name() else {
        return Vec::new();
    };
    let in_addon = mod_dir
        .with_file_name(format!("{}_addon", name.to_string_lossy()))
        .join(UI_DIR);
    let in_mod = mod_dir.join(UI_DIR);
    let ui_dir = if in_mod.is_dir() && !in_addon.is_dir() {
        in_mod
    } else {
        in_addon
    };
    let path = ui_dir.join("settings.cfg");
    if std::fs::metadata(&path).map_or(true, |m| m.len() > MAX_STUDIO_SETTINGS_BYTES) {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    text.lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let (name, value) = crate::game_config::cfg_scan::assigned_cvar(line)?;
            Some((name, value, index + 1))
        })
        .collect()
}

/// The view for `request`: live when a game of the configured install answers,
/// else from the files. Either way the defaults are the configured install's:
/// no other install's game is asked. `hook_dll` is the hook a launch would
/// use: a closed game's `ds_` defaults are its, an open one's those of the hook
/// it has loaded.
pub fn setting_values(
    request: &CfgReportRequest,
    hook_dll: Option<&std::path::Path>,
) -> SettingValues {
    let view = crate::game_config::cfg_report::stated_for_view(request);
    let asked = ask_games(
        &crate::sys::process::running_games(),
        &request.game_path,
        crate::sys::game_cvars::read_cvars,
    );
    let mut values = build(asked, view);
    let hook = hook_bytes(
        values.pid,
        hook_dll,
        |pid| {
            crate::sys::hook_build::loaded_hook_bytes(pid, crate::patch::batch_reuse::HOOK_DLL_NAME)
        },
        |dll| std::fs::read(dll).ok(),
    );
    let defaults = CvarDefaults::for_install(
        hl_exe(&request.game_path),
        game_mod_dir(&request.game_path).as_deref(),
        hook.as_deref(),
    );
    add_defaults(&mut values.rows, &defaults);
    values.defaults_of = defaults.build;
    values.studio_defaults_known = defaults.studio_known;
    values
}

/// The bytes of the hook DLL whose `ds_` defaults count: the one the game
/// `pid` that answered has loaded, never the file, which can be another build
/// by now; with no such game, the file a launch would use. `None` when it
/// can't be read.
fn hook_bytes(
    pid: Option<u32>,
    hook_dll: Option<&std::path::Path>,
    read_loaded: impl FnOnce(u32) -> Option<Vec<u8>>,
    read_file: impl FnOnce(&std::path::Path) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    match pid {
        Some(pid) => read_loaded(pid),
        None => hook_dll.and_then(read_file),
    }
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
