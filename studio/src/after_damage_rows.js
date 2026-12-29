// after_damage_rows.js
// Highlight Details' greyed rows for the highlights after a demo's damage (#2299),
// under the list: when each is, its kills and weapons, and Repair, which is what it
// takes to watch, mark or capture one. Nothing else on them can be pressed. What they
// are comes from after_damage_tries.js; the kills lost in the gap stay lost.
//
// One element stays in the page while a damaged demo is open, and is filled again
// only when its rows change: the new look's list, drawn again around it, keeps the focus
// on a Repair. Today's list is built anew with everything in it.

import { listen as tauriListen } from '@tauri-apps/api/event';
import { TRY, createAfterDamageTries } from './after_damage_tries.js';
import { startsBefore } from './after_damage_logic.js';
import { damagedParts } from './detail_damage_warning_logic.js';
import { weaponsText } from './highlight_line_logic.js';
import { highlightTagsHtml } from './highlight_tags.js';
import { highlightDurationSeconds, highlightStartSeconds } from './highlight_time.js';
import { cancelHighlightsAfterDamage, highlightsAfterDamage } from './ipc_bridge.js';
import { runRepairJob } from './queue_repair_hint.js';
import { button, el } from './shell_nodes.js';
import { clockFloor, durationText } from './time_format.js';
import { STRINGS } from './strings.js';

const S = STRINGS.AFTER_DAMAGE;
const H = STRINGS.HIGHLIGHTS;

function row({ demo, part, tickrate, showPlayer }, streak, onRepair) {
  const node = el('div', 'after-damage-row');
  node.setAttribute('role', 'listitem');
  const count = Number(streak.kill_count) || 0;
  const kills = el('div', 'after-damage-kills', String(count));
  kills.append(el('small', '', H.KILLS_UNIT));
  kills.title = S.kills(count);
  const time = clockFloor(highlightStartSeconds(streak, tickrate));
  const words = el('div', 'after-damage-words');
  const what = el('div', 'after-damage-what');
  what.append(el('b', '', time), el('span', '', durationText(highlightDurationSeconds(streak, tickrate))));
  if (showPlayer) what.append(el('span', 'after-damage-player', streak.target_player || ''));
  what.append(el('span', '', weaponsText(streak)));
  const tags = el('div', 'after-damage-tags');
  tags.innerHTML = highlightTagsHtml(streak);
  words.append(what);
  if (startsBefore(streak, demo.damage)) words.append(el('div', 'after-damage-note', S.STARTS_BEFORE));
  if (tags.childElementCount) words.append(tags);
  const repair = button('after-damage-repair', S.REPAIR, { title: S.REPAIR_TITLE, onClick: onRepair });
  node.append(kills, words, repair);
  const of = [showPlayer && streak.target_player, part && S.partOf(part)].filter(Boolean);
  const showRepairing = (isRepairing) => {
    repair.disabled = isRepairing;
    repair.textContent = isRepairing ? S.REPAIRING : S.REPAIR;
    repair.setAttribute('aria-label', (isRepairing ? S.repairingFor : S.repairFor)(time, of));
  };
  return { node, showRepairing };
}

/**
 * @param {object} deps  tries after_damage_tries.js's; getRepair() the Repair
 *   button's own handler (queue_repair.js, via main.js).
 * @returns {(parts: object[], options) => HTMLElement|null}  the rows for the demos
 *   Highlight Details lists, or null when none is damaged. `options`: `numbers`/`count`
 *   (a group's part numbers and size), `showPlayer`, `isVisible(demo, streak)` (the
 *   list's Player filter).
 */
function createAfterDamageRows({ tries, getRepair }) {
  const node = el('div', 'after-damage');
  let listed = { parts: [], options: {} };
  // What the rows on show were made of, and the rows (row()'s) of each.
  let drawn = [];

  /** The damaged demos with rows to show, and what those say:
   *  `{ demo, part, heading, showPlayer, tickrate, streaks }`. */
  function found() {
    const { numbers = null, count = 0, showPlayer = false, isVisible = () => true } = listed.options;
    return damagedParts(listed.parts).flatMap(({ demo, index, clock }) => {
      const answer = tries.of(demo);
      if (answer?.status !== TRY.FOUND) return [];
      const streaks = answer.streaks.filter((streak) => isVisible(demo, streak));
      if (!streaks.length) return [];
      const part = numbers ? { number: numbers[index], count } : null;
      const heading = S.heading({ shown: streaks.length, count: answer.streaks.length }, clock, part);
      return [{ demo, part, heading, showPlayer, tickrate: answer.tickrate, streaks }];
    });
  }

  function block(what) {
    const { demo, streaks } = what;
    const heading = el('p', 'after-damage-heading', what.heading);
    heading.title = S.HEADING_TITLE;
    const list = el('div', 'after-damage-list');
    list.setAttribute('role', 'list');
    list.setAttribute('aria-label', heading.textContent);
    const onRepair = () => { runRepairJob(demo, getRepair()).catch(() => {}); }; // a repair that fails has said so and logged it (queue_repair_hint.js)
    const rows = streaks.map((streak) => row(what, streak, onRepair));
    list.append(...rows.map((r) => r.node));
    return { ...what, rows, nodes: [heading, list] };
  }

  const isDrawn = (now) => now.length === drawn.length && now.every((what, i) => ['demo', 'heading', 'showPlayer'].every((k) => what[k] === drawn[i][k])
    && what.streaks.length === drawn[i].streaks.length && what.streaks.every((streak, k) => streak === drawn[i].streaks[k]));

  function refresh() {
    const now = found();
    if (!isDrawn(now)) {
      drawn = now.map(block);
      node.replaceChildren(...drawn.flatMap(({ nodes }) => nodes));
    }
    node.hidden = drawn.length === 0;
    drawn.forEach(({ demo, rows }) => rows.forEach((r) => r.showRepairing(tries.isRepairing(demo))));
  }
  tries.onChange((demo) => { if (listed.parts.includes(demo)) refresh(); });

  return function rows(parts, options = {}) {
    listed = { parts, options };
    tries.show(parts);
    refresh();
    return damagedParts(parts).length ? node : null;
  };
}

let installed = () => null;

/** The greyed rows for the demos Highlight Details lists, or null. */
export function afterDamageRows(parts, options) {
  return installed(parts, options);
}

/**
 * Starts the look after the damage: installs the rows and answers the tries, which
 * Highlight Details' warning (detail_damage_warning.js) also reads.
 * @param {object} app  getRepair() as above; getGamePath() the game's exe, for the
 *   tags that need the map; isBusy() whether a batch or a scan runs or starts.
 */
export function startAfterDamage({ getRepair, getGamePath, isBusy, listen = tauriListen }) {
  const tries = createAfterDamageTries({
    look: (request) => highlightsAfterDamage({ ...request, gamePath: getGamePath() || undefined }),
    stop: (tryId) => { cancelHighlightsAfterDamage(tryId).catch(() => {}); }, // ipc_bridge.js reported it, and its answer is ignored
    isBusy,
  });
  Promise.resolve(listen('after_damage_progress', (event) => tries.progress(event.payload)))
    .catch((err) => console.error('Failed to register after_damage_progress listener:', err));
  installed = createAfterDamageRows({ tries, getRepair });
  return tries;
}
