//! Each setting's default, for the setting values view (#1980): the value it
//! has in a game started with no config files.
//!
//! The engine's and Day of Defeat's come from two checked-in tables, read out
//! of the DLLs by `goldsrc-hooks/tools/cvar_defaults.py`, which also holds
//! them to such a game on both builds. They are tables rather than a read of
//! the install's DLLs because a default that differs between the builds is
//! shown with both values, and the other build is rarely installed; and
//! because a few defaults are the engine's own doing at start-up, which its
//! file doesn't hold. A table is used only for the exact DLL it was read from
//! (its PE identity), so any other build's defaults are not known rather than
//! guessed. DoD Studio's own (`ds_`) are the hook's, whatever the game's
//! build: that table is in the hook DLL too, so it is used only when the hook
//! in use holds the same one. `goldsrc-hooks`' registration tests hold it to
//! what the hook registers.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::game_config::cfg_scan::same_value;
use crate::sys::engine_build::Identity;

const ENGINE: &str = include_str!("cvar_defaults/engine.tsv");
const CLIENT: &str = include_str!("cvar_defaults/client.tsv");
pub(crate) const DOD_STUDIO: &str = include_str!("../../../goldsrc-hooks/cvar_defaults.tsv");

/// The `client.dll` [`CLIENT`] was read from, the same file in both installs.
const CLIENT_DLL: Identity = Identity {
    time_date_stamp: 0x5f28_ce96,
    size_of_image: 0x001b_4000,
};

/// The reverb settings the engine loads from its own table for the room the
/// player is in, over whatever set them: at start-up after the configs, and
/// with every change of room. A config's value for one never lasts (seen in
/// both builds).
const SET_BY_GAME: [&str; 9] = [
    "room_delay",
    "room_dlylp",
    "room_feedback",
    "room_left",
    "room_lp",
    "room_mod",
    "room_refl",
    "room_rvblp",
    "room_size",
];

/// Whether the game replaces whatever a config sets the setting `name` (any
/// case) to.
pub fn is_set_by_game(name: &str) -> bool {
    SET_BY_GAME.iter().any(|set| set.eq_ignore_ascii_case(name))
}

/// A build of the game whose defaults are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GameBuild {
    PreAnniversary,
    Anniversary,
}

impl GameBuild {
    /// The build whose `hw.dll` is `hw_dll`; `None` for any other, the 2017
    /// pre-Anniversary build included: its defaults were never read.
    fn of(hw_dll: Identity) -> Option<Self> {
        [GameBuild::PreAnniversary, GameBuild::Anniversary]
            .into_iter()
            .find(|build| build.hw_dll() == hw_dll)
    }

    /// The `hw.dll` this build's column of [`ENGINE`] was read from.
    fn hw_dll(self) -> Identity {
        match self {
            GameBuild::PreAnniversary => Identity {
                time_date_stamp: 0x5f3d_8dcc,
                size_of_image: 0x0125_9000,
            },
            GameBuild::Anniversary => Identity {
                time_date_stamp: 0x6704_93da,
                size_of_image: 0x014a_a000,
            },
        }
    }
}

/// One setting's default in the game it is shown for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingDefault {
    pub value: String,
    /// The other build's default, when that is a different value.
    pub other_build: Option<String>,
}

/// The defaults known for one install.
pub struct CvarDefaults {
    /// The install's build; `None` when its `hw.dll` is neither the tables
    /// were read from, and then no engine setting has a default here.
    pub build: Option<GameBuild>,
    /// The hook holds [`DOD_STUDIO`], so the `ds_` settings have defaults
    /// here.
    pub studio_known: bool,
    by_name: HashMap<&'static str, SettingDefault>,
    /// The engine settings only the other build has.
    not_in_build: HashSet<&'static str>,
}

