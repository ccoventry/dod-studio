// commands_page_data.js
// What the Commands page (#1325) shows for each `ds_` command that changes how
// a clip looks or sounds: its group, its default, and the values, sliders or
// example lines it offers. The words are strings/commands_page.js's, by the
// same names, and commands_page.test.js holds both to the hook's own list
// (goldsrc-hooks/ui/Commands.txt) and defaults (cvar_defaults.tsv). The last
// group is the game's and HLAE's own settings movie makers change most.
//
// `kind` says how a command is tried on the page:
//   onoff   0 or 1
//   pick    one of a few values
//   dial    one or more numbers, each on a slider that redraws its diagram
//   lines   example lines only (names, colours, subcommands)

/** Off or on. `def` is the hook's default, and the page starts on the other. */
const onOff = (name, def = '0', more = {}) => ({ name, kind: 'onoff', def, values: ['0', '1'], ...more });
const pick = (name, values, more = {}) => ({ name, kind: 'pick', def: '0', values, ...more });
const lines = (name, examples, more = {}) => ({ name, kind: 'lines', def: null, lines: examples, ...more });

/** One slider. `stock` is where the game has it (null when no one number says
 *  it), which the page shows as its default and the diagram marks; `start` is
 *  where the page opens, and `line` the console line for a value. `min` and
 *  `max` are the slider's ends; `limits` gives the hook's own where it takes
 *  more than that. */
const dial = (key, range, line) => ({ key, ...range, line });
const setting = (name) => (v) => `${name} ${v}`;
const deathmsg = (sub) => (v) => `ds_hud_deathmsg ${sub} ${v}`;
const objectives = (sub) => (v) => `ds_hud_objectives ${sub} ${v}`;

