// highlight_tags.js
// The tags along the bottom of a highlight's card (part of #621): what the
// clip holds, told from facts the scan keeps per kill (time, weapon, headshot,
// flags, what the bullet went through, and the shot itself for a POV demo's
// recorder), over the Kill Range, so narrowing the range updates them.
//
// Tags describe a highlight. They never hide, drop, sort or score one: #2095
// measured that hiding by tag loses clips worth keeping.
//
// To add a tag: a rule in `highlightTags`, its label and tooltip in
// STRINGS.HIGHLIGHT_TAGS, and its box in Settings: its id in HIGHLIGHT_TAG_IDS
// (highlight_tag_picker.js) with words in STRINGS.HIGHLIGHT_TAGS.PICKER. A tag
// that can be wrong stays out until its detection is reliable
// (docs/highlight_finding.md, #621), or says that it is a work in progress, as
// the flick does.

import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';
import { flagTagCounts } from './flag_tags.js';
import { headshotCounts } from './headshots.js';
import { isTagShown } from './highlight_tag_picker.js';
import { isSniperRifle, weaponKind } from './weapon_kinds.js';

/** Kills this close, each after the one before, are one fast run. */
export const FAST_RUN_SECONDS = 1.5;

/** The kinds whose kills on one tick are one bullet, rocket or blast: the
 *  deaths of one shot reach the demo in one server message, so on one tick,
 *  and none of these fires twice that fast (the quickest two shots in
 *  test-fixtures/ci_fixture.dem are 0.38 s apart for a Garand, 0.15 s for a
 *  Colt). An automatic nearly can, so its double kill also needs the demo to
 *  show one round leaving the clip (`oneRound`). The tick, not the time: a
 *  damaged copy's clock can stand still (#920). */
const ONE_SHOT_KINDS = new Set(['rifle', 'pistol', 'rocket', 'grenade']);

/** A one-bullet snipe: no other round from that gun for this long before and
 *  after the one that killed, so it isn't a burst or tap-firing... */
export const LONE_ROUND_SECONDS = 1.5;

/** ...and the victim at least this far, in world units (an inch each, so
 *  about 15 m): closer, one bullet that finishes someone off is no snipe. */
export const SNIPE_UNITS = 600;

/** A flick: the view turned at least this many degrees on the screen in the
 *  0.25 s before the shot... */
export const FLICK_DEGREES = 16;

/** ...at least this fast at its fastest, in degrees a second... */
export const FLICK_PEAK = 240;

/** ...and in one motion: at least this much of its turn over the last 0.6 s
 *  came in those 0.25 s. The three cutoffs were set on clips a player judged
 *  (docs/highlight_finding.md, "Flicks"). */
export const FLICK_ONE_MOTION = 0.7;

const METRES_PER_UNIT = 0.0254;

const SNIPE_KINDS = new Set(['automatic', 'pistol']);

/** The Kill Range's kills in time order: `{ tick, time, weapon, kind, fired,
 *  through }`. `fired` is the scan's `shots` entry for it (recorder_shot.rs),
 *  or `null`: an HLTV demo, another player's kill or an older scan. `through`
 *  is 'wall', 'corner' or `null` (wall_check.rs). A project row with no kill
 *  times gives none. */
function killsInRange(streak) {
  const kills = Array.isArray(streak?.kills) ? streak.kills : [];
  if (kills.length === 0) return [];
  const start = Math.min(streak.start_index ?? 0, kills.length - 1);
  const end = Math.max(start, Math.min(streak.end_index ?? kills.length - 1, kills.length - 1));
  return kills
    .map((kill, i) => ({ kill, fired: streak.shots?.[i] ?? null, through: streak.through?.[i] ?? null }))
    .slice(start, end + 1)
    .filter(({ kill }) => Array.isArray(kill) && Number.isFinite(kill[1]))
    .map(({ kill: [tick, time, weapon], ...facts }) => ({ tick, time, weapon, kind: weaponKind(weapon), ...facts }))
    .sort((a, b) => a.time - b.time);
}

