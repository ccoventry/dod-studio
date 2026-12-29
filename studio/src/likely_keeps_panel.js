// likely_keeps_panel.js
// Likely Keeps in the new look's review options (demos_review_row.js): its choice in
// the Plays box, one line that says what it plays, and behind Change the boxes,
// with how often the player kept each kind and at most one change to offer.
// Nothing is ticked or unticked but by a press.

import { button, el } from './shell_nodes.js';
import { logFrontendEvent, reviewLibraryAll } from './ipc_bridge.js';
import { LIKELY_KINDS, MIN_KILLS_CHOICES, tickedKinds } from './likely_keeps.js';
import { ENOUGH_MARKS, keptOf, learnedFrom, markedHighlights, withChange } from './likely_keeps_learning.js';
import { likelyTicks, setLikelyTicks } from './review_settings.js';
import { REVIEW_COVERS } from './review_queue.js';
import { STRINGS } from './strings.js';
import { RANGED_WEAPONS } from './weapon_kinds.js';

const S = STRINGS.LIKELY_KEEPS;

/** A small dropdown inside a line. A value it doesn't offer gets a choice of its own. */
function lineSelect(label, choices, onPick) {
  const select = el('select');
  select.setAttribute('aria-label', label);
  const add = (value) => select.add(new Option(String(value), String(value)));
  choices.forEach(add);
  select.addEventListener('change', () => onPick(select.value));
  return {
    select,
    show(value) {
      if (select.value === String(value)) return;
      if (![...select.options].some((o) => o.value === String(value))) add(value);
      select.value = String(value);
    },
  };
}

/** One kind's line: its box, its words and how often it was kept. */
function buildLine(kind, { onTick, onNumber, onWeapon }) {
  const row = el('div', 'demos-likely-kind');
  const box = el('input');
  box.type = 'checkbox';
  box.id = `likely-${kind}-cb`;
  box.addEventListener('change', () => onTick(kind, box.checked));
  const words = (text) => {
    const label = el('label', '', text);
    label.htmlFor = box.id;
    return label;
  };
  const kept = el('span', 'demos-likely-kept');
  kept.id = `likely-${kind}-kept`;
  box.setAttribute('aria-describedby', kept.id);
  let inner = null;
  row.append(box);
  if (kind === 'kills') {
    inner = lineSelect(S.KILLS_LABEL, MIN_KILLS_CHOICES, (value) => onNumber(Number(value)));
    row.append(inner.select, words(S.KILLS_AFTER));
  } else if (kind === 'weapon') {
    inner = lineSelect(S.WEAPON_LABEL, RANGED_WEAPONS, onWeapon);
    row.append(words(S.WEAPON_BEFORE), inner.select);
  } else {
    row.append(words(S.name(kind)));
  }
  row.append(kept);
  if (S.TITLES[kind]) row.title = S.TITLES[kind];

  function show(ticks, marks) {
    box.checked = ticks.kinds.includes(kind);
    box.setAttribute('aria-label', S.name(kind, ticks));
    inner?.show(kind === 'kills' ? ticks.minKills : ticks.weapon);
    const { marked, kept: keeps } = keptOf(marks, kind, ticks);
    const enough = marked >= ENOUGH_MARKS;
    kept.classList.toggle('is-few', !enough);
    kept.textContent = '';
    if (marked) kept.textContent = enough ? S.kept(keeps, marked) : S.keptSoFar(keeps, marked);
    kept.title = marked ? S.keptTitle(keeps, marked) : '';
  }
  return { row, show };
}

/** What the line under the boxes says of learnedFrom's answer. */
function footText(learned, ticks) {
  switch (learned.state) {
    case 'none-ticked': return S.NOTHING_PLAYS;
    case 'few-marks': return S.fewMarks(ENOUGH_MARKS);
    case 'change': return S.changeWhy(learned, ticks);
    case 'fits': return S.FITS;
    default: return S.NO_CHANGE;
  }
}

/**
 * Builds the line and the boxes into `parent`, shown while `covers` (the Plays box)
 * is on Likely Keeps, which it offers until `undo` runs. `getDemos()` is the queue,
 * `persist()` saves the settings file and `onChange()` hears of an accepted offer; a
 * changed box is a `change` event, which `parent` hears of by itself.
 * @returns {{ refresh: () => void, comeIntoView: () => void }}  refresh() after the Plays
 *   box, a tick or a mark changed, comeIntoView() once `parent` is opened.
 */
