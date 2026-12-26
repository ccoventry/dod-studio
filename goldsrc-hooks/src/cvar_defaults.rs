//! Each `ds_` setting's default, kept in the DLL as text so Studio can tell
//! whether the hook a game has registers the defaults it would show (#1980):
//! `native::sys::hook_build::holds` looks for this table in the DLL in use, a
//! picked test build included, and shows no `ds_` default without it.
//! `commands/registration_tests.rs` holds the table to what `install`
//! registers.

/// Exported so the linker keeps it. Reset to defaults reads it too
/// (`studio_panel/saved_settings.rs`, #1824).
#[unsafe(no_mangle)]
#[used]
pub static DODSTUDIO_CVAR_DEFAULTS: [u8; include_bytes!("../cvar_defaults.tsv").len()] =
    *include_bytes!("../cvar_defaults.tsv");
