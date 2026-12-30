use super::layout::{COPY_HELP, COPY_SAVED_HELP, NOTE_HELP, RESET_HELP, SAVED_HELP, settings_res};
use super::*;

const SETTINGS_RES: &str = include_str!("../ui/Settings.res");
const COMMANDS_TXT: &str = include_str!("../ui/Commands.txt");

#[test]
fn the_pixel_perfect_help_fits_the_help_line() {
    // The help line is the window's 560 px less its margins, about 536
    // px; measured on PRE, its font averages 5.8 px a character, so 92
    // characters fit, the cvar's name and ": " included (#1740: the
    // gl_spriteblend note must not be cut off).
    let row = AREAS
        .iter()
        .flat_map(|area| area.rows)
        .find(|row| row.cvar == console_name!("hud_crosshair_pixel_perfect"))
        .unwrap();
    let line = format!("{}: {}", row.cvar, row.help);
    assert!(
        line.chars().count() <= 92,
        "{} characters: {line}",
        line.chars().count()
    );
    assert!(row.help.contains("gl_spriteblend does nothing"), "{line}");
}

/// The same 92 characters hold for what the help line says over the controls
/// that aren't settings.
#[test]
fn the_other_controls_help_fits_the_help_line() {
    for help in [
        NOTE_HELP,
        COPY_HELP,
        SAVED_HELP,
        COPY_SAVED_HELP,
        RESET_HELP,
    ] {
        assert!(
            help.chars().count() <= 92,
            "{} characters: {help}",
            help.chars().count()
        );
    }
}

/// The same for the Problems tab and its setting (#1602).
#[test]
fn the_problems_help_fits_the_help_line() {
    let setting = row(console_name!("ui_show_problems")).unwrap();
    let mut lines = vec![format!("{}: {}", setting.cvar, setting.help)];
    lines.extend(
        include_str!("../ui/Problems.res")
            .lines()
            .filter_map(|l| l.trim().strip_prefix("\"helptext\""))
            .map(|l| l.trim().trim_matches('"').to_string()),
    );
    assert_eq!(lines.len(), 4);
    for line in lines {
        assert!(line.chars().count() <= 92, "{line}");
    }
}

/// The game writes `hud_draw` to `config.cfg` itself, so the note's "nothing
/// is saved" needs the exception where the player meets it.
#[test]
fn the_hud_box_says_that_the_game_keeps_it() {
    let row = row("hud_draw").unwrap();
    assert!(row.help.contains("config.cfg"), "{}", row.help);
    assert!(row.cvar.len() + 2 + row.help.chars().count() <= 92);
}

/// `ui/Settings.res` is [`settings_res`]'s output. Run with
/// `DS_WRITE_SETTINGS_RES=1` to write it after changing [`AREAS`].
#[test]
fn the_settings_layout_is_generated_from_the_list() {
    let want = settings_res();
    if std::env::var_os("DS_WRITE_SETTINGS_RES").is_some() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/ui/Settings.res");
        std::fs::write(path, &want).expect("write ui/Settings.res");
        return;
    }
    assert!(
        SETTINGS_RES.replace('\r', "") == want,
        "ui/Settings.res is out of date: run `DS_WRITE_SETTINGS_RES=1 cargo test -p goldsrc-hooks settings_tab`"
    );
}

/// The settings `ui/Commands.txt` lists: a name and one value.
fn listed_settings() -> Vec<&'static str> {
    COMMANDS_TXT
        .lines()
        .filter_map(|l| l.strip_prefix("  "))
        .filter(|l| !l.starts_with(' '))
        .filter_map(|l| {
            let (name, args) = l.split_once(' ')?;
            let value = matches!(args, "0/1" | "<ms>" | "<name>" | "0/1/<ms>")
                || args
                    .strip_prefix("0-")
                    .is_some_and(|n| n.parse::<u8>().is_ok());
            (name.starts_with(console_name!("")) && value).then_some(name)
        })
        .collect()
}

