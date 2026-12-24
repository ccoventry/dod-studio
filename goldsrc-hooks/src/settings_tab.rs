//! What the DoD Studio window's Settings tab lists (#899): every `ds_*`
//! setting a player would change, grouped under the area its name says
//! (`ds_hud_...` under HUD, docs/hook_setting_rules.md "Console names"), and the two game
//! cvars the tab always had.
//!
//! [`AREAS`] is the one list. `ui/Settings.res` is generated from it (the
//! tests' `layout::settings_res`); a test fails while the file differs and rewrites it
//! when run with `DS_WRITE_SETTINGS_RES=1`, so a new setting is one line
//! here. Another test fails while `ui/Commands.txt` names a setting that is
//! neither here nor in [`LEFT_OUT`].
//!
//! Left out: what Studio sets itself for each launch or batch
//! (`ds_spec_lock`, `ds_capture_*`, `ds_player_overrides`) and the
//! diagnostics (`ds_debug_*`).
//!
//! A row is bound by its control's name, `cvar_<name>` (`studio_panel`'s
//! `sync_settings`): a check box for an on/off setting, a dropdown for one
//! with a few values ([`Kind::Choice`]) or the HD styles built on disk
//! ([`Kind::Styles`]).

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the window is 32-bit only")
)]

use crate::names::console_name;

/// What a row's control is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A check box: 1 ticked, 0 not.
    Check,
    /// A dropdown of (value, what it shows). A value set elsewhere that is
    /// none of these shows as itself ([`choice_text`]).
    Choice(&'static [(&'static str, &'static str)]),
    /// A dropdown of the HD styles built on disk (`texture_hires`).
    Styles,
}

/// One setting on the tab.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub cvar: &'static str,
    /// The control's own text (a check box) or the label before it (a
    /// dropdown): what happens, in plain words.
    pub label: &'static str,
    /// The help line's text while the pointer is over it, after the name.
    pub help: &'static str,
    pub kind: Kind,
}

const fn check(cvar: &'static str, label: &'static str, help: &'static str) -> Row {
    Row {
        cvar,
        label,
        help,
        kind: Kind::Check,
    }
}

const fn choice(
    cvar: &'static str,
    label: &'static str,
    help: &'static str,
    values: &'static [(&'static str, &'static str)],
) -> Row {
    Row {
        cvar,
        label,
        help,
        kind: Kind::Choice(values),
    }
}

/// One heading and its rows. `pair` puts the next area beside this one, a
/// column each, for two short areas. The DLL reads only the rows; the rest
/// is the layout's.
#[cfg_attr(not(test), allow(dead_code, reason = "the DLL reads only the rows"))]
pub struct Area {
    /// The heading's control name, `Heading<key>`.
    pub key: &'static str,
    pub title: &'static str,
    pub rows: &'static [Row],
    pub pair: bool,
}

const OVERVIEW_PLAYERS: &[(&str, &str)] = &[
    ("0", "The game's own"),
    ("1", "Everyone"),
    ("2", "The other team"),
    ("3", "The watched player"),
    ("4", "Nobody"),
];
const XRAY: &[(&str, &str)] = &[("0", "Off"), ("1", "Through walls"), ("2", "And outlines")];
const HEADSHOT_LOUDER: &[(&str, &str)] = &[
    ("0", "The game's own"),
    ("1", "A little louder"),
    ("2", "Louder"),
    ("3", "Loudest (clipped)"),
];
const OVERVIEW_MARKER: &[(&str, &str)] = &[
    ("0", "The game's own"),
    ("1", "HLTV: team icon"),
    ("2", "None"),
];
const OWN_BLOOD: &[(&str, &str)] = &[
    ("0", "The game's own"),
    ("1", "A little"),
    ("2", "Most"),
    ("3", "Nearly all"),
    ("4", "All"),
];
const GUN_FOV: &[(&str, &str)] = &[
    ("0", "The view's own"),
    ("70", "70 (bigger)"),
    ("80", "80"),
    ("90", "90"),
    ("100", "100"),
    ("110", "110 (smaller)"),
];
const FAST_LOAD: &[(&str, &str)] = &[
    ("0", "Off (slowest)"),
    ("1", "8 ms (default)"),
    ("16", "16 ms (choppy)"),
    ("33", "33 ms (choppier)"),
];
const EX_INTERP_MAX: &[(&str, &str)] = &[
    ("100", "100 ms (stock)"),
    ("200", "200 ms"),
    ("300", "300 ms"),
    ("500", "500 ms"),
    ("1000", "1000 ms"),
];
const PLAYER_INFO: &[(&str, &str)] = &[
    ("0", "Off"),
    ("1", "Name"),
    ("2", "Health"),
    ("3", "Name and health"),
];
const WEATHER: &[(&str, &str)] = &[
    ("0", "The map's own"),
    ("1", "Rain"),
    ("2", "Snow"),
    ("3", "None"),
];

