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
  return isQueued ? [] : [...new Map(found.filter(({ path }) => path).map(({ path }) => [pathKey(path), path])).values()];
}

/** What the backend is asked of `demo`: its path, whether it is an HLTV demo, and how many
 *  map loads it goes through. */
const questionOf = (demo) => [demo.path, demo.is_pov === false, Math.max(1, (demo.signon_maps || []).length)];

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
  words.setAttribute('aria-live', 'polite');
  // Each demo's MatchDemos as last answered; kept while it is asked again.
  const answers = new WeakMap();
  // Those being added, as pathKey has them: said until their scan ends, though it puts
  // them in the project before that.
  const adding = new Set();
  let open = [];
  let paths = [];

  const add = button('highlights-link', S.add(1), { onClick: press });
  node.append(words, add);
  node.hidden = true;

  const isAdding = () => paths.some((path) => adding.has(pathKey(path)));

  async function press() {
    if (isAdding()) return;
    const toAdd = paths;
    const mine = toAdd.map(pathKey);
    const hadFocus = document.activeElement === add;
    mine.forEach((key) => adding.add(key));
    onChange();
    try {
      await addDemos(toAdd);
    } finally {
      mine.forEach((key) => adding.delete(key));
      // Not from where the user went meanwhile.
      const takesFocus = hadFocus && [add, null, document.body].includes(document.activeElement);
      onChange();
      if (takesFocus && node.hidden) focusAfter();
    }
  }

  async function askAbout(demo) {
    const found = await ask(...questionOf(demo));
    // Not answered: what is known stays.
    if (!found) return;
    const isNew = JSON.stringify(found) !== JSON.stringify(answers.get(demo) ?? []);
    answers.set(demo, found);
    if (isNew && open.includes(demo)) onChange();
  }

  function pathsNow() {
    const found = open.flatMap((demo) => answers.get(demo) ?? []);
    if (found.length === 0) return [];
    return matchPaths(found, new Set(getDemos().map(({ path }) => pathKey(path)).filter((key) => !adding.has(key))));
  }

  function fill(demos) {
    demos.filter((demo) => !open.includes(demo)).forEach(askAbout);
    open = [...demos];
    paths = pathsNow();
    node.hidden = paths.length === 0;
    const says = node.hidden ? '' : S.onThisPc(paths.length, open[0].is_pov === false);
    // The same words again would be read out again.
    if (words.textContent !== says) words.textContent = says;
    if (node.hidden) return false;
    add.textContent = isAdding() ? S.ADDING : S.add(paths.length);
    add.title = paths.join('\n');
    add.setAttribute('aria-disabled', String(isAdding()));
    return true;
  }

  return { node, fill };
}
