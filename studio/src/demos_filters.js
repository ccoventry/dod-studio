// demos_filters.js
// The new look's search, order and filters for the demo list (demos_page.js):
// the search box, then Group by, Sort and Filters in one row, the filters in a
// panel under it, and a chip per filter that is on. The boxes are today's own,
// moved. The kills chips can be on together, which today's one dropdown can't
// say, so they set master_pane.js's filter themselves; the others press today's
// tick boxes, which stay in the page, hidden.

import { borrow, el } from './shell_nodes.js';
import { KILLS_FILTER } from './queue_filters.js';
import { offerNewLookSorts, SORT_BY } from './queue_sort_by.js';
import { setKillsFilter } from './master_pane.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

const KILLS_CHIPS = [
  { kills: KILLS_FILTER.WITH_KILLS, label: S.FILTER_WITH_KILLS, title: S.FILTER_WITH_KILLS_TITLE },
  { kills: KILLS_FILTER.MULTI_KILL, label: S.FILTER_MULTI_KILL, title: S.FILTER_MULTI_KILL_TITLE },
  { kills: KILLS_FILTER.HEADSHOT, label: S.FILTER_HEADSHOT, title: S.FILTER_HEADSHOT_TITLE },
];

const NEW_LOOK_SORTS = [
  { value: SORT_BY.MAP, label: S.SORT_BY_MAP },
  { value: SORT_BY.PLAYER, label: S.SORT_BY_PLAYER },
];

const box = (id) => document.querySelector(id);

function button(className, text, onClick) {
  const node = el('button', className, text);
  node.type = 'button';
  node.addEventListener('click', onClick);
  return node;
}

/** Today's box for a filter, pressed as a click on it would. */
function change(input, value) {
  input.value = value;
  input.dispatchEvent(new Event('change', { bubbles: true }));
}

/**
 * Builds the rows into `parent`, which is in the page. `undo` collects what puts today's controls back.
 * @returns {{ refresh: () => void }}  refresh() after each draw of the list.
 */
export function buildDemosFilters(parent, undo) {
  const killsSelect = box('#master-kills-filter');
  const povOnly = box('#master-owner-only-cb');
  const trackedOnly = box('#master-tracked-only-cb');
  const player = box('#master-player-filter');
  const search = box('#demo-search-input');

  // The kills filters that are on, the newest last: the one today's dropdown goes back to.
  let kills = killsSelect.value === KILLS_FILTER.ALL ? [] : [killsSelect.value];
  const setKills = (next) => {
    kills = next;
    setKillsFilter(kills);
  };

  const area = el('div', 'demos-find');
  area.setAttribute('role', 'search');
  parent.append(area);
  const placeholder = search.placeholder;
  search.placeholder = S.SEARCH_PLACEHOLDER;
  undo.push(() => { search.placeholder = placeholder; });
  undo.push(borrow(search.closest('.clearable-input') ?? search, area));

  const row = el('div', 'demos-order');
  area.append(row);
  undo.push(borrow(box('#master-group-by-select').closest('label'), row));
  undo.push(borrow(box('#master-sort-by-select').closest('label'), row));
  undo.push(offerNewLookSorts(NEW_LOOK_SORTS));

  const panel = el('div', 'demos-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.FILTERS_LABEL);
  panel.hidden = true;
  const toggle = button('demos-control demos-filters-btn', '', () => open(panel.hidden));
  const open = (show) => {
    panel.hidden = !show;
    toggle.setAttribute('aria-expanded', String(show));
  };
  open(false);
  row.append(toggle);

  // Each filter: its chip in the panel, whether it is on, and how it is set.
  const filters = [
    ...KILLS_CHIPS.map(({ kills: kind, label, title }) => ({
      label,
      title: () => title,
      isOn: () => kills.includes(kind),
      set: (on) => setKills(on ? [...kills, kind] : kills.filter((k) => k !== kind)),
    })),
    {
      label: STRINGS.WORKSPACE.OWNER_ONLY_LABEL,
      title: () => STRINGS.WORKSPACE.OWNER_ONLY_TITLE,
      isOn: () => povOnly.checked,
      set: () => povOnly.click(),
    },
    {
      label: S.FILTER_MY_WORK,
      title: () => (trackedOnly.disabled ? STRINGS.WORKSPACE.TRACKED_ONLY_NONE_TITLE : S.FILTER_MY_WORK_TITLE),
      isOn: () => trackedOnly.checked,
      isOff: () => trackedOnly.disabled,
      set: () => trackedOnly.click(),
    },
  ];
  const chips = el('div', 'demos-chips');
  filters.forEach((filter) => {
    filter.chip = button('demos-chip', filter.label, () => {
      filter.set(!filter.isOn());
      refresh();
    });
    chips.append(filter.chip);
  });
  const recordedBy = el('label', 'demos-recorded-by', S.RECORDED_BY);
  undo.push(borrow(player, recordedBy));
  const actions = el('div', 'demos-panel-actions');
  const clearAll = button('demos-text-btn', S.CLEAR_FILTERS, () => {
    filters.filter((f) => f.isOn()).forEach((f) => f.set(false));
    if (player.value) change(player, '');
    refresh();
  });
  const done = button('demos-text-btn demos-done', S.CLOSE_FILTERS, () => {
    open(false);
    toggle.focus();
  });
  actions.append(clearAll, done);
  panel.append(chips, recordedBy, actions);

  const onRow = el('div', 'demos-chips demos-filters-on');
  onRow.setAttribute('role', 'group');
  onRow.setAttribute('aria-label', S.FILTERS_ON_LABEL);

  area.append(panel, onRow);

  // The labels the row of chips shows now.
  let shownOn = '';

  /** The filters that are on, as `{ label, clear }`. */
  function filtersOn() {
    const on = filters.filter((f) => f.isOn()).map((f) => ({ label: f.label, clear: () => f.set(false) }));
    if (player.value) {
      on.push({ label: S.recordedBy(player.selectedOptions[0]?.textContent ?? ''), clear: () => change(player, '') });
    }
    return on;
  }

  function onChip({ label, clear }) {
    const chip = button('demos-chip', label, () => {
      clear();
      refresh();
      // The chip is gone, and the focus with it.
      toggle.focus();
    });
    chip.setAttribute('aria-label', S.removeFilter(label));
    const cross = el('span', 'demos-chip-x', '×');
    cross.setAttribute('aria-hidden', 'true');
    chip.append(cross);
    return chip;
  }

  function refresh() {
    filters.forEach(({ chip, isOn, isOff, title }) => {
      chip.setAttribute('aria-pressed', String(isOn()));
      chip.disabled = isOff?.() ?? false;
      chip.title = title();
    });
    // "All players" and one name leave nothing to pick.
    recordedBy.hidden = player.options.length <= 2 && !player.value;
    const on = filtersOn();
    toggle.textContent = S.filtersButton(on.length);
    toggle.classList.toggle('is-on', on.length > 0);
    clearAll.disabled = on.length === 0;
    onRow.hidden = on.length === 0;
    // Left alone while the same filters are on, so a redraw takes no focus.
    const labels = on.map((f) => f.label).join('\n');
    if (labels !== shownOn) onRow.replaceChildren(...on.map(onChip));
    shownOn = labels;
  }

  undo.push(() => {
    // Today's dropdown holds one.
    killsSelect.value = kills.at(-1) ?? KILLS_FILTER.ALL;
    if (kills.length > 1) setKillsFilter(killsSelect.value);
  });
  return { refresh };
}