/** How late the demo can report the second of two rounds fired at once
 *  (ROUND_AFTER_KILL in analysis/src/recorder_shot.rs): another round this
 *  near may have made half of a double. */
const NEXT_ROUND_SECONDS = 0.1;

/** Whether the demo shows a single round leaving the clip at this kill, with
 *  no other near enough to have made half of a double. */
const oneRound = ({ fired }) => fired?.quiet_before >= NEXT_ROUND_SECONDS && fired?.quiet_after >= NEXT_ROUND_SECONDS;

/** The kills grouped by shot: a rifle's, pistol's, rocket's or grenade's kills
 *  on one tick are one shot, and an automatic's when the demo shows one round;
 *  every other kill is a shot of its own. */
function shotsOf(kills) {
  const shots = [];
  kills.forEach((kill) => {
    const shot = (ONE_SHOT_KINDS.has(kill.kind) || oneRound(kill))
      && shots.find((s) => s.weapon === kill.weapon && s.tick === kill.tick);
    if (shot) {
      shot.kills += 1;
      shot.distance = Math.max(shot.distance, kill.fired?.distance ?? 0);
      // One bullet can kill before a wall and behind it.
      if (shot.through !== 'wall') shot.through = kill.through ?? shot.through;
    } else shots.push({ ...kill, distance: kill.fired?.distance ?? 0, kills: 1 });
  });
  return shots;
}

/** The longest run of kills each within FAST_RUN_SECONDS of the one before,
 *  as `{ kills, count }` (`count`: how many runs are that long), or `null`.
 *  A run takes at least two shots: one bullet's double kill isn't "fast". */
function longestFastRun(shots) {
  const runs = [];
  shots.forEach((shot, i) => {
    if (i > 0 && shot.time - shots[i - 1].time <= FAST_RUN_SECONDS) {
      const run = runs[runs.length - 1];
      run.kills += shot.kills;
      run.shots += 1;
      run.last = shot;
    } else {
      runs.push({ kills: shot.kills, shots: 1, first: shot, last: shot });
    }
  });
  // A run over several ticks that took no time is a copy whose clock stands
  // still (#920), not fast kills.
  const fast = runs.filter((run) => run.shots > 1
    && (run.last.time > run.first.time || run.last.tick === run.first.tick));
  if (fast.length === 0) return null;
  const kills = Math.max(...fast.map((run) => run.kills));
  return { kills, count: fast.filter((run) => run.kills === kills).length };
}

/** A sniper rifle's kill without its scope: `fired` is the scan's `shots` entry
 *  for it. Only `false` says so: `null` is a demo that didn't tell. */
export const isNoscope = ({ weapon, fired }) => isSniperRifle(weapon) && fired?.zoomed === false;

/** A rifle's kill the mouse moved to fast and in one motion. Only a rifle's,
 *  scoped or not: an automatic's turn could be its burst's sweep. */
const isFlick = ({ kind, fired }) => kind === 'rifle'
  && fired?.turn?.degrees >= FLICK_DEGREES && fired.turn.peak >= FLICK_PEAK
  && fired.turn.degrees >= FLICK_ONE_MOTION * fired.turn.degrees_longer;

/** A lone bullet from an automatic or a pistol, from a distance. */
const isSnipe = ({ kind, fired, distance }) => SNIPE_KINDS.has(kind)
  && fired?.quiet_before >= LONE_ROUND_SECONDS && fired?.quiet_after >= LONE_ROUND_SECONDS
  && distance >= SNIPE_UNITS;

/** One tag per gun that sniped, in the order they first did. */
function snipeTags(shots) {
  const T = STRINGS.HIGHLIGHT_TAGS;
  const snipes = shots.filter(isSnipe);
  return [...new Set(snipes.map((s) => s.weapon))].map((weapon) => ({
    id: 'snipe', label: T.snipe(weapon), title: T.snipeTitle(weapon, LONE_ROUND_SECONDS, Math.round(SNIPE_UNITS * METRES_PER_UNIT)), count: snipes.filter((s) => s.weapon === weapon).length,
  }));
}

