// commands_page_pictures.js
// The Commands page's diagrams (#1325), as plain lists of SVG shapes that
// commands_page.js turns into elements. Each shows a 2560x1440 screen or a
// corner of it, in the screen's own pixels, so a size or a place is drawn to
// scale. What the game's docs don't give (the crosshair, the names, the
// flags' pictures, the timer's height, the chat) is a sample, and each command's `sample`
// (strings/commands_page.js) says so under its diagram.

import { stockOf } from './commands_page_data.js';

const SCREEN = { w: 2560, h: 1440 };

const rect = ([x, y, width, height], cls, more = {}) => ({ tag: 'rect', attrs: { x, y, width, height, class: cls, ...more } });
const path = (d, cls, more = {}) => ({ tag: 'path', attrs: { d, class: cls, ...more } });
const group = (children, attrs) => ({ tag: 'g', attrs, children });
/** Text `width` px wide whatever the font, so the layout stays the game's. */
const text = (content, [x, y, width], size, cls, more = {}) => ({
  tag: 'text', content,
  attrs: { x, y, 'font-size': size, textLength: width, lengthAdjust: 'spacingAndGlyphs', class: cls, ...more },
});

const SCENE = [
  rect([0, 0, SCREEN.w, SCREEN.h], 'cp-sky'),
  path('M0 900V430L300 260L620 430V900zM1900 900V500H2560V900z', 'cp-house'),
  path('M620 900V640H1000V560H1180V640H1900V900z', 'cp-far'),
  path('M0 880H2560V1440H0z', 'cp-ground'),
  path('M1080 880H1440L2050 1440H420z', 'cp-road'),
  path('M150 560h110v150H150zM400 560h110v150H400zM2060 610h120v130h-120zM2320 610h120v130h-120z', 'cp-window'),
];

/** The parts of the screen a diagram shows, by the name its tag has for them. */
const VIEWS = {
  WHOLE: [0, 0, SCREEN.w, SCREEN.h],
  TOP_RIGHT: [SCREEN.w - 1120, 0, 1120, 630],
  TOP_LEFT: [0, 0, 1120, 630],
  BOTTOM_LEFT: [0, SCREEN.h - 900, 1600, 900],
};

const picture = (part, shapes, view = VIEWS[part]) => ({ part, view, shapes: [...SCENE, ...shapes] });

// ── The crosshair ──────────────────────────────────────────────────────────

/** A sample crosshair 27 px across at scale 1, centred on 0,0: real tiles
 *  measured 23 to 27 (docs/goldsrc_crosshair.md section 4). */
const ARMS = [[-13.5, -1.5, 9, 3], [4.5, -1.5, 9, 3], [-1.5, -13.5, 3, 9], [-1.5, 4.5, 3, 9], [-1.5, -1.5, 3, 3]];
export const SAMPLE_CROSSHAIR_PX = 27;

const crosshair = (grow = 0, cls = 'cp-mark') => ARMS.map(([x, y, w, h]) => rect([x - grow, y - grow, w + 2 * grow, h + 2 * grow], cls));

const LENS = { x: 1660, y: 260, w: 840, h: 880 };

/** The crosshair in the middle of the screen and again in a close-up `zoom`
 *  times bigger. */
function crosshairWithLens(marks, zoom, closeUpOnly = []) {
  const half = LENS.w / zoom / 2;
  const [cx, cy] = [SCREEN.w / 2, SCREEN.h / 2];
  const lens = [LENS.x, LENS.y, LENS.w, LENS.h];
  return picture('WHOLE', [
    rect([cx - half, cy - half, 2 * half, 2 * half], 'cp-line'),
    path(`M${cx + half} ${cy - half}L${LENS.x} ${LENS.y + 20}M${cx + half} ${cy + half}L${LENS.x} ${LENS.y + LENS.h - 20}`, 'cp-line'),
    group(marks, { transform: `translate(${cx} ${cy})` }),
    rect(lens, 'cp-lens', { rx: 30 }),
    group([...marks, ...closeUpOnly], { transform: `translate(${LENS.x + LENS.w / 2} ${LENS.y + LENS.h / 2}) scale(${zoom})` }),
    rect(lens, 'cp-line', { rx: 30 }),
  ]);
}

