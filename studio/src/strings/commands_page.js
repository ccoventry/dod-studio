// strings/commands_page.js: the app's text for the Commands page.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

// `title` and `what` are the page's own words for the command, shorter than the
// in-game list's (goldsrc-hooks/ui/Commands.txt). The game's and HLAE's own
// settings are at the end. `values` names a pick's
// values and `lines` its example lines, in commands_page_data.js's order;
// `dials` names each slider and what the number is, with `stock` and `range`
// where the default or the range needs more than a number. A line that only
// prints a list says it is for the console. `sample` says what a diagram makes
// up, since its places and sizes are otherwise the game's.
const PX = (v) => `${v} px`;
const TIMES = (v) => `${v}x`;
const DOWN = (v) => `${v} px from the top`;
const POV_1440P = 'in a POV demo, on a 1440p screen';
const PLACE_NOTE = 'The dashed box is where the game has it in a POV demo.';

const POV_PLAYER = 'The POV player is the recorder, or the player an HLTV demo watches in first person.';

const COMMANDS = {
  // Spectating
  ds_spec_match_pov: { title: "Match the player's own view", what: "Makes a spectated first-person view look like the player's own recording: the gun's animations, the crosshair, and the camera as they crouch, go prone or crawl." },
  ds_spec_skip_recorded_gun_resets: { title: "Skip the demo's gun resets", what: "With Match the player's own view on, the gun no longer snaps back to idle in the middle of a draw, shot or reload." },
  ds_spec_lock: { title: 'Stay on the player who died', what: "Keeps the camera on the player you're watching when they die. Without it, the game moves to the next player four seconds later.", note: "Studio turns this on itself when it captures an HLTV demo." },
  ds_spec_deathcam: { title: "Show the player's death cam", what: "When the player you're watching dies, shows the death cam their own recording shows, then their eyes again." },
  ds_spec_grenade_cam: {
    title: 'Ride a grenade', what: "Puts the view on a player's next grenade and keeps it there until it blows up, even while someone holds it.",
    lines: ["The player you're watching", 'Anyone', 'A player, by name or part of it', 'A player, by number', 'Back to your own view'],
    note: 'The view stays at the blast until you set 0. A POV demo needs dem_forcehltv 1, and the view waits where the demo leaves the grenade out.',
  },
  ds_spec_target: {
    title: 'Watch a player', what: 'Puts the camera on a player by their number, 1 to 32.',
    lines: ['Watch player 5', "List every player's number, in the console"],
    note: 'Works while a demo plays, so a config that runs before the demo is too early. When Studio captures an HLTV demo, it does this itself at every clip.',
  },
  ds_spec_hide_bars: {
    title: 'Hide the spectator bars', what: 'Takes away the two dark bars and everything on them while spectating.',
    compare: { top: 'Score and timer', bottom: "Player's name" }, sample: 'The words on the bars are samples.',
  },
  ds_spec_hud_below_bar: { title: 'HUD below the spectator bar', what: 'Puts the objectives, their timer, the kill feed and the minimap just below the spectator bar, where the game draws them over it.' },
  ds_spec_fix_chase_culling: { title: 'Chase cameras show everyone', what: 'The chase cameras draw the players and models around them. Without it, nearly everyone goes missing on some maps.' },
  ds_spec_fix_stuck_pitch: { title: 'Fix the view stuck level', what: 'First person looks up and down whatever demo played before. Without it, the view can stay level until the game restarts.' },
  ds_spec_hide_text: { title: "Hide the camera mode's name", what: 'Hides "Free Look" and the other camera names, and the green "Press DUCK for Spectator Menu".' },
  ds_spec_hide_hltv_messages: { title: 'Hide HLTV messages', what: 'Hides the messages the HLTV server puts on screen.' },
  ds_spec_show_player_info: {
    title: "Names over players' heads", what: "Shows a name, a health bar or both over every player, through walls too, except the one you're watching.",
    values: ['Off', 'Name', 'Health', 'Name and health'],
  },
  ds_spec_xray_show: {
    title: 'X-ray', what: "Players behind walls, crates and doors show through them as soft shapes in their team's colour.",
    values: ['Off', 'Through walls', 'And outlines'], note: 'The third choice also gives players in view a thin outline. A POV demo holds only the players its server sent, so not everyone may show.',
  },
  ds_spec_xray_allies_color: { title: "X-ray's colour for the Allies", what: 'Three numbers, 0 to 255 each: red, green and blue.', lines: ['Green, the default', 'Light blue'] },
  ds_spec_xray_axis_color: { title: "X-ray's colour for the Axis", what: 'Three numbers, 0 to 255 each: red, green and blue.', lines: ['Red, the default', 'Orange'] },

  // HUD
  ds_hud_hide_scoreboard: { title: 'Hide the scoreboard', what: "The recorder's TAB presses no longer put the scoreboard over the shot." },
  ds_hud_hide_crosshair: { title: 'Hide the crosshair', what: "Hides the crosshair and keeps it hidden, which the game's own crosshair setting can't do." },
  ds_hud_ignore_pov_map_keys: { title: "Ignore a POV demo's map keys", what: "The recorder's map key presses can't hide the crosshair and the flag row, in this demo or the ones after it." },
  ds_hud_hide_weapon_list: { title: 'Hide the weapon list', what: "Keeps the weapon list off screen while a demo plays, where the recorder's grenade key can still bring it up.", note: 'Works with hud_fastswitch 1.' },
  ds_hud_crosshair_scale: {
    title: 'Crosshair size', what: 'Draws the crosshair bigger, for movies at high resolutions, or smaller.',
    dials: { SCALE: { name: 'Size', value: TIMES, range: 'Above 0, up to 8' } },
    caption: { SCALE: (v) => (v === 1 ? "The game's own size." : `The dashed box is size 1. This crosshair is 27 px across there and ${Math.round(27 * v)} px at ${v}.`) },
    sample: 'The crosshair is a sample.',
    note: "A border that's part of the crosshair's picture grows with it. For a thin border at any size, use ds_hud_crosshair_outline_size.",
  },
  ds_hud_crosshair_pixel_perfect: { title: 'Pixel-perfect crosshair', what: 'Draws the crosshair at exactly its own pixels, where the game stretches and blends it a little.', note: 'Leave it off for the bold look that gl_spriteblend 0 gives.' },
  ds_hud_crosshair_follow_dynamic: { title: 'Moving POV crosshair', what: 'The red crosshair opens while the recorder runs, as it did when they played.', note: 'Works with the red crosshair, cl_xhair_style 0, and cl_dynamic_xhair 1.' },
  ds_hud_crosshair_outline_size: {
    title: 'Crosshair border', what: "Draws a border around the crosshair. It stays this thick whatever the crosshair's size.",
    dials: { SIZE: { name: 'Thickness', value: PX } },
    caption: { SIZE: (v) => (v === 0 ? 'No border.' : 'The border is outside the crosshair.') },
    sample: 'The crosshair is a sample, 27 px across.',
  },
  ds_hud_crosshair_outline_color: { title: "Crosshair border's colour", what: 'Three numbers, 0 to 255 each: red, green and blue. Shows once the border has a thickness.', lines: ['Black, the default', 'White'] },
  ds_hud_hide_command_menus: { title: 'Hide the command and voice menus', what: "Hides the menus the recorder opened: the command menu (X by default, built from commandmenu.txt) and the voice menus (C, V and B by default).", note: "While it's on, these menus don't show in live play either." },
  ds_hud_hide_mg_hint: { title: 'Hide the MG reload prompt', what: 'Hides the machine gun\'s "Deploy your machine gun to Reload!" prompt.' },
  ds_hud_hints_follow_ah: { title: 'Demo hints follow my _ah', what: "Lets your own _ah decide whether a demo shows its hint box, top left. With this on, _ah 0 hides it.", note: 'The game saves _ah and tells servers about it, so _ah 0 turns off hints in live play too.' },
  ds_hud_chat_move_up: {
    title: 'Move the chat', what: 'Draws the in-game chat this many pixels higher. A negative number draws it lower.',
    dials: { UP: { name: 'Up by', value: PX } },
    caption: { UP: () => 'The dashed box is about where the game has it.' },
    sample: 'The chat and its size are samples.',
  },
  ds_hud_hide_teammate_info: { title: "Hide teammates' name and health", what: "Hides the teammate's name and health under the crosshair." },
  ds_hud_hide_map_text: { title: "Hide the map's own text", what: 'Hides the text a map puts on screen itself, like mortar warnings and round results.' },
  ds_hud_hide_clan_text: { title: 'Hide clan-match text', what: 'Hides the warm-up and ready rules, Warmup Mode, the countdown and MATCH IS LIVE!' },
  ds_hud_hide_center_text: { title: "Hide the server's centre text", what: 'Hides what the server prints in the middle of the screen, like countdowns and notices.' },
  ds_hud_hide_plugin_text: { title: "Hide server plugins' messages", what: "Hides what server plugins put on screen: coloured messages, menus and votes. The map's own text stays." },
  ds_hud_deathmsg: {
    title: 'Kill feed', what: 'Shows more kills, moves the feed, and changes how it looks.',
    dials: {
      MAX: { name: 'Lines', value: (v) => `${v} lines` },
      OFFSET: { name: 'Height', value: DOWN, stock: '20 px from the top in a POV demo' },
      SCALE: { name: 'Icon size', value: TIMES },
      GAP: { name: 'Space', value: PX, stock: '5 px before the icon, none after it' },
      OUTLINE: { name: 'Border', value: PX },
      BACKGROUND: { name: 'Box', value: (v) => `${v} of 255` },
    },
    caption: {
      MAX: () => "The dashed box is the game's own four lines. Going from 4 to more swaps in a longer list, so the kills on screen go until new ones come.",
      OFFSET: () => 'The dashed box is where the game has it in a POV demo.',
      SCALE: () => "Bigger weapon icons. The names keep their own size.",
      GAP: () => "The space between each name and the icon. It works only with HD textures on and Studio's kill-feed icons built. The line also turns on the even layout, which it needs.",
      OUTLINE: () => 'A black border around every name.',
      BACKGROUND: () => 'A dark box behind each line. 0 is no box and 255 is solid black.',
    },
    sample: 'The names are samples.',
    lines: ["Back to the game's own height, which is lower while spectating", "Show only the recorder's kills and deaths, in a POV demo", 'Empty the feed now', 'List everything it can do, like fonts and changing one kill, in the console'],
  },
  ds_hud_objectives: {
    title: 'Objective icons', what: 'Makes the flag icons and their timer bigger, or moves them.',
    dials: {
      SCALE: { name: 'Size', value: TIMES },
      COUNT_SCALE: { name: 'Player count', value: TIMES, stock: 'The same as the icons' },
      OFFSET: { name: 'Icons down', value: DOWN, stock: `6 px from the top ${POV_1440P}` },
      XOFFSET: { name: 'Icons across', value: (v) => `${v} px from the left`, stock: `82 px from the left beside the timer, ${POV_1440P}` },
      TIMER: { name: 'Timer down', value: DOWN, stock: `2 px from the top ${POV_1440P}` },
    },
    caption: {
      SCALE: () => 'The icons, their player counts and the timer grow together.',
      COUNT_SCALE: () => 'Only the player count under a flag, like 1/2, whatever size the icons are.',
      OFFSET: () => PLACE_NOTE,
      XOFFSET: () => PLACE_NOTE,
      TIMER: () => PLACE_NOTE,
    },
    sample: "The flags, the timer's box and the text are samples.",
    lines: ['Back to the game\'s own size (default works for each of the others too)'],
  },
  ds_hud_overview_layout: { title: 'Place the overview map', what: 'Moves and resizes the small map or the full one: how far from the left and the top, then how wide and how tall, in pixels.', lines: ['A bigger small map, on a 1440p screen', 'The full map over the whole screen, at 1440p', "Back to the game's own places, from the next map load"] },
  ds_hud_overview_players: { title: 'Players on the overview map', what: 'Which players the overview map shows.', values: ["The game's own", 'Everyone', 'The other team', 'The watched player', 'Nobody'] },
  ds_hud_overview_team_marker: { title: "The watched player's icon", what: "Which camera icon marks the player you're watching on the overview map.", values: ["The game's own", "Their team's", 'None'] },
  ds_hud_overview_hide_speaker: { title: 'Hide speaker icons on the overview', what: 'Leaves the speaker icon off the players on the overview map.' },
  ds_hud_show_scope: { title: 'Show the sniper scope', what: "Shows the sniper scope while a demo plays. In a spectated view it's the watched player's rifle." },

  // View
  ds_view_follow_cl_bob: { title: 'Bob by your own cl_bob', what: 'The view and the gun bob by your own cl_bob settings, not the ones the demo was recorded with.' },
  ds_view_hide_headshot_red_screen: { title: 'Hide the red screen on head hits', what: 'The screen no longer flashes red when the player is hit in the head.' },
  ds_view_hide_screen_shake: { title: 'Hide screen shake', what: 'The screen no longer shakes from grenades going off nearby.' },
  ds_view_show_own_blood: { title: 'Own blood', what: "Shows the player's own blood when they're hit, which the game skips this close to the camera.", values: ["The game's own", 'A little', 'Most', 'Nearly all', 'All'], note: 'All is blocky up close.' },
  ds_view_gun_fov: { title: 'Gun field of view', what: "Draws the gun at its own field of view while the world keeps the view's. Lower is bigger.", values: ["The view's own", '70', '80', '90', '100', '110'], note: "Any number from 10 to 170 works. Far from the view's own, the muzzle flash and shells sit off the gun." },
  ds_view_fix_dark_sprites: { title: 'Fix dark sprites', what: 'With gl_spriteblend 0, the crosshair and other sprites no longer draw dark and dotted.', note: 'Set it before the first demo.' },

  // Players
  ds_player_change_name: { title: 'Rename a player', what: 'Changes a name everywhere it shows: the kill feed, the scoreboard and the chat.', lines: ['The recorder of a POV demo', 'A player by SteamID, in every demo', 'List the renames, in the console', 'Drop every rename'] },
  ds_player_hide_hand_signals: { title: 'Hide hand signals', what: "Players keep their ordinary pose instead of nodding, pointing or waving." },
  ds_player_fix_model_flicker: { title: 'Stop models flickering', what: 'Strafing players no longer flicker round for a frame.' },
  ds_player_overrides: { title: "Use Studio's sprays and crosshairs", what: "Sprays and crosshairs in demos follow Studio's Players table (Configuration > Players).", note: 'Studio sets this itself when it starts the game, from "Use in the game" by that table.' },
  ds_player_spray: { title: 'Pick your spray', what: "Makes a PNG from the game's logos folder your own spray for live play, from the next connect.", lines: ['Use logos\\myspray.png', 'List the PNGs, in the console', 'List what each player in the demo gets, in the console'] },

  // Map
  ds_map_clear_decals: { title: 'Clear every decal', what: 'Clears every bullet hole, blood splash and spray.', lines: ['Clear them now'] },
  ds_map_hide_asset: { title: 'Hide one sprite or model', what: "Stops the game drawing a sprite or a model, by its file path or its name in the game's hud.txt.", lines: ['Hide the bandage icon', "List what's hidden and what the HUD has drawn, in the console", 'Hide nothing again'] },
  ds_map_allow_shaders: { title: 'Allow map shaders', what: "Lets the engine draw a map's surfaces with its shaders while a demo plays.", note: '25th Anniversary game only. Needs gl_use_shaders 1 too.' },
  ds_map_weather: { title: 'Weather', what: 'Rain or snow on any map, or none.', values: ["The map's own", 'Rain', 'Snow', 'None'], note: 'Needs cl_particlefx 2. It falls only under open sky.' },
  ds_map_wind: { title: 'Wind', what: "Blows the rain, snow and smoke, by two numbers: how fast along the map's x and its y.", lines: ['A strong wind, so rain slants', 'Calm', "The map's own"] },
  ds_map_run_cfgs: { title: 'Run per-map configs', what: "Before a demo's map loads, runs dodstudio_maps\\all_maps.cfg and then dodstudio_maps\\<map>.cfg, for settings like brightness that differ by map.", note: 'Set it before the demo starts: Initial Commands run once the map has loaded.' },
  ds_map_apply_lighting: { title: 'Apply map light files', what: 'Relights the parts of a map that its dodstudio_maps\\<map>_light.txt lists.' },
  ds_map_reload_lighting: { title: 'Read the map light file again', what: "Reads the map's _light.txt again and applies it now, so you can try values without loading the demo again.", lines: ['Read it now'] },
  ds_map_fix_old_build: { title: 'Fix demos on an older map build', what: "For a demo recorded on an older build of its map: draws each wall, door and water where it belongs, and hides what today's map no longer has." },
  ds_map_fix_dark_first_load: { title: 'Fix the dark first demo', what: 'The first demo after the game starts no longer plays far too dark.', note: 'Pre-Anniversary game only. Set it before the demo starts.' },
  ds_map_relight_on_gamma: { title: 'Gamma changes relight the map', what: 'A brightness, gamma or lightgamma change relights the map at once, so the world matches the players.', note: 'Pre-Anniversary game only.' },
  ds_map_fix_forcehltv_models: { title: 'Map models with dem_forcehltv', what: "A POV demo played as HLTV draws the map's own models, like sandbags and banisters, which the game leaves out there.", note: 'Turning it off takes effect from the next map.' },

  // Sound
  ds_sound_mute_voice_commands: { title: 'Mute voice commands', what: 'Silences "Fire in the hole!" and the other voice commands.' },
  ds_sound_mute_victory_music: { title: 'Mute the round-win music', what: 'Silences the music the map plays when a team wins the round.' },
  ds_sound_mute_flag_capture: { title: 'Mute capture announcements', what: "Silences the map's announcements when a flag or an objective is taken." },
  ds_sound_restore_gunshots: { title: 'Play gunshots a demo left out', what: 'Plays the gunshots a demo fired but holds no sound for.' },
  ds_sound_headshot_farther: { title: 'Hear headshots farther away', what: "A headshot's sound carries twice as far." },
  ds_sound_headshot_pov_farther: { title: 'Farther headshots: POV player only', what: 'With Hear headshots farther away on, only the headshots the POV player makes carry farther.', note: POV_PLAYER },
  ds_sound_headshot_louder: { title: 'Louder headshots', what: "Plays a louder copy of the headshot sound, which Studio makes from the game's own.", values: ["The game's own", 'A little louder', 'Louder', 'Loudest'], note: 'Loudest crackles a little. Studio has to start the game for the copies to be there.' },
  ds_sound_headshot_pov_louder: { title: 'Louder headshots: POV player only', what: 'With Louder headshots on, only the headshots the POV player makes play louder.', note: POV_PLAYER },

  // HD textures
  ds_hd_enabled: { title: 'HD textures', what: "Uses the HD textures you've built or downloaded.", defaultText: "On if the game has HD textures, off if it doesn't, unless you changed it in the game's Settings tab", note: "Walls, detail and sky change from the next map, so in Initial Commands it misses a batch's first demo. Models and sprites already loaded change after a restart." },
  ds_hd_style: { title: 'HD style', what: 'Which HD style to use, by name. The HD Textures page lists the ones you have.', lines: ['The default style'], note: 'Changes at the same times as HD textures.' },

  // The game and HLAE
  mirv_fov: {
    title: 'Field of view', what: "HLAE's setting for how wide the view is. Higher shows more and makes everything smaller.",
    values: ['90', '100', '110'], defaultText: "The game's own, 90",
    lines: ["Back to the game's own", 'Let a sniper scope zoom in while it is set'], note: "While it's set, even to 90, a sniper scope doesn't zoom in unless you add the handleZoom line above. Any number from 1 to 179 works.",
  },
  hud_draw: { title: 'Draw the HUD', what: "The game's switch for the whole HUD: crosshair, kill feed, ammo, chat and the rest.", note: 'Off still leaves the scoreboard, the spectator bars, the overview map, the hint box and the command menu.' },
  r_drawviewmodel: { title: 'Draw the gun', what: "The game's switch for the gun in first person." },
  r_decals: {
    title: 'Decals kept on walls', what: 'How many bullet holes, blood splashes and sprays stay before new ones replace the oldest.',
    values: ['Clean clips', '1024', '4096'], defaultText: '4096, until a demo loads and sets it to mp_decals: 300 unless you changed it',
    note: "0 keeps none. Loading a demo undoes a config's value, so use Initial Commands. With Flush Decals Between Clips on, Studio sends your config's value again, or 256. Lowering it doesn't clear what's on the walls already; ds_map_clear_decals does.",
  },
  mirv_movie_sound_volume: {
    title: 'Capture volume', what: 'How loud the sound HLAE captures with a clip is, from 0 to 1.',
    values: ['Quieter', "HLAE's own", 'Full'], defaultText: "0.4, HLAE's own", note: "About 0.25 keeps gunfire from clipping. It doesn't change clips OBS captures.",
  },
};