export function buildLikelyKeeps(parent, { covers, getDemos, persist, onChange, undo }) {
  const choice = [...covers.options].find((o) => o.value === REVIEW_COVERS.LIKELY);
  const title = covers.title;
  choice.hidden = false;
  covers.title = S.COVERS_TITLE;
  undo.push(() => {
    choice.hidden = true;
    covers.title = title;
  });

  const area = el('div', 'demos-likely');
  const head = el('div', 'demos-likely-head');
  const said = el('span');
  const toggle = button('demos-text-btn demos-likely-toggle', S.CHANGE);
  head.append(said, toggle);
  const boxes = el('div', 'demos-likely-boxes');
  boxes.setAttribute('role', 'group');
  boxes.setAttribute('aria-label', S.LIST_LABEL);
  const list = el('div', 'demos-likely-list');
  const foot = el('div', 'demos-likely-foot');
  const why = el('span');
  why.setAttribute('role', 'status');
  const offer = button('demos-control demos-likely-offer', '');
  foot.append(why, offer);
  boxes.append(list, foot);
  area.append(head, boxes);
  parent.append(area);

  let open = false;
  // Other projects' marks, read each time the boxes come into view.
  let library = {};
  let learned = { state: 'few-marks' };
  // What the boxes were last drawn from: the list is drawn far more often than either changes.
  let drawn = { ticks: null, marks: [], curations: [] };
  // The queue's highlights drawn as marked, so one cleared since is told from one never marked.
  const wasMarked = new Set();

  function change(ticks) {
    setLikelyTicks(ticks);
    logFrontendEvent(S.ticksLog(tickedKinds(ticks), ticks));
    persist();
  }
  const lines = LIKELY_KINDS.map((kind) => buildLine(kind, {
    onTick: (k, on) => change(withChange(likelyTicks(), { change: on ? 'tick' : 'untick', kind: k })),
    onNumber: (minKills) => change({ ...likelyTicks(), minKills }),
    onWeapon: (weapon) => change({ ...likelyTicks(), weapon }),
  }));
  list.append(...lines.map((line) => line.row));
  offer.addEventListener('click', (e) => {
    // The button becomes the next offer in place, which a double click's second press hasn't read.
    if (e.detail > 1) return;
    change(withChange(likelyTicks(), learned));
    onChange();
    // The button may have gone, and the focus with it.
    if (offer.hidden) toggle.focus();
  });

  /** Whether a highlight drawn as marked has left the queue, as when another project
   *  opens: the library has heard of its mark since it was read. */
  function hasLostMarks() {
    const queued = new Set(getDemos().flatMap((demo) => demo.streaks || []));
    const gone = [...wasMarked].filter((s) => !queued.has(s));
    gone.forEach((s) => wasMarked.delete(s));
    drawn.marks.filter((s) => queued.has(s)).forEach((s) => wasMarked.add(s));
    return gone.length > 0;
  }

  /** Draws the boxes and answers how many marks they go by, and whether the library's are out of date. */
  function drawBoxes(ticks) {
    const marks = markedHighlights(getDemos(), library, (s) => wasMarked.has(s));
    const isDrawn = ticks === drawn.ticks && marks.length === drawn.marks.length
      && marks.every((s, i) => s === drawn.marks[i] && s.curation === drawn.curations[i]);
    if (isDrawn) return { count: marks.length, isStale: false };
    drawn = { ticks, marks, curations: marks.map((s) => s.curation) };
    lines.forEach((line) => line.show(ticks, marks));
    learned = learnedFrom(marks, ticks);
    const words = footText(learned, ticks);
    // Set again, a screen reader may say it again.
    if (why.textContent !== words) why.textContent = words;
    offer.hidden = learned.state !== 'change';
    offer.textContent = offer.hidden ? '' : S.changeButton(learned, ticks);
    return { count: marks.length, isStale: hasLostMarks() };
  }

  const inView = () => open && !area.hidden && !parent.hidden;

  function refresh() {
    const wasHidden = area.hidden;
    area.hidden = covers.value !== REVIEW_COVERS.LIKELY;
    if (area.hidden) return;
    const ticks = likelyTicks();
    said.textContent = open ? S.LEAD : S.summary(tickedKinds(ticks), ticks) || S.NONE_TICKED;
    toggle.textContent = open ? S.DONE : S.CHANGE;
    toggle.setAttribute('aria-expanded', String(open));
    if (open) toggle.removeAttribute('aria-label');
    else toggle.setAttribute('aria-label', S.CHANGE_LABEL);
    boxes.hidden = !open;
    if (!inView()) return;
    const { isStale } = drawBoxes(ticks);
    if (wasHidden || isStale) readLibrary();
  }

  function comeIntoView() {
    refresh();
    if (inView()) readLibrary();
  }

  async function readLibrary() {
    try {
      library = await reviewLibraryAll() ?? {};
    } catch {
      return; // ipc_bridge has shown the error; the queue's own marks still count.
    }
    if (!inView()) return;
    const startedAt = performance.now();
    const { count } = drawBoxes(likelyTicks());
    logFrontendEvent(S.learnedLog(count, Math.round(performance.now() - startedAt)));
  }
  toggle.addEventListener('click', () => {
    open = !open;
    comeIntoView();
  });
  refresh();
  return { refresh, comeIntoView };
}