function crosshairScale(scale) {
  const half = SAMPLE_CROSSHAIR_PX / 2;
  const stock = scale !== stockOf('ds_hud_crosshair_scale', 'SCALE') ? [rect([-half, -half, 2 * half, 2 * half], 'cp-stock')] : [];
  return crosshairWithLens([group(crosshair(), { transform: `scale(${scale})` })], 3.5, stock);
}

/** The border sits outside the crosshair, that many screen pixels thick. */
function crosshairOutline(size) {
  return crosshairWithLens([...(size > 0 ? crosshair(size, 'cp-border') : []), ...crosshair()], 14);
}

// ── The kill feed ──────────────────────────────────────────────────────────

// `d_garand`'s own size, and the game's own font at 1440p: 25 px tall, its 14 px
// capitals standing 19 px down (docs/goldsrc_death_notices.md section 7). `size`
// gives the page's font capitals that tall. The names' width is a sample.
const ICON = { w: 85, h: 16 };
const NAME = { w: 76, h: 25, foot: 19, size: 20 };
/** The rifle's outline, drawn in a box of `RIFLE_BOX`'s size. */
const RIFLE_BOX = { w: 201, h: 34 };
const RIFLE = 'M0 13L52 9L66 3H150V1H158V3H200V8H122L118 15H78L70 25L60 22L64 15L40 19L2 32z';
/** The game's spacing: 5 px before the icon, none after it. */
const STOCK_GAP = { before: 5, after: 0 };
/** Clear of the right edge once a scale, an outline or a box is on: 1/160 of the width. */
const EDGE_PX = SCREEN.w / 160;
const FEED_Y = stockOf('ds_hud_deathmsg', 'OFFSET');
const FEED_LINES = stockOf('ds_hud_deathmsg', 'MAX');
/** The even layout's box (docs/goldsrc_death_notices.md section 8): the lines
 *  step by its height, and a long gun keeps its size with its barrel on row 8. */
const EVEN_H = 26;
const EVEN_BARREL_ROW = 8;
/** The box's own padding either side of a line. */
const BOX_PAD = 4;

/** One line of the feed with its top at `y`; returns its shapes, its left end,
 *  the `height` the next line steps by, and how `tall` it is with its names,
 *  which hang below a rifle's 16 px. `even` is the space either side of the icon
 *  in the even layout. */
function killLine(y, { scale = 1, even = null, outline = 0, background = 0 } = {}) {
  // Any of these and the hook lays the line out itself (`layout_is_ours`).
  const ours = scale !== 1 || even !== null || outline > 0 || background > 0;
  const right = SCREEN.w - (ours ? EDGE_PX + Math.max(outline, background > 0 ? BOX_PAD : 0) : 0);
  const gap = even === null ? STOCK_GAP : { before: even, after: even };
  const height = even === null ? ICON.h * scale : EVEN_H;
  const victimX = right - NAME.w;
  const iconX = victimX - gap.after - ICON.w * scale;
  const killerX = iconX - gap.before - NAME.w;
  const tall = Math.max(height, NAME.h);
  // The game puts the names at the top of the line; the hook centres them.
  const baseline = y + NAME.foot + (ours ? Math.floor((tall - NAME.h) / 2) : 0);
  const iconY = y + (even === null ? 0 : EVEN_BARREL_ROW);
  const iconScale = `${(ICON.w * scale) / RIFLE_BOX.w} ${(ICON.h * scale) / RIFLE_BOX.h}`;
  const border = outline > 0 ? { 'stroke-width': 2 * outline } : {};
  const nameClass = outline > 0 ? ' cp-outlined' : '';
  return {
    height, tall, left: killerX,
    shapes: [
      ...(background > 0 ? [rect([killerX - BOX_PAD, y, right - killerX + 2 * BOX_PAD, tall - 2], 'cp-border', { 'fill-opacity': background / 255 })] : []),
      text('Player 1', [killerX, baseline, NAME.w], NAME.size, `cp-allies${nameClass}`, border),
      path(RIFLE, 'cp-mark', { transform: `translate(${iconX} ${iconY}) scale(${iconScale})` }),
      text('Player 2', [victimX, baseline, NAME.w], NAME.size, `cp-axis${nameClass}`, border),
    ],
  };
}