impl CvarDefaults {
    /// The defaults for the install holding `hl_exe`, whose game folder is
    /// `mod_dir`, with the hook DLL whose bytes (its file, or its image in the
    /// game) are `hook`. Reads the two game DLLs' headers; one that can't be
    /// read is a build that isn't known.
    pub fn for_install(hl_exe: &Path, mod_dir: Option<&Path>, hook: Option<&[u8]>) -> Self {
        let identity = |dll: &Path| crate::sys::pe::image_identity(dll).ok().map(Identity::from);
        Self::for_dlls(
            identity(&hl_exe.with_file_name("hw.dll")),
            mod_dir.and_then(|dir| identity(&dir.join("cl_dlls").join("client.dll"))),
            hook.is_some_and(|dll| crate::sys::hook_build::holds(dll, DOD_STUDIO.as_bytes())),
        )
    }

    /// [`Self::for_install`] by the game DLLs' identities and whether the
    /// hook holds [`DOD_STUDIO`].
    pub(crate) fn for_dlls(
        hw_dll: Option<Identity>,
        client_dll: Option<Identity>,
        hook_matches: bool,
    ) -> Self {
        let build = hw_dll.and_then(GameBuild::of);
        let mut by_name = HashMap::new();
        let mut not_in_build = HashSet::new();
        if let Some(build) = build {
            by_name.extend(engine_defaults(build));
            not_in_build.extend(engine_settings_missing_from(build));
        }
        if client_dll == Some(CLIENT_DLL) {
            by_name.extend(one_column(CLIENT));
        }
        if hook_matches {
            by_name.extend(one_column(DOD_STUDIO));
        }
        Self {
            build,
            studio_known: hook_matches,
            by_name,
            not_in_build,
        }
    }

    /// Whether the setting `name` (any case) is one only the other build has.
    pub fn is_only_in_other_build(&self, name: &str) -> bool {
        self.not_in_build
            .contains(name.to_ascii_lowercase().as_str())
    }

    /// The default of the setting `name` (any case), when it is known.
    pub fn get(&self, name: &str) -> Option<&SettingDefault> {
        self.by_name.get(name.to_ascii_lowercase().as_str())
    }
}