/** One tag per size of multiple kill among `shots`, biggest first. */
function multiKillTags(shots, id, label, title) {
  const sizes = [...new Set(shots.map((s) => s.kills).filter((n) => n > 1))].sort((a, b) => b - a);
  return sizes.map((n) => ({ id, label: label(n), title: title(n), count: shots.filter((s) => s.kills === n).length }));
}

/**
 * The highlight's tags in the order they show: `{ id, label, title, count }`,
 * `count` being how many times it happened in the Kill Range. Empty when
 * there is nothing to say, which is most one-kill highlights.
 */
export function highlightTags(streak) {
  const T = STRINGS.HIGHLIGHT_TAGS;
  const kills = killsInRange(streak);
  const shots = shotsOf(kills);
  const ofKind = (kind) => kills.filter((kill) => kill.kind === kind).length;
  const tags = [
    ...multiKillTags(shots.filter((s) => s.kind !== 'grenade'), 'multi_kill', T.multiKill, T.multiKillTitle),
    ...multiKillTags(shots.filter((s) => s.kind === 'grenade'), 'grenade_multi_kill', T.grenadeMultiKill, T.grenadeMultiKillTitle),
    { id: 'wallshot', label: T.WALLSHOT, title: T.WALLSHOT_TITLE, count: shots.filter((s) => s.through === 'wall').length },
    { id: 'corner_shot', label: T.CORNER_SHOT, title: T.CORNER_SHOT_TITLE, count: shots.filter((s) => s.through === 'corner').length },
    { id: 'noscope', label: T.NOSCOPE, title: T.NOSCOPE_TITLE, count: shots.filter(isNoscope).length },
    { id: 'flick', label: T.FLICK, title: T.FLICK_TITLE, count: shots.filter(isFlick).length },
    ...snipeTags(shots),
  ];
  const fast = longestFastRun(shots);
  if (fast) tags.push({ id: 'fast', label: T.fast(fast.kills), title: T.fastTitle(fast.kills, FAST_RUN_SECONDS), count: fast.count });
  const headshots = headshotCounts(streak);
  // The count is in its own label ("2 HS"), so it carries no ×2.
  if (headshots?.yes > 0) tags.push({ id: 'headshots', label: T.headshots(headshots.yes), title: T.headshotsTitle(headshots.unknown), count: 1 });
  tags.push(
    { id: 'grenade', label: T.GRENADE, title: T.GRENADE_TITLE, count: ofKind('grenade') },
    { id: 'melee', label: T.MELEE, title: T.MELEE_TITLE, count: ofKind('melee') },
    { id: 'pistol', label: T.PISTOL, title: T.PISTOL_TITLE, count: ofKind('pistol') },
    ...flagTagCounts(streak).map(([tag, count]) => ({ id: tag, label: T.FLAG_LABELS[tag], title: T.FLAG_TITLES[tag], count, flag: true })),
  );
  return tags.filter((tag) => tag.count > 0);
}

/** The card's tag row as HTML, or '' when the highlight has no tags. A tag that is off in
 *  Settings is there but hidden, and so is a row of only those (highlight_tag_picker.js). */
export function highlightTagsHtml(streak) {
  const tags = highlightTags(streak);
  if (tags.length === 0) return '';
  const chips = tags.map(({ id, label, title, count, flag }) => {
    const text = count > 1 ? STRINGS.HIGHLIGHT_TAGS.counted(label, count) : label;
    return `<li class="highlight-tag${flag ? ' highlight-tag-flag' : ''}" data-tag="${escapeHtml(id)}" title="${escapeHtml(title)}"${isTagShown(id) ? '' : ' hidden'}>${escapeHtml(text)}</li>`;
  }).join('');
  const isEmpty = !tags.some(({ id }) => isTagShown(id));
  return `<ul class="highlight-tags" aria-label="${STRINGS.HIGHLIGHT_TAGS.LIST_LABEL}"${isEmpty ? ' hidden' : ''}>${chips}</ul>`;
}