/** The top right corner closer up, where the feed stays near the top. */
const CLOSE = [SCREEN.w - 512, 0, 512, 288];

function killFeed(view, count, y, look, extra = []) {
  const shapes = [...extra];
  let top = y;
  for (let i = 0; i < count; i += 1) {
    const line = killLine(top, look);
    shapes.push(...line.shapes);
    top += line.height;
  }
  return picture('TOP_RIGHT', shapes, view);
}

/** A dashed box where the game itself has the feed's four lines. */
function stockFeed() {
  const { left, height, tall } = killLine(FEED_Y);
  return rect([left - 6, FEED_Y, SCREEN.w - left + 5, (FEED_LINES - 1) * height + tall], 'cp-stock');
}

const KILL_FEED = {
  MAX: (v) => killFeed(CLOSE, v, FEED_Y, {}, v > FEED_LINES ? [stockFeed()] : []),
  OFFSET: (v) => killFeed(VIEWS.TOP_RIGHT, FEED_LINES, v, {}, v === FEED_Y ? [] : [stockFeed()]),
  SCALE: (v) => killFeed(VIEWS.TOP_RIGHT, FEED_LINES, FEED_Y, { scale: v }),
  GAP: (v) => killFeed(CLOSE, FEED_LINES, FEED_Y, { even: v }),
  OUTLINE: (v) => killFeed(CLOSE, FEED_LINES, FEED_Y, { outline: v }),
  BACKGROUND: (v) => killFeed(CLOSE, FEED_LINES, FEED_Y, { background: v }),
};

// ── The objective icons ────────────────────────────────────────────────────

// A POV demo's places at 1440p (docs/goldsrc_objective_icons.md section 3):
// the row starts at x 82 beside the timer (10 without it), 2 px between icons.
// The flag's size is the game's, measured there; the timer's height is a sample.
const FLAG_PX = 32;
const OBJECTIVES = {
  x: stockOf('ds_hud_objectives', 'XOFFSET'), y: stockOf('ds_hud_objectives', 'OFFSET'), timerY: stockOf('ds_hud_objectives', 'TIMER'),
  timerW: 72, timerH: 32, gap: 2,
};
const FLAGS = ['cp-allies', 'cp-allies', 'cp-neutral', 'cp-axis', 'cp-axis'];

function objectiveRow({ scale = 1, countScale = scale, x = null, y = OBJECTIVES.y, timerY = OBJECTIVES.timerY } = {}) {
  // The game's own x moves out with the timer's width.
  const left = x ?? 10 + OBJECTIVES.timerW * scale;
  const flags = FLAGS.map((cls, i) => group(
    [rect([0, 0, FLAG_PX, FLAG_PX], 'cp-lens'), rect([6, 4, 3, 24], 'cp-mark'), rect([9, 5, 18, 12], cls)],
    { transform: `translate(${left + i * (FLAG_PX + OBJECTIVES.gap) * scale} ${y}) scale(${scale})` },
  ));
  // The count sits 4 px in from its icon's left and 4 px under it, both times the scale.
  const countX = left + 2 * (FLAG_PX + OBJECTIVES.gap) * scale + 4 * scale;
  const countY = y + (FLAG_PX + 4) * scale;
  return [
    group(
      [rect([0, 0, OBJECTIVES.timerW, OBJECTIVES.timerH], 'cp-lens'), text('12:34', [8, 24, 56], 22, 'cp-mark')],
      { transform: `translate(0 ${timerY}) scale(${scale})` },
    ),
    ...flags,
    group([text('1/2', [0, 13, 24], 16, 'cp-mark')], { transform: `translate(${countX} ${countY}) scale(${countScale})` }),
  ];
}

