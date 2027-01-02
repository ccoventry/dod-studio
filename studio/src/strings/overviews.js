// strings/overviews.js: the app's text for the Overviews page.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';

export const OVERVIEWS_STRINGS = {
  // ── overviews_pane.js: the Overviews page (#371) ────────────────────────
  OVERVIEWS: {
    MAPS_TITLE: 'Maps',
    saveFailed: (err) => `Could not save the overview edits: ${err}`,
    resetFailed: (err) => `Could not reset the overview edits: ${err}`,
    INSTALL_LABEL: 'Half-Life install',
    FILTER_PLACEHOLDER: 'Filter maps',
    NO_INSTALLS: 'No Half-Life install with Day of Defeat was found. Set the Half-Life Executable in Configuration → Paths.',
    NO_MAP_TITLE: 'Pick a map',
    EMPTY_HINT: 'Pick a map on the left. Its overview is made from the map itself: every floor a player can reach from the spawns.',
    MODE_AREA: 'Colour area',
    MODE_AREA_TIP: 'Click an area to give it the chosen colour. Pieces you coloured on their own keep theirs; hold Shift to paint over them too',
    MODE_FACE: 'Colour piece',
    MODE_FACE_TIP: 'Click to colour one piece of floor only',
    MODE_HIDE: 'Hide area',
    MODE_HIDE_TIP: 'Click an area to hide it, or click where it was to show it again',
    MODE_LABEL: 'Add label',
    MODE_LABEL_TIP: 'Click to put a text label there',
    UNDO_BUTTON: 'Undo',
    UNDO_TIP: 'Undo (Ctrl+Z)',
    EDIT_TITLE: 'Edit',
    COLOUR_TITLE: 'Colour',
    THEME_LABEL: 'Theme',
    // overview_themes.js, by id.
    THEMES: { colours: 'Colour-coded', grey: 'Flat grey', classic: 'Classic war map', gridpaper: 'Grid paper' },
    CUSTOM_COLOUR_LABEL: 'Other colour',
    CLEAR_COLOUR_BUTTON: 'Original colour',
    CLEAR_COLOUR_TIP: 'Pick this, then click an area to put its own colour back',
    SHOW_HEADING: 'Show',
    SHOW_FLAGS: 'Flags',
    SHOW_FLAG_NAMES: 'Flag names',
    SHOW_CAP_ZONES: 'Capture zones',
    SHOW_BREAKABLES: 'Breakable floors',
    SHOW_SLOPES: 'Slopes you slide on',
    SHOW_FLAG_ICONS: 'Flag icons',
    PREVIEW_TITLE: 'While editing (not saved)',
    HOVER_PREVIEW: 'Highlight what a click changes',
    HOVER_TIP: 'Light up what a click would change before you click',
    RECENT_LABEL: 'Recent',
    RECENT_NONE: 'Colours you use show here',
    PICK_TIP: 'Pick a colour from the map: click a floor to take its colour (then back to the tool you had). Or hold Ctrl and click',
    SHOW_AREAS: 'Show areas',
    SHOW_AREAS_TIP: 'Outline every area. Hold Alt to outline every floor piece instead',
    SHOW_PIECES: 'Show pieces',
    SHOW_PIECES_TIP: 'Outline every floor piece. Hold Alt to outline every area instead',
    ZOOM_OUT_TIP: 'Zoom out (or scroll)',
    ZOOM_IN_TIP: 'Zoom in (or scroll)',
    ZOOM_FIT_TIP: 'Show the whole map. Scroll to zoom; drag with the right or middle button, or hold Space, to move about',
    FLAG_SCREEN_LABEL: 'Flag icons as seen at',
    flagScreen: (height, yours) => `${height}p${yours ? ' (your game)' : ''}`,
    FLAG_RESET_TIP: 'Put the name back under the flag',
    SHOW_SPAWNS: 'Spawn points',
    SHOW_SPAWN_NAMES: 'Spawn names',
    SHOW_SPAWN_PROTECTION: 'Spawn protection',
    SPAWN_NAMES_TITLE: 'Spawn names',
    SPAWN_NAME_TIP: 'Type a name for this spawn. Drag the name on the map to move it',
    spawnResetTip: (name) => `Back to "${name}", under its spawn`,
    NO_SPAWN_NAMES: 'No spawn names on this map: one goes under each group of four or more spawns.',
    SHOW_TITLE: 'Map title',
    SHOW_TITLE_TIP: "The map's name on a card, top right. Drag it on the map to move it",
    TITLE_RESET_TIP: 'Put the title back in the top right',
    // #580: who made the map, on the title card's second line.
    CREDIT_TIP: "Who made the map, on the title card's second line. Found in the map's .txt or the map itself: type over it, or clear it for none",
    CREDIT_PLACEHOLDER: 'Credit (none)',
    CREDIT_RESET_TIP: 'Back to the credit found with the map',
    SP_TITLE: 'Spawn protection',
    SP_FILL: 'Fill',
    SP_FILL_TINT: 'Tint',
    SP_FILL_HATCH: 'Hatching',
    SP_LINE: 'Line',
    SP_LINE_TEAM: 'Team colour',
    SP_LINE_HAZARD: 'Hazard stripes',
    SP_NONE: 'None',
    SP_ALLIES: 'Allies',
    SP_AXIS: 'Axis',
    SP_STRIPES: 'Stripes',
    SP_RESET: 'Default look',
    SHOW_STAIRS: 'Stairs in white',
    SHOW_WATER: 'Water',
    FLAGS_TITLE: 'Flag names',
    NO_FLAGS: 'This map has no flags.',
    LABELS_TITLE: 'Labels',
    LABELS_HINT: 'Click Add label, then click the map where it goes. Drag a label to move it.',
    NEW_LABEL_TEXT: 'Label',
    LABEL_SIZE_TITLE: 'Text size',
    DELETE_LABEL: 'Delete',
    SAVE_TITLE: 'Save for the game',
    FORMAT_LABEL: 'Image',
    FORMAT_TGA: 'TGA: full colour, smooth edges',
    FORMAT_BMP: "BMP: 256 colours, like the game's own",
    HD_LABEL: 'Also save a high-quality copy',
    HD_HINT: "The high-quality copy is <map>_hd.tga at 4096x3072, saved in dod_addon/overviews. The game alone shows at most 1024x768; with DoD Studio's in-game hook it uses this copy instead.",
    SAVE_BUTTON: 'Save overview',
    RESET_BUTTON: 'Start over',
    resetConfirm: (map) => `Throw away every change made to ${map}'s overview here? The saved overview files are not touched.`,
    BUILDING: 'Working out where players can go...',
    editsNotOpened: (map, err) => `${map} wasn't opened, so its earlier edits stay as they are: ${err}`,
    editsSetAside: (map, path, fromSave) => `Your latest edits for ${map} can't be read, perhaps after a crash or a power cut, and are kept as ${path}. ${fromSave ? 'The ones from its last saved overview are shown instead.' : 'The map starts without edits.'}`,
    // overview_fit.js: edits that fit nothing on the map as it is now.
    keptAside: ({ areas, faces, flagNames }) => {
      const parts = [];
      if (areas) parts.push(`${areas} area colour${areas === 1 ? '' : 's'}`);
      if (faces) parts.push(`${faces} piece colour${faces === 1 ? '' : 's'} (the map file has changed since)`);
      if (flagNames) parts.push(`${flagNames} flag name${flagNames === 1 ? '' : 's'}`);
      return `Some earlier edits don't fit this map any more and are kept aside: ${parts.join(', ')}.`;
    },
    building: (map, fraction) => `${map}: working out where players can go... ${Math.round(fraction * 100)}%`,
    // Its two steps (#958): drawing and writing each takes a moment.
    SAVING: 'Saving the overview…',
    SAVING_HD: 'Saving the high-quality copy…',
    // Where Save put things, short; the full paths are the line's tooltip.
    // `game` is the Game Folder setting (`dod`, or e.g. `dod_movies`).
    saved: (hd, game = 'dod') => (hd
      ? `Saved the overview in ${game}/overviews, and the high-quality copy and your edits in ${game}_addon/overviews.`
      : `Saved the overview in ${game}/overviews, and your edits in ${game}_addon/overviews.`),
    // Any file a save replaced or removed that wasn't DoD Studio's last save
    // (the player's own, one put there later, one of ours edited since), in
    // the dodstudio_backup of the folder it was in; the tooltip says where.
    backedUp: (n) => `Kept ${counted(n, 'file', 'files')} that ${plural(n, "wasn't", "weren't")} DoD Studio's last save in dodstudio_backup first (hover for where).`,
    savedPaths: (paths, kept = []) => (kept.length
      ? `Saved:\n${paths.join('\n')}\n\nKept first:\n${kept.join('\n')}`
      : `Saved:\n${paths.join('\n')}`),
    savedToast: (map) => `${map} overview saved.`,
    BADGE_HAS_OVERVIEW: 'has one',
    BADGE_HAS_OVERVIEW_TIP: 'The game already has an overview for this map',
    BADGE_OURS: 'saved',
    BADGE_OURS_TIP: 'The game has an overview for this map saved from this page',
    BADGE_EDITED: 'edited',
    BADGE_EDITED_TIP: 'You have changes for this map here',
    footer: (map, areas, faces) => `${map}: ${counted(areas, 'area', 'areas')}, ${faces} floor ${plural(faces, 'piece', 'pieces')}`,
  },
};