/// Every change the hook makes to a demo's picture or sound, each with its
/// own switch, registered at `0` (#1822, docs/hook_setting_rules.md "Stock look by
/// default"), except the fault fixes ([`FAULT_FIXES`], `lightmap_gamma`
/// #1933 and `spectator_stuck_pitch` #1958): each with
/// its `NAME` as `commands/install.rs` spells it and the setting static it
/// hands the cvar to.
const OPT_IN_FIXES: [(&str, &str, &str); 4] = [
    (
        crate::missing_shots::NAME,
        "missing_shots::NAME",
        "missing_shots::SETTING",
    ),
    (
        crate::spectator_hud::NAME,
        "crate::spectator_hud::NAME",
        "crate::spectator_hud::SETTING",
    ),
    (
        crate::pov_map_keys::NAME,
        "crate::pov_map_keys::NAME",
        "crate::pov_map_keys::SETTING",
    ),
    (
        crate::weapon_list::NAME,
        "crate::weapon_list::NAME",
        "crate::weapon_list::SETTING",
    ),
];

/// The fixes for faults nobody would choose: on by default, each keeping
/// its switch (#2042), in the same form as
/// [`OPT_IN_FIXES`]. The recorded gun resets' cvar is read only while
/// `ds_spec_match_pov` drives the view, so match POV switches that one.
const FAULT_FIXES: [(&str, &str, &str); 7] = [
    (
        crate::anim_fix::RECORDED_RESETS_NAME,
        "crate::anim_fix::RECORDED_RESETS_NAME",
        "crate::anim_fix::SKIP_RECORDED_RESETS",
    ),
    (
        crate::strafe_twitch::NAME,
        "crate::strafe_twitch::NAME",
        "crate::strafe_twitch::FIX_MODEL_FLICKER",
    ),
    (
        crate::map_old_build::NAME,
        "crate::map_old_build::NAME",
        "crate::map_old_build::SETTING",
    ),
    (
        crate::sprite_blend::NAME,
        "crate::sprite_blend::NAME",
        "crate::sprite_blend::SETTING",
    ),
    (
        crate::lightmap_rebuild::NAME,
        "crate::lightmap_rebuild::NAME",
        "crate::lightmap_rebuild::SETTING",
    ),
    (
        crate::spectator_chase_pvs::NAME,
        "crate::spectator_chase_pvs::NAME",
        "crate::spectator_chase_pvs::SETTING",
    ),
    (
        crate::env_models::NAME,
        "crate::env_models::NAME",
        "crate::env_models::SETTING",
    ),
];

/// The list above is typed by hand; this holds it to what `install`
/// registers, so none of them can drift back to on (#1822).
#[test]
fn the_opt_in_fixes_register_at_0() {
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    for (name, spelled, _) in OPT_IN_FIXES {
        assert!(
            registration(&source, spelled, "0").is_some(),
            "install.rs does not register {name} at 0: every change to a demo's picture or sound is opt-in (#1822)"
        );
    }
}

/// #2042's fault fixes register at `1`, so a fresh install has them on; a `0`
/// in a config turns one off.
#[test]
fn the_fault_fixes_register_at_1() {
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    for (name, spelled, _) in FAULT_FIXES {
        assert!(
            registration(&source, spelled, "1").is_some(),
            "install.rs does not register {name} at 1: a fault fix is on by default (#2042)"
        );
        assert!(
            !OPT_IN_FIXES.iter().any(|(n, _, _)| *n == name),
            "{name} is listed as both"
        );
    }
}

/// The dark first demo is a fault, not a look: the fix builds the first
/// map's lightmaps from the gamma the player's own config sets, as every
/// later map is built, so it is on without being set (#1933). It stays a
/// setting, and a `0` still turns it off.
#[test]
fn the_dark_first_demo_fix_is_on_by_default() {
    assert!(
        !OPT_IN_FIXES
            .iter()
            .any(|(n, _, _)| *n == crate::lightmap_gamma::NAME)
    );
    assert!(crate::lightmap_gamma::SETTING.on());
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(
        source.contains(
            "ifletSome(cvar)=register(crate::lightmap_gamma::NAME,\"1\"){\
             crate::lightmap_gamma::SETTING.set_cvar(cvar);"
        ),
        "install.rs registers the dark-first-demo fix at 1 and hands the cvar to its setting"
    );
}

