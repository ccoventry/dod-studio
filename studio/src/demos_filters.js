// demos_filters.js
// The new look's search, order and filters for the demo list (demos_page.js):
// the search box, then Group by, Sort and Filters in one row, the filters in a
// panel under it, and a chip per filter that is on. The boxes are today's own,
// moved. The kills chips can be on together, which today's one dropdown can't
// say, so they set master_pane.js's filter themselves; the others press today's
// tick boxes, which stay in the page, hidden.

import { borrow, button, el, find, panelOf } from './shell_nodes.js';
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

/** Today's box for a filter, pressed as a click on it would. */
function change(input, value) {
  input.value = value;
  input.dispatchEvent(new Event('change', { bubbles: true }));
}

/** The kills filters, which can be on together. */
function killsFilters(undo) {
  const select = find('#master-kills-filter');
  // The ones that are on, the newest last: the one today's dropdown goes back to.
  let kills = select.value === KILLS_FILTER.ALL ? [] : [select.value];
  undo.push(() => {
    // Today's dropdown holds one.
    select.value = kills.at(-1) ?? KILLS_FILTER.ALL;
    if (kills.length > 1) setKillsFilter(select.value);
  });
  return KILLS_CHIPS.map(({ kills: kind, label, title }) => ({
    label,
    title: () => title,
    isOn: () => kills.includes(kind),
    set: (on) => {
      kills = on ? [...kills, kind] : kills.filter((k) => k !== kind);
      setKillsFilter(kills);
    },
  }));
}

/** Every filter with a chip in the panel: `{ label, title, isOn, isOff, set }`,
 *  `isOff` for one that can't be picked now. */
function chipFilters(undo) {
  const povOnly = find('#master-owner-only-cb');
  const trackedOnly = find('#master-tracked-only-cb');
  return [
    ...killsFilters(undo),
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
}

/** The search box and the row under it, which it answers. */
function buildFindRow(area, undo) {
  const search = find('#demo-search-input');
  const placeholder = search.placeholder;
  search.placeholder = S.SEARCH_PLACEHOLDER;
  undo.push(() => { search.placeholder = placeholder; });
  undo.push(borrow(search.closest('.clearable-input') ?? search, area));

  const row = el('div', 'demos-order');
  area.append(row);
  undo.push(borrow(find('#master-group-by-select').closest('label'), row));
  undo.push(borrow(find('#master-sort-by-select').closest('label'), row));
  undo.push(offerNewLookSorts(NEW_LOOK_SORTS));
  return row;
}

/**
 * The panel with a chip per filter and the player box. `filtersOn()` is every
 * filter that is on; `onChange()` hears of each one set here.
 * @returns {{ panel: HTMLElement, done: HTMLElement, refresh: Function }}  refresh(on count)
 */
function buildPanel({ filters, player, filtersOn, onChange, undo }) {
  const panel = el('div', 'demos-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.FILTERS_LABEL);
  const chips = el('div', 'demos-chips');
  const buttons = filters.map((filter) => button('demos-chip', filter.label, {
    onClick: () => {
      filter.set(!filter.isOn());
      onChange();
    },
  }));
  chips.append(...buttons);
  const recordedBy = el('label', 'demos-recorded-by', S.RECORDED_BY);
  undo.push(borrow(player, recordedBy));
  const clearAll = button('demos-text-btn', S.CLEAR_FILTERS, {
    onClick: () => {
      filtersOn().forEach(({ clear }) => clear());
      onChange();
      // With nothing left to clear the button is off, and the focus would go with it.
      done.focus();
    },
  });
  const done = button('demos-text-btn demos-done', S.CLOSE_FILTERS);
  const actions = el('div', 'demos-panel-actions');
  actions.append(clearAll, done);
  panel.append(chips, recordedBy, actions);

  function refresh(onCount) {
    filters.forEach(({ isOn, isOff, title }, i) => {
      buttons[i].setAttribute('aria-pressed', String(isOn()));
      buttons[i].disabled = isOff?.() ?? false;
      buttons[i].title = title();
    });
    // "All players" alone leaves nothing to pick.
    recordedBy.hidden = player.options.length <= 1 && !player.value;
    clearAll.disabled = onCount === 0;
  }
  return { panel, done, refresh };
}

/** The row with a chip per filter that is on; pressing one takes it off, then `onRemove()`. */
function buildOnRow(onRemove) {
  const row = el('div', 'demos-chips demos-filters-on');
  row.setAttribute('role', 'group');
  row.setAttribute('aria-label', S.FILTERS_ON_LABEL);
  // The labels it shows now.
  let shown = '';

  function chip({ label, clear }) {
    const node = button('demos-chip', '', {
      onClick: () => {
        clear();
        onRemove();
      },
    });
    node.setAttribute('aria-label', S.removeFilter(label));
    // One line, however many names a player used: the rest is in the tooltip.
    node.title = label;
    const cross = el('span', 'demos-chip-x', '×');
    cross.setAttribute('aria-hidden', 'true');
    node.append(el('span', 'demos-chip-text', label), cross);
    return node;
  }

  function refresh(on) {
    row.hidden = on.length === 0;
    // Left alone while the same filters are on, so a redraw takes no focus.
    const labels = on.map((f) => f.label).join('\n');
    if (labels !== shown) row.replaceChildren(...on.map(chip));
    shown = labels;
  }
  return { row, refresh };
}

/**
 * Builds the rows into `parent`, which is in the page. `undo` collects what puts today's controls back.
 * @returns {{ refresh: () => void }}  refresh() after each draw of the list.
 */
export function buildDemosFilters(parent, undo) {
  const area = el('div', 'demos-find');
  area.setAttribute('role', 'search');
  parent.append(area);
  const row = buildFindRow(area, undo);

  const player = find('#master-player-filter');
  const filters = chipFilters(undo);
  /** The filters that are on, as `{ label, clear }`. */
  function filtersOn() {
    const on = filters.filter((f) => f.isOn()).map((f) => ({ label: f.label, clear: () => f.set(false) }));
    if (player.value) {
      on.push({ label: S.recordedBy(player.selectedOptions[0]?.textContent ?? ''), clear: () => change(player, '') });
    }
    return on;
  }

  const toggle = button('demos-control demos-filters-btn', '');
  row.append(toggle);
  const { panel, done, refresh: refreshPanel } = buildPanel({ filters, player, filtersOn, onChange: refresh, undo });
  const open = panelOf(toggle, panel);
  done.addEventListener('click', () => {
    open(false);
    toggle.focus();
  });
  const { row: onRow, refresh: refreshOnRow } = buildOnRow(() => {
    refresh();
    // The chip is gone, and the focus with it.
    toggle.focus();
  });
  area.append(panel, onRow);

  function refresh() {
    const on = filtersOn();
    toggle.textContent = S.filtersButton(on.length);
    toggle.classList.toggle('is-on', on.length > 0);
    refreshPanel(on.length);
    refreshOnRow(on);
  }
  return { refresh };
}