/// The tab, top to bottom, in the order of `ui/Commands.txt`.
pub const AREAS: &[Area] = &[
    Area {
        key: "Spec",
        title: "SPECTATING (HLTV demos)",
        pair: false,
        rows: &[
            check(
                console_name!("spec_match_pov"),
                "Match the player's own view",
                "a spectated first-person view looks like the player's own recording.",
            ),
            check(
                console_name!("spec_skip_recorded_gun_resets"),
                "Skip the demo's gun resets",
                "with Match on: a demo recorded on an HLTV no longer snaps the gun to idle mid-animation.",
            ),
            check(
                console_name!("spec_deathcam"),
                "Show the player's death cam",
                "when the watched player dies, show the death cam their own recording shows.",
            ),
            check(
                console_name!("spec_hide_bars"),
                "Hide the spectator bars",
                "hide the spectator bars and everything on them.",
            ),
            check(
                console_name!("spec_hud_below_bar"),
                "HUD below the spectator bar",
                "the objectives, timer, kill feed and minimap sit below the bar, not over it.",
            ),
            check(
                console_name!("spec_fix_chase_culling"),
                "Chase cameras show everyone",
                "the chase cameras draw the players and models the game culls from the wrong spot.",
            ),
            check(
                console_name!("spec_fix_stuck_pitch"),
                "Fix the view stuck level",
                "first person looks up and down whatever demo played before this one.",
            ),
            check(
                console_name!("spec_hide_text"),
                "Hide the camera mode's name",
                "hide 'Free Look' and the rest, and 'Press DUCK for Spectator Menu'.",
            ),
            check(
                console_name!("spec_hide_hltv_messages"),
                "Hide HLTV messages",
                "hide the HLTV proxy's on-screen messages.",
            ),
            choice(
                console_name!("spec_show_player_info"),
                "Over players",
                "what to show over each player's head in an HLTV demo.",
                PLAYER_INFO,
            ),
            choice(
                console_name!("spec_xray_show"),
                "X-ray",
                "players behind walls, crates and doors show through them as soft shapes in their team's colour while a demo plays, like CS:GO's GOTV.",
                XRAY,
            ),
        ],
    },
    Area {
        key: "Hud",
        title: "HUD",
        pair: false,
        rows: &[
            check("hud_draw", "Draw the HUD", "the game's HUD."),
            check(
                console_name!("hud_hide_scoreboard"),
                "Hide the scoreboard",
                "a POV demo's recorded TAB presses don't show the scoreboard.",
            ),
            check(
                console_name!("hud_hide_crosshair"),
                "Hide the crosshair",
                "hide the crosshair and keep it hidden.",
            ),
            check(
                console_name!("hud_ignore_pov_map_keys"),
                "Ignore a POV demo's map keys",
                "the recorder's +map presses can't hide the crosshair and the flag row.",
            ),
            check(
                console_name!("hud_hide_weapon_list"),
                "Hide the weapon list (fast switch)",
                "with hud_fastswitch 1, the weapon list doesn't show while a demo plays.",
            ),
            check(
                console_name!("hud_crosshair_pixel_perfect"),
                "Pixel-perfect crosshair",
                // Short enough for the help line (see the test); the scaled-up
                // case is in Commands.txt and the docs (#1740).
                "at scale 1 gl_spriteblend does nothing; bold look: off",
            ),
            check(
                console_name!("hud_crosshair_follow_dynamic"),
                "Moving POV crosshair",
                "POV demos: the red crosshair opens while the recorder runs.",
            ),
            check(
                console_name!("hud_hide_voice_menus"),
                "Hide the voice-command menus",
                "hide the numbered voice-command and hand-signal menus a POV demo's player opened.",
            ),
            check(
                console_name!("hud_hide_mg_hint"),
                "Hide the MG reload prompt",
                "hide the machine gun's 'Deploy... to Reload!' prompt.",
            ),
            check(
                console_name!("hud_hints_follow_ah"),
                "Demo hints follow my _ah",
                "_ah 0 hides a demo's hint box; off: hints show as recorded.",
            ),
            check(
                console_name!("hud_hide_teammate_info"),
                "Hide teammates' name and health",
                "hide the teammate's name and health under the crosshair in POV demos.",
            ),
            check(
                console_name!("hud_hide_map_text"),
                "Hide the map's own text",
                "hide the text a map puts on screen (mortar warnings, round results).",
            ),
            check(
                console_name!("hud_hide_clan_text"),
                "Hide clan-match text",
                "hide warm-up and ready rules, Warmup Mode, the countdown, MATCH IS LIVE!",
            ),
            check(
                console_name!("hud_hide_center_text"),
                "Hide the server's centre text",
                "hide what the server prints in the middle of the screen.",
            ),
            check(
                console_name!("hud_hide_plugin_text"),
                "Hide server plugins' messages",
                "hide what server plugins put on screen: coloured HUD messages, menus and votes; the map's own text stays.",
            ),
            check(
                console_name!("hud_show_scope"),
                "Show the sniper scope",
                "show the sniper scope while a demo plays.",
            ),
            choice(
                console_name!("hud_overview_players"),
                "Overview shows",
                "which players the overview map shows.",
                OVERVIEW_PLAYERS,
            ),
            choice(
                console_name!("hud_overview_team_marker"),
                "Overview icon",
                "the camera icon on the overview map.",
                OVERVIEW_MARKER,
            ),
            check(
                console_name!("hud_overview_hide_speaker"),
                "No speaker icons on the overview",
                "leave the speaker icon off the players on the overview map.",
            ),
        ],
    },
    Area {
        key: "View",
        title: "VIEW (POV demos: the recording player's own view)",
        pair: false,
        rows: &[
            check(
                "r_drawviewmodel",
                "Draw the gun",
                "the gun in first person.",
            ),
            check(
                console_name!("view_follow_cl_bob"),
                "Bob by your own cl_bob",
                "the view and gun bob by your cl_bob settings, not the recorded bob.",
            ),
            check(
                console_name!("view_hide_headshot_red_screen"),
                "No red screen on head hits",
                "no red screen when the player is hit in the head.",
            ),
            check(
                console_name!("view_hide_screen_shake"),
                "No screen shake",
                "no screen shake from grenades going off nearby.",
            ),
            choice(
                console_name!("view_show_own_blood"),
                "Own blood",
                "show the player's own blood when they're hit (All is blocky up close).",
                OWN_BLOOD,
            ),
            choice(
                console_name!("view_gun_fov"),
                "Gun field of view",
                "draw the gun at its own field of view; the world keeps the view's.",
                GUN_FOV,
            ),
            check(
                console_name!("view_fix_dark_sprites"),
                "Fix dark sprites",
                "gl_spriteblend 0 at the first load no longer darkens sprites; set before a demo.",
            ),
        ],
    },
    Area {
        key: "Player",
        title: "PLAYERS",
        pair: true,
        rows: &[
            check(
                console_name!("player_hide_hand_signals"),
                "Hide hand signals",
                "replace players' hand-signal animations.",
            ),
            check(
                console_name!("player_fix_model_flicker"),
                "Stop models flickering",
                "HLTV demos: strafing players' models no longer flicker for a frame.",
            ),
        ],
    },
    Area {
        key: "Map",
        title: "MAP",
        pair: false,
        rows: &[
            check(
                console_name!("map_allow_shaders"),
                "Allow map shaders",
                "25th Anniversary only: allow the engine's map-surface shaders during playback.",
            ),
            choice(
                console_name!("map_weather"),
                "Weather",
                "rain or snow on any map, or none. Needs cl_particlefx 2.",
                WEATHER,
            ),
            check(
                console_name!("map_run_cfgs"),
                "Run per-map cfgs",
                "before a demo's map loads, run dodstudio_maps\\all_maps.cfg and dodstudio_maps\\<map>.cfg.",
            ),
            check(
                console_name!("map_apply_lighting"),
                "Apply map light files",
                "relight the boxes and lamps dodstudio_maps\\<map>_light.txt lists.",
            ),
            check(
                console_name!("map_fix_old_build"),
                "Fix demos on an older map build",
                "demos recorded on an older build of the map: draw each piece the demo spawned, hide what today's map no longer has.",
            ),
            check(
                console_name!("map_fix_dark_first_load"),
                "Fix the dark first demo",
                "pre-Anniversary: the session's first demo is no longer far too dark; acts as a map loads.",
            ),
            check(
                console_name!("map_relight_on_gamma"),
                "Gamma changes relight the map",
                "pre-Anniversary: a brightness, gamma or lightgamma change relights the map at once.",
            ),
            check(
                console_name!("map_fix_forcehltv_models"),
                "Map models with dem_forcehltv",
                "a POV demo played as HLTV draws the map's own models (sandbags, banisters).",
            ),
        ],
    },
    Area {
        key: "Sound",
        title: "SOUND",
        pair: false,
        rows: &[
            check(
                console_name!("sound_mute_voice_commands"),
                "Mute voice commands",
                "silence voice commands ('fire in the hole!' and the rest).",
            ),
            check(
                console_name!("sound_mute_victory_music"),
                "Mute the round-win music",
                "silence the music the map plays when a team wins the round.",
            ),
            check(
                console_name!("sound_mute_flag_capture"),
                "Mute capture announcements",
                "silence the map's point-captured and objective-secured announcements.",
            ),
            check(
                console_name!("sound_restore_gunshots"),
                "Play gunshots a demo left out",
                "play the gunshots a demo left silent, every player's.",
            ),
            check(
                console_name!("sound_headshot_farther"),
                "Hear headshots farther away",
                "a headshot's sound fades half as fast with distance, so it carries twice as far.",
            ),
            check(
                console_name!("sound_headshot_pov_farther"),
                "POV player only",
                "only the headshots the POV player (or the HLTV player you watch in first person) makes carry farther.",
            ),
            choice(
                console_name!("sound_headshot_louder"),
                "Headshot volume",
                "plays a louder copy of the headshot sound, made from the game's own when DoD Studio starts the game.",
                HEADSHOT_LOUDER,
            ),
            check(
                console_name!("sound_headshot_pov_louder"),
                "POV player only",
                "only the headshots the POV player (or the HLTV player you watch in first person) makes play louder.",
            ),
        ],
    },
    Area {
        key: "Demo",
        title: "DEMO PLAYBACK",
        pair: false,
        rows: &[
            check(
                console_name!("demo_seek_skip_between"),
                "Seeking skips what it jumps over",
                "a jump skips the events and commands it passes over.",
            ),
            check(
                console_name!("demo_other_drives"),
                "Open demos on other drives",
                "viewdemo and playdemo open a demo on another drive by its full path.",
            ),
            check(
                console_name!("demo_show_load_progress"),
                "Show how far a demo has loaded",
                "the VCR bar shows how far a loading demo has got.",
            ),
            check(
                console_name!("demo_forcehltv_now"),
                "dem_forcehltv switches the demo now",
                "dem_forcehltv typed while a demo plays loads it again as HLTV (or POV) and goes back to the same time.",
            ),
            choice(
                console_name!("demo_fast_load"),
                "Fast loading",
                "how long viewdemo loads the demo each frame. 8 ms loads it about twice as fast as Off and stays smooth; more is barely faster and choppy until the demo has loaded.",
                FAST_LOAD,
            ),
            choice(
                console_name!("demo_ex_interp_max"),
                "ex_interp up to",
                "raise the engine's 100 ms ceiling on ex_interp.",
                EX_INTERP_MAX,
            ),
        ],
    },
    Area {
        key: "Ui",
        title: "DOD STUDIO WINDOW",
        pair: false,
        rows: &[
            check(
                console_name!("ui_viewdemo_in_panel"),
                "viewdemo opens this window",
                "viewdemo opens this window on Playback instead of the VCR bar.",
            ),
            check(
                console_name!("ui_console_in_panel"),
                "The console key opens this window",
                "the console key opens this window on the Console tab.",
            ),
            check(
                console_name!("ui_resizable_windows"),
                "Resizable windows",
                "every game window can be resized by its edges.",
            ),
            check(
                console_name!("ui_remember_layout"),
                "Remember where windows were",
                "game windows come back where you left them.",
            ),
            check(
                console_name!("ui_demo_list_folders"),
                "Demo lists show folders",
                "the Demos tab and the Load Demo window list folders too.",
            ),
            check(
                console_name!("ui_demo_list_show_counts"),
                "Show folders' demo counts",
                "folder rows show their demo count. Off: no counting, so folders open faster.",
            ),
            check(
                console_name!("ui_demo_list_hide_empty"),
                "Hide empty folders",
                "a folder with no demos anywhere inside, subfolders included, isn't listed.",
            ),
            check(
                console_name!("ui_demo_list_count_subfolders"),
                "Counts include subfolders",
                "a folder's demo count includes the demos in its subfolders.",
            ),
            check(
                console_name!("ui_review_keys"),
                "Review answers on the game screen",
                "Review highlights pauses at each highlight's end for Y, M, N, R, B, Space or S. Off: it opens the Review tab instead.",
            ),
            check(
                console_name!("ui_review_info"),
                "Review shows which highlight",
                "Review highlights: a box says which highlight is playing, whose and how many kills.",
            ),
        ],
    },
    Area {
        key: "Hd",
        title: "HD TEXTURES",
        pair: false,
        rows: &[
            check(
                console_name!("hd_enabled"),
                "HD textures",
                "HD textures (walls, detail and sky change from the next map).",
            ),
            Row {
                cvar: console_name!("hd_style"),
                label: "HD style",
                help: "which style DoD Studio's HD page built to use (walls, detail and sky change from the next map).",
                kind: Kind::Styles,
            },
        ],
    },
];