/// A table's rows, split into fields, without its comment lines.
fn rows(table: &'static str) -> impl Iterator<Item = std::str::Split<'static, char>> {
    table
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t'))
}

/// [`ENGINE`]'s mark for a setting the build doesn't have.
const NOT_IN_BUILD: &str = "-";
/// [`ENGINE`]'s mark for a setting whose default in the build isn't fixed.
#[cfg(test)]
const NOT_FIXED: &str = "?";

/// The default a field holds: the text after its `=`; `None` for a mark.
fn known(field: &'static str) -> Option<&'static str> {
    field.strip_prefix('=')
}

fn engine_defaults(build: GameBuild) -> impl Iterator<Item = (&'static str, SettingDefault)> {
    rows(ENGINE).filter_map(move |mut fields| {
        let (name, pre, post) = (fields.next()?, fields.next()?, fields.next()?);
        let (this, other) = match build {
            GameBuild::PreAnniversary => (pre, post),
            GameBuild::Anniversary => (post, pre),
        };
        let value = known(this)?;
        let other_build = known(other)
            .filter(|other| !same_value(other, value))
            .map(str::to_string);
        Some((
            name,
            SettingDefault {
                value: value.to_string(),
                other_build,
            },
        ))
    })
}

fn engine_settings_missing_from(build: GameBuild) -> impl Iterator<Item = &'static str> {
    rows(ENGINE).filter_map(move |mut fields| {
        let (name, pre, post) = (fields.next()?, fields.next()?, fields.next()?);
        let this = match build {
            GameBuild::PreAnniversary => pre,
            GameBuild::Anniversary => post,
        };
        (this == NOT_IN_BUILD).then_some(name)
    })
}

/// The defaults of a table that is the same for both builds.
fn one_column(table: &'static str) -> impl Iterator<Item = (&'static str, SettingDefault)> {
    rows(table).filter_map(|mut fields| {
        let name = fields.next()?;
        let value = known(fields.next()?)?.to_string();
        Some((
            name,
            SettingDefault {
                value,
                other_build: None,
            },
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::engine_build::EngineDll;

    fn defaults(build: GameBuild) -> CvarDefaults {
        CvarDefaults::for_dlls(Some(build.hw_dll()), Some(CLIENT_DLL), true)
    }

    fn value<'a>(defaults: &'a CvarDefaults, name: &str) -> Option<&'a str> {
        defaults.get(name).map(|d| d.value.as_str())
    }

    #[test]
    fn a_default_is_the_open_builds_and_names_the_others_when_it_differs() {
        for (build, value, other) in [
            (GameBuild::PreAnniversary, "2.5", "2.2"),
            (GameBuild::Anniversary, "2.2", "2.5"),
        ] {
            let gamma = defaults(build).get("gamma").cloned();
            assert_eq!(
                gamma,
                Some(SettingDefault {
                    value: value.to_string(),
                    other_build: Some(other.to_string()),
                })
            );
        }
        let decals = defaults(GameBuild::Anniversary).get("r_decals").cloned();
        assert_eq!(decals.and_then(|d| d.other_build), None);
    }

    #[test]
    fn a_setting_only_one_build_has_has_a_default_only_there() {
        let pre = defaults(GameBuild::PreAnniversary);
        let post = defaults(GameBuild::Anniversary);
        assert_eq!(value(&pre, "gl_use_shaders"), None);
        assert_eq!(value(&post, "gl_use_shaders"), Some("1"));
        assert_eq!(post.get("gl_use_shaders").unwrap().other_build, None);
        assert!(pre.is_only_in_other_build("GL_use_shaders"));
        assert!(!post.is_only_in_other_build("gl_use_shaders"));
    }

    #[test]
    fn what_the_game_takes_from_steam_has_no_default() {
        for build in [GameBuild::PreAnniversary, GameBuild::Anniversary] {
            assert_eq!(value(&defaults(build), "rate"), None);
        }
        let post = defaults(GameBuild::Anniversary);
        assert_eq!(value(&post, "name"), None);
        // The build does have it.
        assert!(!post.is_only_in_other_build("name"));
    }

    #[test]
    fn client_and_studio_settings_are_found_in_any_case() {
        let pre = defaults(GameBuild::PreAnniversary);
        assert_eq!(value(&pre, "CL_Bob"), Some("0.005"));
        assert_eq!(value(&pre, "sensitivity"), Some("3"));
        assert_eq!(value(&pre, "ds_spec_match_pov"), Some("0"));
        // An empty default is one, not a missing one.
        assert_eq!(value(&pre, "sv_contact"), Some(""));
    }

    #[test]
    fn an_unknown_dll_gives_no_defaults_of_its_own() {
        let other = Identity {
            time_date_stamp: 1,
            size_of_image: 2,
        };
        let no_engine = CvarDefaults::for_dlls(Some(other), Some(CLIENT_DLL), true);
        assert_eq!(no_engine.build, None);
        assert_eq!(value(&no_engine, "gamma"), None);
        assert_eq!(value(&no_engine, "sensitivity"), Some("3"));
        let hw_dll = GameBuild::PreAnniversary.hw_dll();
        for client_dll in [Some(other), None] {
            let no_client = CvarDefaults::for_dlls(Some(hw_dll), client_dll, true);
            assert_eq!(value(&no_client, "gamma"), Some("2.5"));
            assert_eq!(value(&no_client, "sensitivity"), None);
        }
    }

    /// A hook DLL of another build, picked in Configuration, can register
    /// other defaults than this Studio's.
    #[test]
    fn a_hook_without_this_table_gives_no_studio_defaults() {
        let known = |hook: Option<&[u8]>| {
            let nowhere = Path::new("Z:/no/such/hl.exe");
            let defaults = CvarDefaults::for_install(nowhere, None, hook);
            assert_eq!(
                defaults.studio_known,
                defaults.get("ds_spec_match_pov").is_some()
            );
            value(&defaults, "ds_spec_match_pov").map(str::to_string)
        };
        let this = [b"MZ code".as_slice(), DOD_STUDIO.as_bytes(), b"\0more"].concat();
        assert_eq!(known(Some(&this)).as_deref(), Some("0"));
        let changed = DOD_STUDIO.replace("ds_spec_match_pov\t=0", "ds_spec_match_pov\t=1");
        assert_ne!(changed, DOD_STUDIO);
        for other in [Some(changed.as_bytes()), Some(b"MZ old hook"), None] {
            assert_eq!(known(other), None);
        }
    }

    /// Without the table in the DLL every `ds_` default would say "Not
    /// known", with no error anywhere. No test sees the built DLL, so the
    /// whole source that puts it there is held.
    #[test]
    fn the_hook_source_bakes_the_table_into_the_dll() {
        let code: Vec<&str> = include_str!("../../../goldsrc-hooks/src/cvar_defaults.rs")
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with("//"))
            .collect();
        assert_eq!(
            code,
            [
                "#[unsafe(no_mangle)]",
                "#[used]",
                "pub static DODSTUDIO_CVAR_DEFAULTS: [u8; include_bytes!(\"../cvar_defaults.tsv\").len()] =",
                "    *include_bytes!(\"../cvar_defaults.tsv\");",
            ]
        );
        let lib: Vec<&str> = include_str!("../../../goldsrc-hooks/src/lib.rs")
            .lines()
            .collect();
        let declared = lib
            .iter()
            .position(|line| *line == "mod cvar_defaults;")
            .expect("goldsrc-hooks/src/lib.rs declares cvar_defaults");
        assert!(
            lib[declared - 1].starts_with("mod "),
            "cvar_defaults is declared under `{}`",
            lib[declared - 1]
        );
    }

    #[test]
    fn the_settings_the_game_sets_itself_are_in_the_engines_table() {
        for name in SET_BY_GAME {
            assert!(defaults(GameBuild::PreAnniversary).get(name).is_some());
            assert!(defaults(GameBuild::Anniversary).get(name).is_some());
            assert!(is_set_by_game(&name.to_ascii_uppercase()));
        }
        // A config's value for these two lasts, start-up or not.
        assert!(!is_set_by_game("gl_overbright") && !is_set_by_game("sv_lan"));
    }

    #[test]
    fn the_builds_are_ones_the_hook_accepts() {
        for build in [GameBuild::PreAnniversary, GameBuild::Anniversary] {
            assert!(EngineDll::Hw.accepts(Some(build.hw_dll())));
        }
    }

    /// A row with a missing field or marker would silently have no default.
    #[test]
    fn every_table_row_is_complete_and_listed_once() {
        let mut names = std::collections::HashSet::new();
        for (table, columns) in [(ENGINE, 2), (CLIENT, 1), (DOD_STUDIO, 1)] {
            for fields in rows(table) {
                let fields: Vec<&str> = fields.collect();
                assert_eq!(fields.len(), 1 + columns, "{fields:?}");
                assert!(names.insert(fields[0]), "{} is listed twice", fields[0]);
                assert_eq!(fields[0], fields[0].to_ascii_lowercase());
                let marks = [NOT_IN_BUILD, NOT_FIXED];
                assert!(
                    fields[1..]
                        .iter()
                        .all(|f| marks.contains(f) || f.starts_with('=')),
                    "{fields:?}"
                );
                assert!(fields[1..].iter().any(|f| *f != NOT_IN_BUILD), "{fields:?}");
            }
        }
        assert!(names.len() > 500, "{} settings", names.len());
    }
}
