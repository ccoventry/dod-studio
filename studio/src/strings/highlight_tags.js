// strings/highlight_tags.js: the app's text for the tags on a highlight's card (highlight_tags.js).
// Part of the STRINGS catalog that ../strings.js assembles (#604).

const SIZE_WORDS = { 2: 'double', 3: 'triple' };
const NUMBER_WORDS = { 2: 'two', 3: 'three' };
const numberWord = (n) => NUMBER_WORDS[n] || String(n);
const multiKillName = (n) => (SIZE_WORDS[n] ? `${SIZE_WORDS[n]} kill` : `${n}K in one shot`);
const sentenceCase = (text) => text.charAt(0).toUpperCase() + text.slice(1);

export const HIGHLIGHT_TAGS_STRINGS = {
  HIGHLIGHT_TAGS: {
    LIST_LABEL: 'Tags',
    // Settings' box for each tag, by id (highlight_tag_picker.js).
    PICKER: {
      multi_kill: { label: 'Double and triple kills', title: 'One bullet or one rocket killed two or more players.' },
      grenade_multi_kill: { label: 'Grenade doubles', title: 'One grenade killed two or more players.' },
      fast: { label: 'Fast kills', title: 'Kills right after each other, such as Fast 3K.' },
      headshots: { label: 'Headshots', title: 'How many of the kills were headshots, such as 2 HS.' },
      wallshot: { label: 'Wallshot', title: 'A kill through a wall, a floor or a closed door.' },
      corner_shot: { label: 'Corner shot', title: 'A kill through the edge of a wall, a door frame or a window sill.' },
      noscope: { label: 'Noscope', title: 'A sniper rifle kill without the scope.' },
      flick: { label: 'Flick (WIP)', title: 'Work in progress: a kill with a rifle or a sniper rifle right after a really fast mouse movement. It can still be wrong or missing.' },
      snipe: { label: 'Snipes', title: 'One bullet from an automatic or a pistol, from a distance, such as BAR snipe.' },
      grenade: { label: 'Grenade', title: 'A kill with a grenade.' },
      melee: { label: 'Melee', title: 'A kill with a knife, spade, bayonet or rifle butt.' },
      pistol: { label: 'Pistol', title: 'A kill with a pistol.' },
      cap_out: { label: 'Cap out', title: 'A kill just before the player\'s team took the last flag it needed.' },
      saved_last_flag: { label: 'Saved the last flag (WIP)', title: 'Work in progress: a kill near the only flag the enemy still needed, which the enemy then didn\'t get. It can still be wrong or missing.' },
      cleared_flag: { label: 'Cleared the flag', title: 'A kill that stopped a flag from being captured.' },
    },
    pickedLog: (label, shown) => `Highlight tags: ${label} is ${shown ? 'shown on the cards again' : 'off the cards'}.`,
    counted: (label, count) => `${label} ×${count}`,
    multiKill: (n) => sentenceCase(multiKillName(n)),
    multiKillTitle: (n) => `One bullet (or one rocket) killed ${numberWord(n)} players: the demo has their deaths at the same moment. An automatic weapon gets it only when the demo shows a single round leaving its clip, since it can fire twice almost at once.`,
    grenadeMultiKill: (n) => (SIZE_WORDS[n] ? `Grenade ${SIZE_WORDS[n]}` : `Grenade ${n}K`),
    grenadeMultiKillTitle: (n) => `One grenade killed ${numberWord(n)} players.`,
    WALLSHOT: 'Wallshot',
    WALLSHOT_TITLE: 'The bullet went through a wall, a floor or a closed door before it killed. Told from the bullet holes in the demo and from its map, so the game needs that map when the demo is scanned. Windows and see-through railings don\'t count.',
    CORNER_SHOT: 'Corner shot',
    CORNER_SHOT_TITLE: 'The bullet went through the edge of a wall, a door frame or a window sill before it killed. Told the same way as a wallshot, so the game needs the demo\'s map when it is scanned.',
    NOSCOPE: 'Noscope',
    NOSCOPE_TITLE: 'A kill with a sniper rifle without looking through its scope. The demo only says this for the player who recorded it.',
    FLICK: 'Flick (WIP)',
    FLICK_TITLE: 'Work in progress: this tag can still be wrong or missing. A kill with a rifle or a sniper rifle right after the mouse moved to the target really fast, in one motion. The demo only says this for the player who recorded it.',
    // The short names players use.
    snipe: (weapon) => `${weapon === 'STG44' ? 'STG' : weapon} snipe`,
    snipeTitle: (weapon, seconds, metres) => `One bullet from the ${weapon} made this kill from ${metres} m or more: the gun fired nothing else for ${seconds} s before and after. The demo only says this for the player who recorded it.`,
    fast: (n) => `Fast ${n}K`,
    fastTitle: (n, seconds) => `${n} kills in quick succession, each at most ${seconds} s after the one before, with any weapon.`,
    headshots: (n) => `${n} HS`,
    headshotsTitle: (unknown) => 'Headshots among the kills in the Kill Range, told from the helmet that flies off in the demo.'
      + (unknown > 0
        ? ` For ${unknown} more of the kills the demo can't say: two kills on one frame, a British victim, whose helmet may not pop, or in an HLTV demo any kill with no helmet seen, since HLTV demos lose about half of them.`
        : ''),
    GRENADE: 'Grenade',
    GRENADE_TITLE: 'A kill with a grenade.',
    MELEE: 'Melee',
    MELEE_TITLE: 'A kill with a knife, spade, bayonet or rifle butt.',
    PISTOL: 'Pistol',
    PISTOL_TITLE: 'A kill with a pistol.',
    // #1132: the big moments at the flags (flag_tags.js).
    FLAG_LABELS: {
      cap_out: 'Cap out',
      saved_last_flag: 'Saved the last flag (WIP)',
      cleared_flag: 'Cleared the flag',
    },
    FLAG_TITLES: {
      cap_out: 'The player\'s team took the last flag it needed and won the round within 15 s after this kill. The player was one of those who took it, or the victim fell near it.',
      saved_last_flag: 'Work in progress: this tag can still be wrong or missing. The enemy held every other flag when this kill was made right by the last one, and didn\'t get it in the 20 s after, or the demo ended first. A flag the demo never shows anyone taking can\'t be placed, so its kills go without.',
      cleared_flag: 'This kill stopped a timed capture: one of the cappers died and the capture bar went away within about a second. Told from the timing, so once in a while a kill elsewhere gets it.',
    },
  },
};