/// Settings `ui/Commands.txt` lists that the tab leaves out, and why.
#[cfg(test)]
const LEFT_OUT: &[&str] = &[
    // Studio sets these for each launch or batch.
    console_name!("spec_lock"),
    console_name!("player_overrides"),
    // Two whole areas. Built around `console_name!("")` because they are
    // prefixes, not names, and the tests that list every name read each
    // `console_name!("…")` as one.
    concat!(console_name!(""), "capture_"),
    // Diagnostics.
    concat!(console_name!(""), "debug_"),
];

/// Every row, in tab order.
pub fn rows() -> impl Iterator<Item = &'static Row> {
    AREAS.iter().flat_map(|a| a.rows.iter())
}

/// The row bound to `cvar`.
pub fn row(cvar: &str) -> Option<&'static Row> {
    rows().find(|r| r.cvar.eq_ignore_ascii_case(cvar))
}

/// Whether two cvar values are the same: as numbers when both are, else as
/// text, case ignored (`8` and `8.000000` are one value).
fn same_value(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// What a dropdown shows for a cvar's value: its choice's text, or the value
/// itself when it is none of them (typed in the console or a `.cfg`).
pub fn choice_text(choices: &[(&str, &str)], value: &str) -> String {
    choices
        .iter()
        .find(|(v, _)| same_value(v, value))
        .map(|(_, text)| text.to_string())
        .unwrap_or_else(|| value.trim().to_string())
}

/// The value a dropdown's text stands for.
pub fn choice_value<'a>(choices: &[(&'a str, &'a str)], text: &str) -> Option<&'a str> {
    choices.iter().find(|(_, t)| *t == text).map(|(v, _)| *v)
}

/// What a bound dropdown needs this frame, from what it shows (`shown`), what
/// was last put in it or seen (`last`), and what the cvar's value shows as
/// (`want`).
#[derive(Debug, PartialEq)]
pub enum ChoiceStep {
    /// The user picked another entry: set the cvar to it.
    Picked,
    /// The cvar changed elsewhere, or this is the first look: show `want`.
    Show,
    /// Still waiting for what was shown to appear: keep `last`.
    Wait,
    /// Nothing to do: `shown` is what it shows.
    Nothing,
}

/// Frames to wait for a dropdown to show what it was given before taking
/// its text as the user's: a combo box may take its new text a frame or
/// more later, which would otherwise read as a pick of the old entry and
/// set the cvar straight back.
pub const SHOW_WAIT: u8 = 30;

/// [`ChoiceStep`] for this frame, and the frames left to wait (`wait`, as
/// returned the frame before).
pub fn settle_choice(shown: &str, last: Option<&str>, want: &str, wait: u8) -> (ChoiceStep, u8) {
    if let Some(was) = last
        && wait > 0
        && was != shown
    {
        // Gave up waiting: what it shows stands, and no cvar changes.
        return if wait > 1 {
            (ChoiceStep::Wait, wait - 1)
        } else {
            (ChoiceStep::Nothing, 0)
        };
    }
    match last {
        Some(was) if was != shown && !shown.is_empty() => (ChoiceStep::Picked, 0),
        _ if shown != want => (ChoiceStep::Show, SHOW_WAIT),
        _ => (ChoiceStep::Nothing, 0),
    }
}

/// The HD styles for the dropdown: those built (`found`, any order, the
/// `overrides` folder not a style), the one in use, and the default, sorted
/// and once each.
pub fn style_choices(found: &[String], current: &str, default: &str) -> Vec<String> {
    let mut styles: Vec<String> = found
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .chain([current.trim().to_ascii_lowercase(), default.to_string()])
        .filter(|s| !s.is_empty() && s != "overrides")
        .collect();
    styles.sort();
    styles.dedup();
    styles
}

/// The scroll buttons' names and commands.
pub const SCROLL_UP: &str = "SettingsUp";
pub const SCROLL_DOWN: &str = "SettingsDown";
pub const SCROLL_UP_COMMAND: &str = "settings_up";
pub const SCROLL_DOWN_COMMAND: &str = "settings_down";

/// The layout `ui/Settings.res` holds, which only the tests write: the
/// DLL loads the file (built in, or the copy in `dodstudio_ui`).
#[cfg(test)]
mod layout {
    use super::*;

    // Design pixels, as the pre-Anniversary window draws them; the 25th
    // Anniversary build scales them with its menus.
    const LEFT: i32 = 8;
    const COLUMN: i32 = 254;
    const CELL_WIDE: i32 = 246;
    const LINE: i32 = 22;
    const HEADING_TALL: i32 = 20;
    const GAP: i32 = 6;
    /// A dropdown's label takes this much of its cell; the box takes the rest.
    const CHOICE_LABEL_WIDE: i32 = 104;
    /// Where the scroll buttons sit: right of both columns.
    const SCROLL_X: i32 = LEFT + 2 * COLUMN - 2;
    const SCROLL_WIDE: i32 = 20;

    /// The note at the top of the tab, on how its values are kept.
    const NOTE: &str = "Kept for the next launch. Studio's Initial Commands still win.";
    const NOTE_HELP: &str = "A change is saved to dodstudio_ui/settings.cfg, never config.cfg, and applied when the game starts. Studio's Initial Commands, and any .cfg they exec, run at every demo load and win for the session.";

    fn control(out: &mut String, name: &str, fields: &[(&str, String)]) {
        out.push_str(&format!("\t\"{name}\"\n\t{{\n"));
        for (key, value) in fields {
            out.push_str(&format!("\t\t\"{key}\"\t\t\"{value}\"\n"));
        }
        out.push_str("\t}\n");
    }

    fn place(kind: &str, name: &str, at: (i32, i32, i32, i32)) -> Vec<(&'static str, String)> {
        vec![
            ("ControlName", kind.to_string()),
            ("fieldName", name.to_string()),
            ("xpos", at.0.to_string()),
            ("ypos", at.1.to_string()),
            ("wide", at.2.to_string()),
            ("tall", at.3.to_string()),
            ("visible", "1".to_string()),
            ("enabled", "1".to_string()),
        ]
    }

    fn cell(out: &mut String, row: &Row, x: i32, y: i32) {
        let name = format!("cvar_{}", row.cvar);
        let help = format!("{}: {}", row.cvar, row.help);
        match row.kind {
            Kind::Check => {
                let mut f = place("CheckButton", &name, (x, y, CELL_WIDE, LINE));
                f.push(("labelText", row.label.to_string()));
                f.push(("textAlignment", "west".to_string()));
                f.push(("helptext", help));
                control(out, &name, &f);
            }
            Kind::Choice(_) | Kind::Styles => {
                let label = format!("label_{}", row.cvar);
                let mut f = place("Label", &label, (x + 4, y, CHOICE_LABEL_WIDE - 4, LINE));
                f.push(("labelText", row.label.to_string()));
                f.push(("textAlignment", "west".to_string()));
                f.push(("helptext", help.clone()));
                control(out, &label, &f);
                let mut f = place(
                    "ComboBox",
                    &name,
                    (
                        x + CHOICE_LABEL_WIDE,
                        y + 1,
                        CELL_WIDE - CHOICE_LABEL_WIDE,
                        LINE - 2,
                    ),
                );
                f.push(("editable", "0".to_string()));
                f.push(("helptext", help));
                control(out, &name, &f);
            }
        }
    }

    fn heading(out: &mut String, area: &Area, x: i32, y: i32, wide: i32) {
        let name = format!("Heading{}", area.key);
        let mut f = place("Label", &name, (x, y, wide, HEADING_TALL));
        f.push(("labelText", area.title.to_string()));
        f.push(("textAlignment", "west".to_string()));
        control(out, &name, &f);
    }

    /// `ui/Settings.res`, from [`AREAS`]: the note, then each area's heading
    /// and its rows two to a line (a paired area takes a column each), then
    /// Reset, and the scroll buttons beside it all.
    pub(super) fn settings_res() -> String {
        let mut out = String::from("\"dodstudio_ui/Settings.res\"\n{\n");
        let mut f = place("Label", "Note", (LEFT, 4, 2 * COLUMN - GAP, HEADING_TALL));
        f.push(("labelText", NOTE.to_string()));
        f.push(("textAlignment", "west".to_string()));
        f.push(("helptext", NOTE_HELP.to_string()));
        control(&mut out, "Note", &f);
        let mut y = 4 + HEADING_TALL + GAP;
        let mut areas = AREAS.iter();
        while let Some(area) = areas.next() {
            if area.pair
                && let Some(other) = areas.next()
            {
                let mut bottom = y;
                for (column, a) in [area, other].into_iter().enumerate() {
                    let x = LEFT + column as i32 * COLUMN;
                    heading(&mut out, a, x, y, CELL_WIDE);
                    let mut row_y = y + HEADING_TALL;
                    for row in a.rows {
                        cell(&mut out, row, x, row_y);
                        row_y += LINE;
                    }
                    bottom = bottom.max(row_y);
                }
                y = bottom + GAP;
                continue;
            }
            heading(&mut out, area, LEFT, y, 2 * COLUMN - GAP);
            y += HEADING_TALL;
            for pair in area.rows.chunks(2) {
                for (column, row) in pair.iter().enumerate() {
                    cell(&mut out, row, LEFT + column as i32 * COLUMN, y);
                }
                y += LINE;
            }
            y += GAP;
        }
        let mut f = place("Button", "ResetSettingsButton", (LEFT, y, 128, 24));
        f.push(("labelText", "Reset to defaults".to_string()));
        f.push(("textAlignment", "center".to_string()));
        f.push(("Command", "reset_settings".to_string()));
        f.push((
            "helptext",
            "Put every setting changed here back to its default, and forget the saved values."
                .to_string(),
        ));
        control(&mut out, "ResetSettingsButton", &f);
        for (name, command, text, at_y) in [
            (SCROLL_UP, SCROLL_UP_COMMAND, "▲", 4),
            (SCROLL_DOWN, SCROLL_DOWN_COMMAND, "▼", 218),
        ] {
            let mut f = place("Button", name, (SCROLL_X, at_y, SCROLL_WIDE, LINE));
            f.push(("labelText", text.to_string()));
            f.push(("textAlignment", "center".to_string()));
            f.push(("Command", command.to_string()));
            f.push((
                "helptext",
                "Scroll the settings (the mouse wheel does too).".to_string(),
            ));
            control(&mut out, name, &f);
        }
        out.push_str("}\n");
        out
    }
}

#[cfg(test)]
mod tests {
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
        for (&(name, spelled, setting), value) in
            opt_in.chain(FAULT_FIXES.iter().map(|fix| (fix, "1")))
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
}