/// An HLTV view stuck level is a fault, not a look: the fix leaves the
/// view a session that played no POV demo has, so it is on until the
/// player turns it off (#1958).
#[test]
fn the_stuck_pitch_fix_is_on_by_default() {
    assert!(
        !OPT_IN_FIXES
            .iter()
            .any(|(n, _, _)| *n == crate::spectator_stuck_pitch::NAME)
    );
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(
        source.contains(
            "ifletSome(cvar)=register(crate::spectator_stuck_pitch::NAME,\"1\"){\
             crate::spectator_stuck_pitch::SETTING.set_cvar(cvar);"
        ),
        "install.rs registers the stuck-pitch fix at 1 and hands the cvar to its setting"
    );
}

/// How install.rs registers a fix at `value`, whitespace removed, or `None`
/// when it doesn't.
fn registration(source: &str, spelled: &str, value: &str) -> Option<String> {
    let call = format!("register({spelled},\"{value}\")");
    source.contains(&call).then_some(call)
}

/// A cvar registered but never handed to its setting leaves the setting
/// on its default whatever the player types (#1755's review: nothing
/// caught it for `ds_spec_skip_recorded_gun_resets`).
#[test]
fn every_opt_in_fix_gets_its_cvar() {
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let opt_in = OPT_IN_FIXES.iter().map(|fix| (fix, "0"));
    for (&(name, spelled, setting), value) in opt_in.chain(FAULT_FIXES.iter().map(|fix| (fix, "1")))
    {
        let call = format!(
            "={}{{",
            registration(&source, spelled, value)
                .unwrap_or_else(|| panic!("install.rs registers {name}"))
        );
        let at = source
            .find(&call)
            .unwrap_or_else(|| panic!("install.rs registers {name} in `if let`"));
        let pointer = source[..at]
            .rsplit("ifletSome(")
            .next()
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or_else(|| panic!("{name}'s cvar pointer"));
        assert!(
            source[at + call.len()..].starts_with(&format!("{setting}.set_cvar({pointer});")),
            "install.rs does not hand {name}'s cvar to {setting}"
        );
    }
}

/// The in-game Commands tab said the hint hiding was "on by default"
/// after #1770 made it `0`, and four fixes said so until #1822 made them
/// `0`: none of the opt-in fixes may say it.
#[test]
fn commands_txt_never_says_an_opt_in_fix_is_on_by_default() {
    let mut name = "";
    for line in COMMANDS_TXT.lines() {
        if let Some(entry) = line.strip_prefix("  ").filter(|l| !l.starts_with(' ')) {
            name = entry.split(' ').next().unwrap_or_default();
        } else if line.contains("(on by default)") {
            assert!(
                !OPT_IN_FIXES.iter().any(|&(fix, _, _)| fix == name),
                "Commands.txt says {name} is on by default: it is off (#1822)"
            );
        }
    }
}

/// A setting a PR adds to `Commands.txt` needs a row here (or a reason
/// in [`LEFT_OUT`]), so the tab never falls behind again.
#[test]
fn every_listed_setting_is_on_the_tab_or_left_out_on_purpose() {
    let listed = listed_settings();
    assert!(listed.len() > 30, "{listed:?}");
    for name in &listed {
        let left_out = LEFT_OUT.iter().any(|l| name.starts_with(l));
        assert!(
            left_out || row(name).is_some(),
            "{name} is in Commands.txt but not on the Settings tab: add a row to settings_tab::AREAS"
        );
    }
    for row in rows().filter(|r| r.cvar.starts_with(console_name!(""))) {
        assert!(
            listed.contains(&row.cvar),
            "{} is on the Settings tab but not a setting in Commands.txt",
            row.cvar
        );
    }
    assert!(row(console_name!("spec_lock")).is_none());
    assert!(row(console_name!("hud_hide_mg_hint")).is_some());
}

/// Each row's area is the word after the prefix, as the names are
/// grouped (#555).
#[test]
fn every_row_sits_under_its_names_area() {
    for area in AREAS {
        let word = match area.key {
            "Spec" => "spec_",
            "Hud" => "hud_",
            "View" => "view_",
            "Player" => "player_",
            "Map" => "map_",
            "Sound" => "sound_",
            "Demo" => "demo_",
            "Ui" => "ui_",
            "Hd" => "hd_",
            other => panic!("no area word for {other}"),
        };
        for row in area.rows {
            let own = row
                .cvar
                .strip_prefix(console_name!(""))
                .is_some_and(|rest| rest.starts_with(word));
            let game = !row.cvar.starts_with(console_name!(""));
            assert!(own || game, "{} is under {}", row.cvar, area.title);
        }
    }
}

