// queue_sort_by.js
// The Master Demo Queue's Sort by dropdown: the order of the shown demos, and
// with Group by on, their order inside each group (groups keep the order
// queue_group_by.js gives them). Like grouping it only orders the rows, and
// the demos of a review with them (#1741): which demos are shown, and which
// ones Review highlights and the bulk actions act on, stay getVisibleDemos'
// job. The pure parts come first, so they can be tested on their own.

import { groupPlayers } from './player_filter.js';
import { listedStreaks } from './queue_filters.js';

export const SORT_BY = {
  ADDED: 'added',
  NAME: 'name',
  NEWEST: 'newest',
  OLDEST: 'oldest',
  HIGHLIGHTS: 'highlights',
  // Offered by the new look's list only (offerNewLookSorts).
  MAP: 'map',
  PLAYER: 'player',
};

/** Where the choice is kept: a per-install view preference, not project data. */
const SORT_BY_STORE_KEY = 'dodstudio.queueSortBy';

/** A stored or picked value as a SORT_BY value; anything unknown is Added. */
export function parseSortBy(value) {
  return Object.values(SORT_BY).includes(value) ? value : SORT_BY.ADDED;
}

const byName = (a, b) =>
  String(a.name || '').localeCompare(String(b.name || ''), undefined, { sensitivity: 'base', numeric: true });

// Demos without a date go last either way.
const dateOf = (d) => (Number.isFinite(d.modified_unix_secs) ? d.modified_unix_secs : null);
const byDate = (newestFirst) => (a, b) => {
  const x = dateOf(a);
  const y = dateOf(b);
  if (x === null || y === null) return (x === null) - (y === null);
  return newestFirst ? y - x : x - y;
};

/** By a text, demos without one last. */
const byText = (textOf) => (a, b) => {
  const x = textOf(a);
  const y = textOf(b);
  if (!x || !y) return (!x) - (!y);
  return x.localeCompare(y, undefined, { sensitivity: 'base', numeric: true });
};

/** By the player who recorded each, in the player box's order: by id, so a changed
 *  name splits nobody up. Demos without one last. */
function byPlayer(demos, recorderOf) {
  const players = groupPlayers(demos.map(recorderOf));
  const placeOf = new Map(players.map(({ id }, i) => [id, i]));
  const place = (demo) => placeOf.get(recorderOf(demo)?.id) ?? players.length;
  return (a, b) => place(a) - place(b);
}

const COMPARE = {
  [SORT_BY.NAME]: byName,
  [SORT_BY.NEWEST]: byDate(true),
  [SORT_BY.OLDEST]: byDate(false),
  [SORT_BY.HIGHLIGHTS]: (a, b) => listedStreaks(b).length - listedStreaks(a).length,
  [SORT_BY.MAP]: byText((d) => String(d.map_name || '').trim()),
};

/**
 * `demos` in `by`'s order, as a new array. Added is the queue's own order (the
 * order demos went in). Ties keep the queue's order, then fall back to name.
 * `recorderOf(demo)`: who recorded a POV demo (`{ id, name }`) or null, for
 * Player's order; the others don't need it.
 */
export function sortDemos(demos, by, { recorderOf = () => null } = {}) {
  const list = [...(demos || [])];
  const order = parseSortBy(by);
  const compare = order === SORT_BY.PLAYER ? byPlayer(list, recorderOf) : COMPARE[order];
  if (!compare) return list;
  const at = new Map(list.map((d, i) => [d, i]));
  return list.sort((a, b) => compare(a, b) || (compare === byName ? 0 : byName(a, b)) || at.get(a) - at.get(b));
}

// What master_pane.js reads at render time.
let current = SORT_BY.ADDED;

/** The queue's current order, a SORT_BY value. */
export function currentSortBy() {
  return current;
}

function readStored() {
  try { return localStorage.getItem(SORT_BY_STORE_KEY); } catch { return null; }
}

function store(value) {
  try { localStorage.setItem(SORT_BY_STORE_KEY, value); } catch { /* storage unavailable */ }
}

const sortSelect = () => document.querySelector('#master-sort-by-select');

/** Takes up the stored choice, or Order added when the dropdown doesn't offer it. */
function restoreChoice(select) {
  const stored = parseSortBy(readStored());
  current = !select || [...select.options].some((o) => o.value === stored) ? stored : SORT_BY.ADDED;
  if (select) select.value = current;
}

/**
 * Adds the new look's own orders, `[{ value, label }]`, to the dropdown and takes
 * up a stored one; draws nothing. The answer takes them out again, and one still
 * picked goes back to Order added.
 */
export function offerNewLookSorts(orders) {
  const select = sortSelect();
  const added = orders.map(({ value, label }) => new Option(label, value));
  select.append(...added);
  restoreChoice(select);
  return () => {
    if (orders.some((o) => o.value === current)) {
      current = SORT_BY.ADDED;
      store(current);
    }
    added.forEach((option) => option.remove());
    select.value = current;
  };
}

/** Wires the Sort by dropdown (`#master-sort-by-select`) and restores the last choice. */
export function createQueueSortBy({ renderQueue }) {
  const select = sortSelect();
  restoreChoice(select);
  select?.addEventListener('change', (e) => {
    current = parseSortBy(e.target.value);
    store(current);
    renderQueue();
  });
}