export const COMMANDS_PAGE_STRINGS = {
  // ── commands_page.js: the Commands page (#1325) ─────────────────────────
  COMMANDS_PAGE: {
    LIST_TITLE: 'Commands',
    SEARCH_PLACEHOLDER: 'Search',
    SEARCH_LABEL: 'Search commands',
    NO_MATCH: 'No command matches that.',
    GROUPS: {
      SPECTATING: 'Spectating',
      HUD: 'HUD',
      VIEW: 'View',
      PLAYERS: 'Players',
      MAP: 'Map',
      SOUND: 'Sound',
      HD: 'HD textures',
      PLAIN: 'The game and HLAE',
    },
    // The tag beside each command in the list.
    KINDS: { onoff: 'on/off', pick: 'pick one', dial: 'slider', lines: 'type it' },
    WORKS: {
      POV: 'POV demos',
      POV_LIVE: 'POV demos and live play',
      HLTV: 'HLTV demos',
      BOTH: 'POV and HLTV demos',
      HLTV_LIVE: 'HLTV demos and live play',
      SPEC: 'Spectating, in a demo or live',
      ALL: 'POV demos, HLTV demos and live play',
    },
    OFF: 'Off',
    ON: 'On',
    // The tag on a diagram: what part of the screen it shows.
    DIAGRAM: {
      WHOLE: 'Diagram: a 1440p screen',
      TOP_RIGHT: 'Diagram: the top right of a 1440p screen',
      TOP_LEFT: 'Diagram: the top left of a 1440p screen',
      BOTTOM_LEFT: 'Diagram: the bottom left of a 1440p screen',
    },
    COMPARE_LABEL: 'Compare off and on',
    COMPARE_HINT: 'Drag across the picture to compare.',
    compareValue: (percent) => `Off on the left ${percent}% of the picture`,
    pictureLabel: (title, value) => `Diagram: ${title}, ${value}`,
    EXAMPLES_TITLE: 'Lines to copy',
    COPY: 'Copy',
    copied: (line) => `Copied: ${line}`,
    COPY_FAILED: "Couldn't copy. Select the line and press Ctrl+C.",
    copyFailedLog: (line, err) => `[commands] Copying "${line}" failed: ${err}`,
    PASTE_ANYWHERE: "Nothing is set or saved here. Paste the line into the game's console, a config, or Initial or Scheduled Commands.",
    PASTE_ORDER: 'In a batch, Initial Commands run after your configs, so a line there wins.',
    PASTE_NOT_SCHEDULED: "Nothing is set or saved here. Paste the line into the game's console, a config, or Initial Commands. Studio refuses it in Scheduled Commands.",
    PASTE_CONSOLE_ONLY: "Nothing is set or saved here. Type the line in the game's console: Studio refuses it in Initial and Scheduled Commands.",
    DEFAULT_LABEL: 'Default',
    RANGE_LABEL: 'Range',
    WORKS_LABEL: 'Works in',
    NOTE_LABEL: 'Good to know',
    defaultOnOff: (value) => `${value}, ${value === '1' ? 'on' : 'off'}`,
    defaultPick: (value, name) => `${value}, ${name.charAt(0).toLowerCase()}${name.slice(1)}`,
    range: (min, max) => `${min} to ${max}`,
    COMMANDS,
  },
};
