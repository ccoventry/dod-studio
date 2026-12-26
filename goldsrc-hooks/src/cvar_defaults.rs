//! Each `ds_` setting's default, kept in the DLL as text so Studio can tell
//! whether the hook a game has registers the defaults it would show (#1980):
//! `native::sys::hook_build::holds` looks for this table in the DLL in use, a
//! picked test build included, and shows no `ds_` default without it.
//! `commands/registration_tests.rs` holds the table to what `install`
//! registers.

/// Exported so the linker keeps it: nothing in the DLL reads it.
#[unsafe(no_mangle)]
#[used]
pub static DODSTUDIO_CVAR_DEFAULTS: [u8; include_bytes!("../cvar_defaults.tsv").len()] =
    *include_bytes!("../cvar_defaults.tsv");

/// The default `install` registers the `ds_` setting `name` (any case) at,
/// from the table above, or `None` for one it leaves out (`ds_hd_enabled`)
/// and for the game's own cvars. Reset to defaults puts a setting back to
/// this, whatever a console, Studio's Initial Commands or a `.cfg` had set it
/// to before the Settings tab or Use recommended saved it (#1824).
pub fn default_of(name: &str) -> Option<&'static str> {
    let table: &'static [u8] = &DODSTUDIO_CVAR_DEFAULTS;
    std::str::from_utf8(table)
        .ok()?
        .lines()
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| {
            let (setting, default) = line.split_once('\t')?;
            setting
                .eq_ignore_ascii_case(name)
                .then(|| default.strip_prefix('='))
                .flatten()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_default_is_read_from_the_table() {
        assert_eq!(
            default_of(crate::names::console_name!("hud_show_scope")),
            Some("0")
        );
        assert_eq!(default_of("DS_HUD_SHOW_SCOPE"), Some("0"));
        assert_eq!(default_of(crate::lightmap_gamma::NAME), Some("1"));
        assert_eq!(default_of(crate::fast_load::NAME), Some("1"));
        assert_eq!(default_of(crate::texture_hires::HD_NAME), None);
        assert_eq!(default_of("r_drawviewmodel"), None);
    }
}