const ROW_W = FLAGS.length * (FLAG_PX + OBJECTIVES.gap);
const stockRow = rect([OBJECTIVES.x, OBJECTIVES.y, ROW_W, FLAG_PX], 'cp-stock');
const stockTimer = rect([0, OBJECTIVES.timerY, OBJECTIVES.timerW, OBJECTIVES.timerH], 'cp-stock');

const OBJECTIVE_ICONS = {
  SCALE: (v) => picture('WHOLE', objectiveRow({ scale: v })),
  COUNT_SCALE: (v) => picture('TOP_LEFT', objectiveRow({ countScale: v })),
  OFFSET: (v) => picture('TOP_LEFT', [stockRow, ...objectiveRow({ y: v })]),
  XOFFSET: (v) => picture('TOP_LEFT', [stockRow, ...objectiveRow({ x: v })]),
  TIMER: (v) => picture('TOP_LEFT', [stockTimer, ...objectiveRow({ timerY: v })]),
};

// ── The chat ───────────────────────────────────────────────────────────────

// The game works the chat's place out from two font heights
// (docs/dodstudio_commands.md, ds_hud_chat_move_up), so this y is a sample.
const CHAT_Y = 1180;
const CHAT = [['Player 1', 'cp-allies', 'nice shot', 130], ['Player 2', 'cp-axis', 'how did you see me', 240], ['Player 3', 'cp-allies', 'last flag', 110]];

function chat(up) {
  const y = CHAT_Y - up;
  const rows = CHAT.flatMap(([name, cls, said, width], i) => [
    text(`${name}:`, [20, y + 26 + i * 34, 120], 26, cls),
    text(said, [150, y + 26 + i * 34, width], 26, 'cp-mark'),
  ]);
  const stock = up === 0 ? [] : [rect([12, CHAT_Y - 4, 400, 34 * CHAT.length + 8], 'cp-stock')];
  return picture('BOTTOM_LEFT', [...stock, ...rows]);
}

// ── What the page asks for ─────────────────────────────────────────────────

const DIAL_PICTURES = {
  ds_hud_crosshair_scale: { SCALE: crosshairScale },
  ds_hud_crosshair_outline_size: { SIZE: crosshairOutline },
  ds_hud_chat_move_up: { UP: chat },
  ds_hud_deathmsg: KILL_FEED,
  ds_hud_objectives: OBJECTIVE_ICONS,
};

/** The diagram for one slider at `value`: `{ part, view: [x, y, w, h], shapes }`. */
export function dialPicture(name, dialKey, value) {
  return DIAL_PICTURES[name][dialKey](value);
}

/** The spectator bars with Off left of `split` (0 to 1) and On right of it.
 *  Each bar is 64 of 480 lines tall (`BAR_UNITS`, spectator_hud.rs, the top
 *  one's); the bottom one measures the same in the game. */
function spectatorBars(split, words) {
  const height = (64 / 480) * SCREEN.h;
  const width = split * SCREEN.w;
  const label = (content, y, w) => (width > w + 60 ? [text(content, [30, y + height / 2 + 18, w], 54, 'cp-mark')] : []);
  const bottom = SCREEN.h - height;
  return picture('WHOLE', [
    rect([0, 0, width, height], 'cp-bar'),
    rect([0, bottom, width, height], 'cp-bar'),
    ...label(words.top, 0, 420),
    ...label(words.bottom, bottom, 360),
    rect([width - 5, 0, 10, SCREEN.h], 'cp-mark'),
  ]);
}

const COMPARE_PICTURES = { ds_spec_hide_bars: spectatorBars };

/** The off/on diagram with the divider at `split`, or null for a command without one. */
export function comparePicture(name, split, words) {
  return COMPARE_PICTURES[name]?.(split, words) ?? null;
}
