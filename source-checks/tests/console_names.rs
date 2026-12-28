//! Every console name the hook registers is in the #555 old-to-new table
//! (`goldsrc-hooks/src/old_names.rs`), or listed as new since. Reads sources
//! only, so it runs in the fast `Source checks` CI job, before any compile of
//! `native` (which re-exports the same table as `game_config::console_prefix`).

// Every `allow` says why it is there (#2034).
#![warn(clippy::allow_attributes_without_reason)]

#[path = "../../goldsrc-hooks/src/old_names.rs"]
mod old_names;
use old_names::{MEANING_CHANGED, OLD_NAMES};

/// The prefix of every console name the hook registers (`goldsrc-hooks`'
/// `names.rs`; `native::game_config::console_prefix::PREFIX` is the same string).
const PREFIX: &str = "ds_";
/// The prefix before #555.
const OLD_PREFIX: &str = "dodstudio_";

/// Names the hook registers that never had a `dodstudio_` one.
const NEW_SINCE_555: &[&str] = &[
    "debug_hang_report_seconds",
    "debug_hang_test",
    "debug_log_gun_lowered",
    "debug_log_server_sounds",
    "debug_log_view_bob",
    "debug_record_frame_times",
    "debug_texture",
    "hud_chat_move_up",
    "hud_crosshair_follow_dynamic",
    "hud_crosshair_outline_color",
    "hud_crosshair_outline_size",
    "hud_crosshair_pixel_perfect",
    "hud_crosshair_scale",
    "demo_forcehltv_now",
    "demo_show_load_progress",
    "view_fix_dark_sprites",
    "hud_hide_center_text",
    "hud_hide_plugin_text",
    "hud_hints_follow_ah",
    "hud_hide_teammate_info",
    "hud_hide_weapon_list",
    "hud_ignore_pov_map_keys",
    "hud_overview_hide_speaker",
    "map_apply_lighting",
    "map_fix_dark_first_load",
    "map_fix_forcehltv_models",
    "map_fix_old_build",
    "map_relight_on_gamma",
    "map_reload_lighting",
    "map_run_cfgs",
    "map_weather",
    "map_wind",
    "player_change_name",
    "player_fix_model_flicker",
    "sound_headshot_farther",
    "sound_headshot_louder",
    "sound_headshot_pov_farther",
    "sound_headshot_pov_louder",
    "sound_mute_flag_capture",
    "sound_mute_victory_music",
    "sound_restore_gunshots",
    "spec_fix_chase_culling",
    "spec_fix_stuck_pitch",
    "spec_hide_text",
    "spec_hud_below_bar",
    "spec_show_player_info",
    "spec_skip_recorded_gun_resets",
    "spec_xray_allies_color",
    "spec_xray_axis_color",
    "spec_xray_show",
    "ui_review_info",
    "ui_review_keys",
    "view_gun_fov",
    "view_show_own_blood",
];

/// The new names have to be ones the hook registers, or a migrated
/// setting and a config warning would both point at a name that does
/// nothing. The hook is a cdylib, so its sources are read instead. And
/// every name the hook registers is in the table, so none was missed.
#[test]
fn every_new_name_is_one_the_hook_registers() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../goldsrc-hooks/src");
    let mut code = String::new();
    let mut dirs = vec![src];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let tests_file = path
                .file_stem()
                .is_some_and(|s| s.to_string_lossy().ends_with("_tests"));
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") && !tests_file {
                // The table itself is the one file allowed to spell an old
                // name, and it registers nothing.
                if path.file_name().is_some_and(|n| n == "old_names.rs") {
                    continue;
                }
                code.push_str(&shipped_code(&std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    assert!(
        code.contains(&format!("concat!(\"{PREFIX}\", $suffix)")),
        "names.rs no longer uses {PREFIX}"
    );
    for (old, new) in OLD_NAMES {
        // A `ds_` name renamed since #555 (#1819, #1847) keeps its old name
        // too, and the hook no longer registers it as a cvar. It is a
        // deprecated command that passes its arguments on to the new name,
        // or only prints it when the meaning changed (`old_name_notice.rs`,
        // #1857, #1877), registered from this table rather than through
        // `console_name!`. Nor is it listed as a name the hook still
        // registers.
        assert!(
            old.starts_with(OLD_PREFIX) || old.starts_with(PREFIX),
            "{old}"
        );
        assert_ne!(old, new);
        if let Some(old_suffix) = old.strip_prefix(PREFIX) {
            assert!(
                !NEW_SINCE_555.contains(&old_suffix),
                "{old} is renamed to {new} but still in NEW_SINCE_555"
            );
            assert!(
                !code.contains(&format!("console_name!(\"{old_suffix}\")"))
                    && !code.contains(&format!("\"{old}\"")),
                "{old} is renamed to {new} but goldsrc-hooks still spells it outside old_names.rs (a registration through console_name!, or a string literal); the old name is registered only by old_name_notice.rs"
            );
        }
        // One step reaches the newest name.
        assert!(
            !OLD_NAMES.iter().any(|(o, _)| o == new),
            "{old} -> {new}, which is renamed again: point {old} at the newest name"
        );
        let suffix = new.strip_prefix(PREFIX).unwrap();
        assert!(
            code.contains(&format!("console_name!(\"{suffix}\")")),
            "{old} -> {new}: {new} is not registered by goldsrc-hooks"
        );
    }
    // Every other suffix but the two doc examples in names.rs (comments
    // and test code are already left out of `code`).
    let mut registered: Vec<&str> = code
        .split("console_name!(\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .filter(|s| {
            !s.is_empty()
                && *s != "status"
                && *s != "killfeed"
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
        .collect();
    registered.sort_unstable();
    registered.dedup();
    for suffix in registered {
        let name = format!("{PREFIX}{suffix}");
        assert!(
            OLD_NAMES.iter().any(|(_, new)| *new == name) || NEW_SINCE_555.contains(&suffix),
            "{name} has no old name in old_names.rs; a name added since #555 goes in NEW_SINCE_555"
        );
    }
}

/// A row that is not passed on to its new name is named by its old `ds_`
/// spelling, exactly as the table has it, or the hook would pass a line on
/// that it means to stop (#1877).
#[test]
fn every_meaning_changed_name_is_a_renamed_ds_row() {
    for changed in MEANING_CHANGED {
        assert!(
            changed.starts_with(PREFIX) && OLD_NAMES.iter().any(|(old, _)| old == changed),
            "{changed} is in MEANING_CHANGED but no ds_ row of OLD_NAMES"
        );
    }
}

/// `source` without its comment lines and its test module (the
/// `#[cfg(test)] mod` that ends a file), so a name written only in a comment
/// or a test counts as neither registered nor still registered.
fn shipped_code(source: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let end = lines
        .iter()
        .enumerate()
        .position(|(i, l)| {
            l.trim() == "#[cfg(test)]"
                && lines[i + 1..]
                    .iter()
                    .map(|n| n.trim())
                    .find(|n| !n.starts_with("#["))
                    .is_some_and(|n| {
                        (n.starts_with("mod ") || n.starts_with("pub(crate) mod "))
                            && n.ends_with('{')
                    })
        })
        .unwrap_or(lines.len());
    lines[..end]
        .iter()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| format!("{l}\n"))
        .collect()
}
