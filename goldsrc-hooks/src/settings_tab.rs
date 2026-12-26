//! What the DoD Studio window's Settings tab lists (#899): every `ds_*`
//! setting a player would change, grouped under the area its name says
//! (`ds_hud_...` under HUD, docs/hook_setting_rules.md "Console names"), and the two game
//! cvars the tab always had.
//!
//! [`AREAS`] is the one list. `ui/Settings.res` is generated from it (the
//! tests' `layout::settings_res`); a test fails while the file differs and rewrites it
//! when run with `DS_WRITE_SETTINGS_RES=1`, so a new setting is one line
//! here. Another test fails while `ui/Commands.txt` names a setting that is
//! neither here nor in [`LEFT_OUT`]. [`RECOMMENDED`] names the rows marked
//! Recommended, which lead their area (#1824).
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
                "Hide the weapon list",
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

/// The off-by-default fixes the project recommends turning on (#1824): the
/// tab marks each one, and its Use recommended button turns on these and
/// nothing else. Each stays `0` by default (docs/hook_setting_rules.md,
/// "Stock look by default"). A check box each; the tests hold every one to a
/// row on the tab that defaults to off, so adding one is a line here and a
/// line in the tests' table of how it is registered.
pub const RECOMMENDED: &[&str] = &[
    console_name!("spec_match_pov"),
    console_name!("spec_hud_below_bar"),
    console_name!("hud_ignore_pov_map_keys"),
    console_name!("hud_hide_weapon_list"),
    console_name!("hud_crosshair_follow_dynamic"),
    console_name!("hud_show_scope"),
    console_name!("sound_restore_gunshots"),
];

/// The mark after a recommended setting's label, on the tab and in
/// `ui/Commands.txt`. Only the tests read it: they write the layout and check
/// the list's text.
#[cfg(test)]
const RECOMMENDED_MARK: &str = "(Recommended: ON)";

/// The Use recommended button's command.
pub const USE_RECOMMENDED_COMMAND: &str = "use_recommended";

/// Whether `cvar` is one of the [`RECOMMENDED`] fixes.
#[cfg(test)]
fn is_recommended(cvar: &str) -> bool {
    RECOMMENDED.iter().any(|r| r.eq_ignore_ascii_case(cvar))
}

/// What Use recommended does with the [`RECOMMENDED`] fixes, each list in
/// list order.
#[derive(Debug, Default, PartialEq)]
pub struct RecommendedSteps {
    /// Off now: turned on with `name 1`.
    pub set: Vec<&'static str>,
    /// Not saved as on in `settings.cfg`, though it may be on for this
    /// session (Initial Commands or a `.cfg`): saved, so it is on at the
    /// next launch too.
    pub save: Vec<&'static str>,
}

impl RecommendedSteps {
    /// How many fixes were turned on or saved, each counted once.
    pub fn count(&self) -> usize {
        RECOMMENDED
            .iter()
            .filter(|r| self.set.contains(r) || self.save.contains(r))
            .count()
    }
}

/// What Use recommended has to do for each [`RECOMMENDED`] fix: turn on
/// those `is_on` says are off now, and save those `is_saved_on` says
/// `settings.cfg` doesn't hold as on. One both on now and saved on is left
/// as it is.
pub fn recommended_to_turn_on(
    is_on: impl Fn(&str) -> bool,
    is_saved_on: impl Fn(&str) -> bool,
) -> RecommendedSteps {
    RecommendedSteps {
        set: RECOMMENDED.iter().copied().filter(|r| !is_on(r)).collect(),
        save: RECOMMENDED
            .iter()
            .copied()
            .filter(|r| !is_saved_on(r))
            .collect(),
    }
}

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
#[path = "settings_tab_layout_tests.rs"]
mod layout;

#[cfg(test)]
#[path = "settings_tab_tests.rs"]
mod tests;
