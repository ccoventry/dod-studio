// clip_takes_folded.js
// The one line that the takes of an open clip fold into on the new look's Clips page, all
// but the one clip_takes_table.js shows: how many there are, what they take up on the disk,
// and Delete for them. A press on it shows them under it, as rows like the first one's.

import { foldedWords, foldTakes } from './clip_takes_rows.js';
import { button, DOWN_ICON, el, icon } from './shell_nodes.js';
import { STRINGS } from './strings.js';

const T = STRINGS.CLIP_TAKES;

/** The line's data-key, which a focus that has no take left to go to looks for. */
export const FOLDED_KEY = '|folded';

/**
 * @param {object} app  sizesOf(folders) what each take folder takes up, in order, null for
 *   one that isn't known; formatSize(bytes); and deleteOf(takeKeys) `{ off, run }`, why a
 *   delete of those takes can't start, or '', and what asks and then deletes them.
 * @returns {{ build: Function, forgetSizes: () => void }}  build(lines, { columns, bodies }) makes the line for a
 *   clip's `lines` (capture_history_logic.js), whose folded takes are drawn in `bodies`:
 *   `{ node, bodies, refresh }`, refresh() bringing its button up to date. forgetSizes()
 *   after a delete, which can leave part of a take behind.
 */
export function createFoldedTakes({ sizesOf, formatSize, deleteOf }) {
  // Which clips' lines are open, by the clip's first take: a redraw, and a clip captured
  // again, keep it.
  const open = new Set();
  // Each take's size, asked for once: a take is as big as when it was captured, until a delete.
  const sizes = new Map();
  const asked = new Map();

  /** Asks for the sizes of `lines`' takes that weren't yet. */
  async function learnSizes(lines) {
    const missing = lines.filter(({ takeKey }) => !asked.has(takeKey));
    if (missing.length) {
      const answer = sizesOf(missing.map(({ folder }) => folder));
      missing.forEach(({ takeKey }, i) => {
        const mine = answer.then((all) => {
          // Forgotten since, and perhaps asked for again.
          if (asked.get(takeKey) !== mine) return;
          if (all?.[i] == null) asked.delete(takeKey);
          else sizes.set(takeKey, all[i]);
        });
        asked.set(takeKey, mine);
      });
    }
    await Promise.all(lines.map(({ takeKey }) => asked.get(takeKey)));
  }

  function build(lines, { columns, bodies }) {
    const there = foldTakes(lines).folded.filter((line) => line.status === 'exists');
    const keys = there.map(({ takeKey }) => takeKey);
    const first = lines.at(-1).takeKey;

    const words = el('span');
    const toggle = button('clip-takes-toggle', undefined, { onClick() {
      if (!open.delete(first)) open.add(first);
      sync();
    } });
    toggle.dataset.key = FOLDED_KEY;
    toggle.append(icon(DOWN_ICON), words);
    const remove = button('clips-text-btn', T.DELETE_FOLDED, { onClick() {
      const now = deleteOf(keys);
      if (!now.off) now.run();
    } });
    remove.dataset.key = `${FOLDED_KEY}|delete`;
    remove.hidden = !there.length;

    const node = el('tbody', 'clip-takes-folded');
    const row = el('tr');
    const cell = el('td');
    cell.colSpan = columns;
    cell.append(toggle);
    const buttons = el('td', 'clip-takes-buttons');
    buttons.append(remove);
    row.append(cell, buttons);
    node.append(row);

    function sync() {
      toggle.setAttribute('aria-expanded', String(open.has(first)));
      bodies.forEach((body) => { body.hidden = !open.has(first); });
    }
    function say() {
      const known = keys.length > 0 && keys.every((key) => sizes.has(key));
      words.textContent = foldedWords(lines, known ? keys.reduce((sum, key) => sum + sizes.get(key), 0) : null, formatSize);
    }
    function refresh() {
      const { off } = deleteOf(keys);
      remove.title = off || T.DELETE_FOLDED_TITLE;
      // Greyed but still there for the keyboard and its tooltip, which says why.
      remove.setAttribute('aria-disabled', String(!!off));
    }
    sync();
    say();
    refresh();
    if (there.length) learnSizes(there).then(say);
    return { node, bodies, refresh };
  }

  return {
    build,
    forgetSizes() {
      sizes.clear();
      asked.clear();
    },
  };
}
