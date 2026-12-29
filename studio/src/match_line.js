// match_line.js
// The quiet line at the foot of the new look's Demos page (highlights_foot.js) that the
// HLTV demo of the open demo's match is on this PC and not in the project, or for an HLTV
// demo its POV ones, with "Add it" (#1584). They aren't copies of it: nothing gives way.
// The backend knows them from scans and Find by Player (native::match_demos); it is asked
// each time a demo is opened, not for the list.

import { button, el } from './shell_nodes.js';
import { matchDemosOf } from './ipc_bridge.js';
import { pathKey } from './path_display.js';
import { STRINGS } from './strings.js';

const S = STRINGS.MATCH_LINE;

/** The paths to add of `found`, the backend's MatchDemos of the open demos. None when one of
 *  them is in the project already, by any of its files: `queued` are the project's paths, as
 *  pathKey has them, in a Set. */
export function matchPaths(found, queued) {
  const isQueued = found.some(({ files }) => files.some((path) => queued.has(pathKey(path))));
  // A half's parts have the same ones.
  return isQueued ? [] : [...new Map(found.map(({ path }) => [pathKey(path), path])).values()];
}

/**
 * @param {object} app  getDemos() the project's, addDemos(paths) scans them into it.
 *   `ask` is for tests.
 * @param {object} page  onChange(): what the line says may have changed. focusAfter(): takes
 *   the focus once the button that had it is gone.
 * @returns {{ node: HTMLElement, fill: (demos: object[]) => boolean }}  fill() says it of
 *   `demos`, the open ones, and answers whether there is anything to say.
 */
export function createMatchLine({ getDemos, addDemos, ask = matchDemosOf }, { onChange, focusAfter }) {
  const node = el('div', 'highlights-match');
  const words = el('span');
  // Each demo's MatchDemos as last answered; kept while it is asked again.
  const answers = new WeakMap();
  let open = [];
  let paths = [];
  let isAdding = false;

  const add = button('highlights-link', S.add(1), { onClick: press });
  node.append(words, add);
  node.hidden = true;

  async function press() {
    if (isAdding) return;
    const hadFocus = document.activeElement === add;
    isAdding = true;
    fill(open);
    try {
      await addDemos(paths);
    } finally {
      isAdding = false;
      onChange();
      if (hadFocus && node.hidden) focusAfter();
    }
  }

  async function askAbout(demo) {
    const found = await ask(demo.path, demo.is_pov === false) ?? [];
    answers.set(demo, found);
    if (found.length > 0 && open.includes(demo)) onChange();
  }

  function fill(demos) {
    demos.filter((demo) => !open.includes(demo)).forEach(askAbout);
    open = [...demos];
    // What is being added stays said until that ends.
    if (!isAdding) paths = matchPaths(open.flatMap((demo) => answers.get(demo) ?? []), new Set(getDemos().map(({ path }) => pathKey(path))));
    node.hidden = paths.length === 0;
    if (node.hidden) return false;
    words.textContent = S.onThisPc(paths.length, open[0]?.is_pov === false);
    add.textContent = isAdding ? S.ADDING : S.add(paths.length);
    add.title = paths.join('\n');
    add.setAttribute('aria-disabled', String(isAdding));
    return true;
  }

  return { node, fill };
}
