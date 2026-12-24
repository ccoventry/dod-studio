// highlight_tags.js
// The tags along the bottom of a highlight's card (part of #621): what the
// clip holds, told from facts the scan already keeps per kill (time, weapon,
// headshot, flags), over the Kill Range, so narrowing the range updates them.
//
// Tags describe a highlight. They never hide, drop, sort or score one: #2095
// measured that hiding by tag loses clips worth keeping.
//
// To add a tag: a rule in `highlightTags`, its label and tooltip in
// STRINGS.HIGHLIGHT_TAGS. A tag that can be wrong stays out until its
// detection is reliable, as the wall shot is (#621).

import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';
import { flagTagCounts } from './flag_tags.js';
import { headshotCounts } from './headshots.js';
import { weaponKind } from './weapon_kinds.js';

/** Kills this close, each after the one before, are one fast run. */
export const FAST_RUN_SECONDS = 1.5;

/** The kinds whose kills on one tick are one bullet, rocket or blast: the
 *  deaths of one shot reach the demo in one server message, so on one tick,
 *  and none of these fires twice that fast (the quickest two shots in
 *  test-fixtures/ci_fixture.dem are 0.38 s apart for a Garand, 0.15 s for a
 *  Colt). An automatic nearly can, which is why it gets no double kill. The
 *  tick, not the time: a damaged copy's clock can stand still (#920). */
const ONE_SHOT_KINDS = new Set(['rifle', 'pistol', 'rocket', 'grenade']);

/** The Kill Range's kills in time order: `{ tick, time, weapon, kind }`. A project
 *  row with no kill times gives none. */
function killsInRange(streak) {
  const kills = Array.isArray(streak?.kills) ? streak.kills : [];
  if (kills.length === 0) return [];
  const start = Math.min(streak.start_index ?? 0, kills.length - 1);
  const end = Math.max(start, Math.min(streak.end_index ?? kills.length - 1, kills.length - 1));
  return kills.slice(start, end + 1)
    .filter((kill) => Array.isArray(kill) && Number.isFinite(kill[1]))
    .map(([tick, time, weapon]) => ({ tick, time, weapon, kind: weaponKind(weapon) }))
    .sort((a, b) => a.time - b.time);
}

/** The kills grouped by shot: a rifle's, pistol's, rocket's or grenade's kills
 *  on one tick are one shot; every other kill is a shot of its own. */
function shotsOf(kills) {
  const shots = [];
  kills.forEach((kill) => {
    const shot = ONE_SHOT_KINDS.has(kill.kind)
      && shots.find((s) => s.weapon === kill.weapon && s.tick === kill.tick);
    if (shot) shot.kills += 1;
    else shots.push({ tick: kill.tick, time: kill.time, weapon: kill.weapon, kind: kill.kind, kills: 1 });
  });
  return shots;
}

/** Whether `shot` is quick after `previous`. Two ticks with one time between
 *  them say the copy's clock stands still, not that the kills were fast. */
const quickAfter = (previous, shot) => shot.time - previous.time <= FAST_RUN_SECONDS
  && (shot.time > previous.time || shot.tick === previous.tick);

/** The longest run of kills each within FAST_RUN_SECONDS of the one before,
 *  as `{ kills, count }` (`count`: how many runs are that long), or `null`.
 *  A run takes at least two shots: one bullet's double kill isn't "fast". */
function longestFastRun(shots) {
  const runs = [];
  shots.forEach((shot, i) => {
    if (i > 0 && quickAfter(shots[i - 1], shot)) {
      const run = runs[runs.length - 1];
      run.kills += shot.kills;
      run.shots += 1;
    } else {
      runs.push({ kills: shot.kills, shots: 1 });
    }
  });
  const fast = runs.filter((run) => run.shots > 1);
  if (fast.length === 0) return null;
  const kills = Math.max(...fast.map((run) => run.kills));
  return { kills, count: fast.filter((run) => run.kills === kills).length };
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

/** The card's tag row as HTML, or '' when the highlight has no tags. */
export function highlightTagsHtml(streak) {
  const chips = highlightTags(streak).map(({ id, label, title, count, flag }) => {
    const text = count > 1 ? STRINGS.HIGHLIGHT_TAGS.counted(label, count) : label;
    return `<li class="highlight-tag${flag ? ' highlight-tag-flag' : ''}" data-tag="${escapeHtml(id)}" title="${escapeHtml(title)}">${escapeHtml(text)}</li>`;
  }).join('');
  return chips ? `<ul class="highlight-tags" aria-label="${STRINGS.HIGHLIGHT_TAGS.LIST_LABEL}">${chips}</ul>` : '';
}