#[test]
fn every_row_is_listed_once() {
    let names: Vec<&str> = rows().map(|r| r.cvar).collect();
    for name in &names {
        assert_eq!(names.iter().filter(|n| *n == name).count(), 1, "{name}");
    }
}

#[test]
fn a_dropdown_shows_its_value_or_the_value_itself() {
    assert_eq!(choice_text(FAST_LOAD, "1"), "8 ms (default)");
    assert_eq!(choice_text(FAST_LOAD, "16.000000"), "16 ms (choppy)");
    assert_eq!(choice_text(FAST_LOAD, "12"), "12");
    assert_eq!(choice_value(FAST_LOAD, "33 ms (choppier)"), Some("33"));
    assert_eq!(choice_value(FAST_LOAD, "12"), None);
    assert_eq!(
        choice_text(&[("ultrasharp", "ultrasharp")], "UltraSharp"),
        "ultrasharp"
    );
}

#[test]
fn a_pick_sets_the_cvar_and_the_cvar_moves_the_dropdown() {
    // First look: show the cvar's value.
    assert_eq!(
        settle_choice("", None, "Off", 0),
        (ChoiceStep::Show, SHOW_WAIT)
    );
    // The user picked another entry.
    assert_eq!(
        settle_choice("Most", Some("All"), "All", 0),
        (ChoiceStep::Picked, 0)
    );
    // The cvar changed elsewhere.
    assert_eq!(
        settle_choice("All", Some("All"), "Most", 0),
        (ChoiceStep::Show, SHOW_WAIT)
    );
    assert_eq!(
        settle_choice("All", Some("All"), "All", 0),
        (ChoiceStep::Nothing, 0)
    );
}

/// A box that takes its new text late isn't read as the user picking
/// the old entry, which would set the cvar back.
#[test]
fn a_dropdown_that_shows_late_is_not_a_pick() {
    // "Most" was asked for; it still says "All".
    assert_eq!(
        settle_choice("All", Some("Most"), "Most", 30),
        (ChoiceStep::Wait, 29)
    );
    // It caught up.
    assert_eq!(
        settle_choice("Most", Some("Most"), "Most", 29),
        (ChoiceStep::Nothing, 0)
    );
    // It never did: what it shows stands, no cvar set.
    assert_eq!(
        settle_choice("All", Some("Most"), "Most", 1),
        (ChoiceStep::Nothing, 0)
    );
}

#[test]
fn the_style_list_holds_what_is_built_the_one_in_use_and_the_default() {
    let found = [
        "remacri".to_string(),
        "overrides".to_string(),
        "Plain".to_string(),
    ];
    assert_eq!(
        style_choices(&found, "mine", "ultrasharp"),
        ["mine", "plain", "remacri", "ultrasharp"]
    );
    assert_eq!(
        style_choices(&[], "ultrasharp", "ultrasharp"),
        ["ultrasharp"]
    );
}

#[test]
fn the_layout_fits_two_columns_and_the_scroll_buttons() {
    let res = settings_res();
    let widest = res
        .split("\"xpos\"")
        .skip(1)
        .zip(res.split("\"wide\"").skip(1))
        .map(|(x, w)| {
            let n = |s: &str| s.split('"').nth(1).unwrap().parse::<i32>().unwrap();
            n(x) + n(w)
        })
        .max()
        .unwrap();
    // The tab is 542 wide in the default window.
    assert!(widest <= 534, "{widest}");
}

#[test]
fn the_settings_tab_scrolls_between_its_top_and_its_last_row() {
    // 22-pixel lines, a 244-pixel view of 800 pixels of rows.
    assert_eq!(settings_scroll(0, 3, 0, 22, 244, 800), 66);
    assert_eq!(settings_scroll(0, -3, 0, 22, 244, 800), 0);
    assert_eq!(settings_scroll(0, 0, 1, 22, 244, 800), 222);
    assert_eq!(settings_scroll(500, 0, 1, 22, 244, 800), 556);
    assert_eq!(settings_scroll(556, 3, 0, 22, 244, 800), 556);
    // A window tall enough for every row doesn't scroll.
    assert_eq!(settings_scroll(100, 3, 1, 22, 900, 800), 0);
}
