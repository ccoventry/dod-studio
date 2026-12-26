use super::layout::settings_res;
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

/// #2042's fault fixes register at their saved value, whose default is
/// `1`, so a fresh install has them on and a saved `0` is in force from
/// the first frame (#2043 review: registered at a plain `1`, a saved `0`
/// reached them only through the command buffer, after the first frame
/// had read them and written the relight's calls into `hw.dll`).
#[test]
fn the_fault_fixes_register_at_1() {
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    for (name, spelled, _) in FAULT_FIXES {
        let found = registration(&source, spelled, "1");
        assert!(
            found.is_some(),
            "install.rs does not register {name} at 1: a fault fix is on by default (#2042)"
        );
        assert_ne!(
            found,
            Some(format!("register({spelled},\"1\")")),
            "install.rs registers {name} at a plain 1: register it at its saved value (studio_panel::start_value) so a saved 0 holds from the first frame"
        );
        assert!(
            !OPT_IN_FIXES.iter().any(|(n, _, _)| *n == name),
            "{name} is listed as both"
        );
    }
}

/// The dark first demo is a fault, not a look: the fix builds the first
/// map's lightmaps from the gamma the player's own config sets, as every
/// later map is built, so it is on without a saved value (#1933). It
/// stays a setting, and a saved `0` still turns it off.
#[test]
fn the_dark_first_demo_fix_is_on_by_default() {
    assert!(
        !OPT_IN_FIXES
            .iter()
            .any(|(n, _, _)| *n == crate::lightmap_gamma::NAME)
    );
    let start = crate::studio_panel::READ_AT_START
        .iter()
        .find(|(n, _)| *n == crate::lightmap_gamma::NAME)
        .map(|(_, d)| *d);
    assert_eq!(start, Some("1"));
    assert!(crate::lightmap_gamma::SETTING.on());
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(
        source.contains(
            "letlightmap_gamma=crate::studio_panel::start_value(crate::lightmap_gamma::NAME);\
             ifletSome(cvar)=register(crate::lightmap_gamma::NAME,&lightmap_gamma){\
             crate::lightmap_gamma::SETTING.set_cvar(cvar);"
        ),
        "install.rs registers the dark-first-demo fix at its saved value and hands the cvar to its setting"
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

/// How install.rs registers a fix at `value`, whitespace removed: at
/// `"<value>"`, or at its saved value (`studio_panel::start_value`) when
/// the default `READ_AT_START` gives it is `value`. `None` when neither.
fn registration(source: &str, spelled: &str, value: &str) -> Option<String> {
    let plain = format!("register({spelled},\"{value}\")");
    if source.contains(&plain) {
        return Some(plain);
    }
    let start = format!("=crate::studio_panel::start_value({spelled});");
    let at = source.find(&start)?;
    let var = source[..at].rsplit("let").next()?;
    let saved = format!("register({spelled},&{var})");
    let name = OPT_IN_FIXES
        .iter()
        .chain(&FAULT_FIXES)
        .find(|(_, s, _)| *s == spelled)
        .map(|(n, _, _)| *n)?;
    let default = crate::studio_panel::READ_AT_START
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, d)| *d)?;
    (default == value && source.contains(&saved)).then_some(saved)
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

/// How `commands/install.rs` registers each [`RECOMMENDED`] fix, whitespace
/// removed, and the default that puts it at. A fix added to the list needs
/// its line here, so nobody marks a setting Recommended without checking it
/// is off by default (#1824).
const RECOMMENDED_REGISTRATIONS: [(&str, &str, &str); 7] = [
    (
        crate::names::SPEC_MATCH_POV,
        "register(SPEC_MATCH_POV_NAME,&anim_fix::level().to_string())",
        // `anim_fix::LEVEL` starts at this; only `GOLDSRC_HOOKS_SPEC_MATCH_POV`
        // at launch raises it (checked below).
        "0",
    ),
    (
        crate::spectator_hud::NAME,
        "register(crate::spectator_hud::NAME,\"0\")",
        "0",
    ),
    (
        crate::pov_map_keys::NAME,
        "register(crate::pov_map_keys::NAME,\"0\")",
        "0",
    ),
    (
        crate::weapon_list::NAME,
        "register(crate::weapon_list::NAME,\"0\")",
        "0",
    ),
    (
        crate::pov_crosshair_gap::NAME,
        "register(pov_gap::NAME,pov_gap::DEFAULT)",
        crate::pov_crosshair_gap::DEFAULT,
    ),
    (
        crate::demo_scope::NAME,
        "register(crate::demo_scope::NAME,crate::demo_scope::DEFAULT)",
        crate::demo_scope::DEFAULT,
    ),
    (
        crate::missing_shots::NAME,
        "register(missing_shots::NAME,\"0\")",
        "0",
    ),
];

/// The settings marked Recommended stay off by default (#1824, "Stock look
/// by default"): each is a check box on the tab, registered at `0`, and
/// none is read from the saved file at start-up with another default.
#[test]
fn every_recommended_setting_is_a_check_box_that_defaults_to_off() {
    let source: String = include_str!("commands/install.rs")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    for name in RECOMMENDED {
        let row = row(name).unwrap_or_else(|| panic!("{name} is recommended but not on the tab"));
        assert_eq!(
            row.kind,
            Kind::Check,
            "{name}: Use recommended turns check boxes on; a dropdown needs its value"
        );
        let (_, registered, default) = RECOMMENDED_REGISTRATIONS
            .iter()
            .find(|(n, _, _)| n == name)
            .unwrap_or_else(|| {
                panic!("{name}: add how install.rs registers it to RECOMMENDED_REGISTRATIONS")
            });
        assert!(
            source.contains(registered),
            "install.rs does not register {name} as {registered}"
        );
        assert_eq!(
            *default, "0",
            "{name} is recommended but on by default: recommended fixes stay off (#1824)"
        );
        assert!(
            !crate::studio_panel::READ_AT_START
                .iter()
                .any(|(n, _)| n == name),
            "{name} is read at start-up like a fault fix"
        );
        assert!(
            !FAULT_FIXES.iter().any(|(n, _, _)| n == name),
            "{name} is a fault fix, on by default"
        );
    }
    assert!(
        include_str!("anim_fix/mod.rs")
            .contains("pub static LEVEL: AtomicI32 = AtomicI32::new(0);"),
        "Match POV's level no longer starts off"
    );
    assert_eq!(RECOMMENDED_REGISTRATIONS.len(), RECOMMENDED.len());
}

#[test]
fn the_recommended_list_names_each_setting_once() {
    for name in RECOMMENDED {
        assert_eq!(
            RECOMMENDED.iter().filter(|n| *n == name).count(),
            1,
            "{name}"
        );
    }
    assert!(is_recommended(console_name!("hud_show_scope")));
    assert!(is_recommended("DS_HUD_SHOW_SCOPE"));
    assert!(!is_recommended(console_name!("hud_hints_follow_ah")));
}

/// Use recommended turns on the recommended fixes that are off, and saves
/// each `settings.cfg` doesn't hold as on, even one already on for the
/// session (Initial Commands or a `.cfg`), so it is on at the next launch
/// too. One on now and saved on is left alone, and nothing outside the list
/// is touched.
#[test]
fn use_recommended_turns_on_only_the_recommended_settings_that_are_off() {
    let all_off = recommended_to_turn_on(|_| false, |_| false);
    assert_eq!(all_off.set, RECOMMENDED);
    assert_eq!(all_off.save, RECOMMENDED);
    assert_eq!(all_off.count(), RECOMMENDED.len());

    let scope = console_name!("hud_show_scope");
    let pov = console_name!("spec_match_pov");
    let gunshots = console_name!("sound_restore_gunshots");
    // The scope is on now but not saved (the Clean clips profile turns it
    // on); Match POV is on now and saved on; the gunshots are off now but
    // saved on.
    let steps = recommended_to_turn_on(|n| n == scope || n == pov, |n| n == pov || n == gunshots);
    // On now but not saved: saved, not set.
    assert!(steps.save.contains(&scope));
    assert!(!steps.set.contains(&scope));
    // Saved on and on now: neither.
    assert!(!steps.save.contains(&pov));
    assert!(!steps.set.contains(&pov));
    // Off now but saved on: set only.
    assert!(steps.set.contains(&gunshots));
    assert!(!steps.save.contains(&gunshots));
    assert_eq!(steps.set.len(), RECOMMENDED.len() - 2);
    assert_eq!(steps.save.len(), RECOMMENDED.len() - 2);
    assert_eq!(steps.count(), RECOMMENDED.len() - 1);

    let all_done = recommended_to_turn_on(|_| true, |_| true);
    assert_eq!(all_done, RecommendedSteps::default());
    assert_eq!(all_done.count(), 0);
    for name in rows().map(|r| r.cvar).filter(|n| !is_recommended(n)) {
        assert!(!all_off.set.contains(&name), "{name} is not recommended");
        assert!(!all_off.save.contains(&name), "{name} is not recommended");
    }
}

/// Each recommended row carries the mark on the tab, on a line of its own,
/// and no other row does.
#[test]
fn the_tab_marks_the_recommended_settings() {
    let res = settings_res();
    for row in rows() {
        let marked = format!("\"labelText\"\t\t\"{} {RECOMMENDED_MARK}\"", row.label);
        assert_eq!(
            res.contains(&marked),
            is_recommended(row.cvar),
            "{}: {marked}",
            row.cvar
        );
    }
    assert_eq!(res.matches(RECOMMENDED_MARK).count(), RECOMMENDED.len());
    for area in AREAS {
        assert!(
            !area.pair || !area.rows.iter().any(|r| is_recommended(r.cvar)),
            "{}: a paired area's column has no room for the mark",
            area.title
        );
    }
    // A full line wide: the mark needs the room (#1824).
    for name in RECOMMENDED {
        let control = format!("cvar_{name}");
        assert_eq!(res_field(&res, &control, "wide"), "502", "{name}");
        assert_eq!(res_field(&res, &control, "xpos"), "8", "{name}");
    }
}

/// `key`'s value in `control`'s block of a layout.
fn res_field(res: &str, control: &str, key: &str) -> String {
    let block = res
        .split(&format!("\t\"{control}\"\n\t{{\n"))
        .nth(1)
        .unwrap_or_else(|| panic!("no {control}"));
    let block = block.split("\n\t}").next().unwrap();
    block
        .split(&format!("\"{key}\"\t\t\""))
        .nth(1)
        .and_then(|v| v.split('"').next())
        .unwrap_or_else(|| panic!("{control} has no {key}"))
        .to_string()
}

/// Use recommended sits beside Reset to defaults and sends its command.
#[test]
fn use_recommended_sits_beside_reset() {
    let res = settings_res();
    let field = |control: &str, key: &str| res_field(&res, control, key);
    assert_eq!(
        field("UseRecommendedButton", "Command"),
        USE_RECOMMENDED_COMMAND
    );
    assert_eq!(
        field("UseRecommendedButton", "labelText"),
        "Use recommended"
    );
    assert_eq!(
        field("UseRecommendedButton", "ypos"),
        field("ResetSettingsButton", "ypos")
    );
    let reset_right: i32 = field("ResetSettingsButton", "xpos").parse::<i32>().unwrap()
        + field("ResetSettingsButton", "wide").parse::<i32>().unwrap();
    let use_x: i32 = field("UseRecommendedButton", "xpos").parse().unwrap();
    assert!(
        use_x > reset_right && use_x - reset_right <= 8,
        "{reset_right} {use_x}"
    );
}

/// The in-game Commands tab marks the same settings as the Settings tab.
#[test]
fn commands_txt_marks_the_recommended_settings() {
    let mut name = "";
    let mut marked: Vec<&str> = Vec::new();
    for line in COMMANDS_TXT.lines() {
        if let Some(entry) = line.strip_prefix("  ").filter(|l| !l.starts_with(' ')) {
            name = entry.split(' ').next().unwrap_or_default();
        } else if line.contains(RECOMMENDED_MARK) {
            marked.push(name);
        }
    }
    let mut want = RECOMMENDED.to_vec();
    want.sort_unstable();
    marked.sort_unstable();
    assert_eq!(marked, want);
}