/** The groups and their order are Commands.txt's, less the last. */
export const COMMAND_GROUPS = [
  {
    key: 'SPECTATING',
    commands: [
      onOff('ds_spec_match_pov', '0', { works: 'HLTV' }),
      onOff('ds_spec_skip_recorded_gun_resets', '1', { works: 'HLTV' }),
      onOff('ds_spec_lock', '0', { works: 'HLTV' }),
      onOff('ds_spec_deathcam', '0', { works: 'HLTV' }),
      lines('ds_spec_grenade_cam', ['ds_spec_grenade_cam 1', 'ds_spec_grenade_cam 2', 'ds_spec_grenade_cam m00cat', 'ds_spec_grenade_cam #5', 'ds_spec_grenade_cam 0'], { def: '0', works: 'HLTV' }),
      lines('ds_spec_target', ['ds_spec_target 5', 'ds_hud_deathmsg players'], { works: 'HLTV' }),
      onOff('ds_spec_hide_bars', '0', { works: 'SPEC', compare: true }),
      onOff('ds_spec_hud_below_bar', '0', { works: 'SPEC' }),
      onOff('ds_spec_fix_chase_culling', '1', { works: 'HLTV' }),
      onOff('ds_spec_fix_stuck_pitch', '1', { works: 'HLTV' }),
      onOff('ds_spec_hide_text', '0', { works: 'ALL' }),
      onOff('ds_spec_hide_hltv_messages', '0', { works: 'HLTV' }),
      pick('ds_spec_show_player_info', ['0', '1', '2', '3'], { works: 'HLTV' }),
      pick('ds_spec_xray_show', ['0', '1', '2'], { works: 'BOTH' }),
      lines('ds_spec_xray_allies_color', ['ds_spec_xray_allies_color "60 190 60"', 'ds_spec_xray_allies_color "80 160 255"'], { def: '60 190 60', works: 'BOTH' }),
      lines('ds_spec_xray_axis_color', ['ds_spec_xray_axis_color "205 50 50"', 'ds_spec_xray_axis_color "255 170 0"'], { def: '205 50 50', works: 'BOTH' }),
    ],
  },
  {
    key: 'HUD',
    commands: [
      onOff('ds_hud_hide_scoreboard', '0', { works: 'POV' }),
      onOff('ds_hud_hide_crosshair'),
      onOff('ds_hud_ignore_pov_map_keys', '0', { works: 'POV' }),
      onOff('ds_hud_hide_weapon_list'),
      {
        name: 'ds_hud_crosshair_scale', kind: 'dial', def: '1', works: 'ALL',
        dials: [dial('SCALE', { min: 0.5, max: 8, step: 0.5, stock: 1, start: 3, limits: [0, 8] }, setting('ds_hud_crosshair_scale'))],
      },
      onOff('ds_hud_crosshair_pixel_perfect'),
      onOff('ds_hud_crosshair_follow_dynamic', '0', { works: 'POV' }),
      {
        name: 'ds_hud_crosshair_outline_size', kind: 'dial', def: '0', works: 'ALL',
        dials: [dial('SIZE', { min: 0, max: 8, step: 1, stock: 0, start: 2 }, setting('ds_hud_crosshair_outline_size'))],
      },
      lines('ds_hud_crosshair_outline_color', ['ds_hud_crosshair_outline_color "0 0 0"', 'ds_hud_crosshair_outline_color "255 255 255"'], { def: '0 0 0', works: 'ALL' }),
      onOff('ds_hud_hide_command_menus', '0', { works: 'POV' }),
      onOff('ds_hud_hide_mg_hint'),
      onOff('ds_hud_hints_follow_ah'),
      {
        name: 'ds_hud_chat_move_up', kind: 'dial', def: '0', works: 'ALL',
        dials: [dial('UP', { min: -100, max: 600, step: 20, stock: 0, start: 200, limits: [-4096, 4096] }, setting('ds_hud_chat_move_up'))],
      },
      onOff('ds_hud_hide_teammate_info', '0', { works: 'POV_LIVE' }),
      onOff('ds_hud_hide_map_text'),
      onOff('ds_hud_hide_clan_text'),
      onOff('ds_hud_hide_center_text'),
      onOff('ds_hud_hide_plugin_text'),
      {
        name: 'ds_hud_deathmsg', kind: 'dial', def: null,
        dials: [
          dial('MAX', { min: 4, max: 15, step: 1, stock: 4, start: 8, limits: [4, 127] }, deathmsg('max')),
          dial('OFFSET', { min: 0, max: 480, step: 10, stock: 20, start: 200, limits: [-4096, 4096] }, deathmsg('offset')),
          dial('SCALE', { min: 1, max: 8, step: 0.5, stock: 1, start: 2 }, deathmsg('scale')),
          dial('GAP', { min: 0, max: 64, step: 2, stock: null, start: 16 }, (v) => `ds_hud_deathmsg layout even; ds_hud_deathmsg gap ${v}`),
          dial('OUTLINE', { min: 0, max: 4, step: 1, stock: 0, start: 2 }, deathmsg('outline')),
          dial('BACKGROUND', { min: 0, max: 255, step: 5, stock: 0, start: 150 }, // 0 draws no box but still keeps the feed off the edge; `default` is the game's own.
            (v) => `ds_hud_deathmsg background ${v === 0 ? 'default' : v}`),
        ],
        lines: ['ds_hud_deathmsg offset default', 'ds_hud_deathmsg block !self', 'ds_hud_deathmsg clear', 'ds_hud_deathmsg'],
      },
      {
        name: 'ds_hud_objectives', kind: 'dial', def: null,
        dials: [
          dial('SCALE', { min: 1, max: 8, step: 0.5, stock: 1, start: 2 }, objectives('scale')),
          dial('COUNT_SCALE', { min: 1, max: 8, step: 0.5, stock: null, start: 3 }, objectives('count_scale')),
          dial('OFFSET', { min: 0, max: 480, step: 10, stock: 6, start: 200, limits: [-4096, 4096] }, objectives('offset')),
          dial('XOFFSET', { min: 0, max: 800, step: 10, stock: 82, start: 400, limits: [-4096, 4096] }, objectives('xoffset')),
          dial('TIMER', { min: 0, max: 480, step: 10, stock: 2, start: 200, limits: [-4096, 4096] }, objectives('timer')),
        ],
        lines: ['ds_hud_objectives scale default'],
      },
      lines('ds_hud_overview_layout', ['ds_hud_overview_layout mini 1400 6 1152 648', 'ds_hud_overview_layout full 0 0 2560 1440', 'ds_hud_overview_layout default'], { works: 'HLTV_LIVE' }),
      pick('ds_hud_overview_players', ['0', '1', '2', '3', '4'], { works: 'HLTV' }),
      pick('ds_hud_overview_team_marker', ['0', '1', '2'], { works: 'HLTV' }),
      onOff('ds_hud_overview_hide_speaker', '0', { works: 'HLTV' }),
      onOff('ds_hud_show_scope', '0', { works: 'BOTH' }),
    ],
  },
  {
    key: 'VIEW',
    commands: [
      onOff('ds_view_follow_cl_bob', '0', { works: 'POV' }),
      onOff('ds_view_hide_headshot_red_screen', '0', { works: 'POV_LIVE' }),
      onOff('ds_view_hide_screen_shake', '0', { works: 'POV_LIVE' }),
      pick('ds_view_show_own_blood', ['0', '1', '2', '3', '4'], { works: 'POV_LIVE' }),
      pick('ds_view_gun_fov', ['0', '70', '80', '90', '100', '110'], { works: 'ALL' }),
      onOff('ds_view_fix_dark_sprites', '1'),
    ],
  },
  {
    key: 'PLAYERS',
    commands: [
      lines('ds_player_change_name', ['ds_player_change_name add id self to "New name"', 'ds_player_change_name add id STEAM_0:1:5550002 to "New name"', 'ds_player_change_name list', 'ds_player_change_name clear']),
      onOff('ds_player_hide_hand_signals'),
      onOff('ds_player_fix_model_flicker', '1', { works: 'HLTV' }),
      onOff('ds_player_overrides'),
      lines('ds_player_spray', ['ds_player_spray myspray', 'ds_player_spray', 'ds_player_spray players']),
    ],
  },
  {
    key: 'MAP',
    commands: [
      lines('ds_map_clear_decals', ['ds_map_clear_decals']),
      lines('ds_map_hide_asset', ['ds_map_hide_asset add icon_bandage', 'ds_map_hide_asset list', 'ds_map_hide_asset clear']),
      onOff('ds_map_allow_shaders'),
      pick('ds_map_weather', ['0', '1', '2', '3']),
      lines('ds_map_wind', ['ds_map_wind "1500 0"', 'ds_map_wind "0 0"', 'ds_map_wind 0'], { def: '0' }),
      onOff('ds_map_run_cfgs', '1'),
      onOff('ds_map_apply_lighting', '1'),
      lines('ds_map_reload_lighting', ['ds_map_reload_lighting']),
      onOff('ds_map_fix_old_build', '1'),
      onOff('ds_map_fix_dark_first_load', '1'),
      onOff('ds_map_relight_on_gamma', '1'),
      onOff('ds_map_fix_forcehltv_models', '1'),
    ],
  },
  {
    key: 'SOUND',
    commands: [
      onOff('ds_sound_mute_voice_commands'),
      onOff('ds_sound_mute_victory_music'),
      onOff('ds_sound_mute_flag_capture'),
      onOff('ds_sound_restore_gunshots', '0', { works: 'BOTH' }),
      onOff('ds_sound_headshot_farther'),
      onOff('ds_sound_headshot_pov_farther'),
      pick('ds_sound_headshot_louder', ['0', '1', '2', '3']),
      onOff('ds_sound_headshot_pov_louder'),
    ],
  },
  {
    key: 'HD',
    commands: [
      // Its default depends on the install (cvar_defaults.tsv leaves it out).
      onOff('ds_hd_enabled', null),
      lines('ds_hd_style', ['ds_hd_style ultrasharp'], { def: 'ultrasharp' }),
    ],
  },
  {
    key: 'PLAIN',
    commands: [
      pick('mirv_fov', ['90', '100', '110'], { def: '90', lines: ['mirv_fov default', 'mirv_fov handleZoom enabled 1'] }),
      onOff('hud_draw', '1'),
      onOff('r_drawviewmodel', '1'),
      pick('r_decals', ['256', '1024', '4096'], { def: '4096' }),
      pick('mirv_movie_sound_volume', ['0.25', '0.4', '1'], { def: '0.4' }),
    ],
  },
];

/** Where the game has what one slider of `name` changes. */
export const stockOf = (name, key) => COMMAND_GROUPS.flatMap((group) => group.commands)
  .find((command) => command.name === name).dials.find((d) => d.key === key).stock;
