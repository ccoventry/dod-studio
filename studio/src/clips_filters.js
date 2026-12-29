// clips_filters.js
// What is over the new look's clip list: the tabs by status in the header, then the
// search with Sort and Filters beside it. Recorded by and Demo are in the panel Filters
// opens, and a line under it names the ones that are on. They are the page's own, and
// forgotten with it: the project's clips are not changed by what is shown of them.

import { button, el, panelOf } from './shell_nodes.js';
import { CLIP_SORT, CLIP_TABS, demoChoice, MAYBE_TAB, NO_RECORDER, tabCounts } from './clips_page_logic.js';
import { recorderText } from './demos_page_logic.js';
import { buildOnRow } from './filters_on_row.js';
import { groupPlayers } from './player_filter.js';
import { createSearchableSelect } from './searchable_select.js';
import { statusColor } from './status_colors.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const SORTS = [
  [CLIP_SORT.DEMOS, S.SORT_DEMOS],
  [CLIP_SORT.NAME, S.SORT_NAME],
  [CLIP_SORT.KILLS, S.SORT_KILLS],
  [CLIP_SORT.TAKE, S.SORT_TAKE],
  [CLIP_SORT.STATUS, S.SORT_STATUS],
];

/** The tabs, each with how many clips it lists; Maybe is there once there are some. */
export function buildTabs(parent, onPick) {
  const bar = el('div', 'clips-tabs');
  bar.setAttribute('role', 'group');
  bar.setAttribute('aria-label', S.TABS_LABEL);
  const tabs = CLIP_TABS.map(({ id, label }) => {
    const count = el('span', 'clips-tab-count');
    const tab = button('clips-tab', label, { onClick: () => onPick(id) });
    if (id === MAYBE_TAB) tab.classList.add('clips-tab-maybe');
    else if (id) tab.style.setProperty('--clip-status', statusColor(id));
    tab.append(count);
    bar.append(tab);
    return { id, tab, count };
  });
  parent.append(bar);
  /** `clips` are the ones the filters let through, `hasMaybes` whether there are any at all. */
  return (clips, open, hasMaybes) => {
    const counts = tabCounts(clips);
    tabs.forEach(({ id, tab, count }) => {
      count.textContent = counts[id];
      tab.setAttribute('aria-pressed', String(id === open));
      if (id === MAYBE_TAB) tab.hidden = !hasMaybes && open !== MAYBE_TAB;
    });
  };
}

/** A box with its word before it, `Sort: demo order`. */
function labelledSelect(parent, className, label) {
  const holder = el('label', className);
  const select = el('select');
  holder.append(el('span', '', label), select);
  parent.append(holder);
  return select;
}

/** Gives `select` these `[value, text]` choices, keeping the one picked while it is there. */
function fillChoices(select, choices) {
  const key = JSON.stringify(choices);
  // An open list would close.
  if (select.dataset.choices === key || select === document.activeElement) return;
  select.dataset.choices = key;
  const { value } = select;
  select.replaceChildren(...choices.map(([id, text]) => new Option(text, id)));
  select.value = choices.some(([id]) => id === value) ? value : choices[0][0];
}

/** The Demo box, which can be typed in, as a project can have hundreds of them. `half` is
 *  a half in parts that was picked, a choice of its own until another demo is. */
function buildDemoBox(parent, onChange) {
  const holder = el('div', 'clips-filter');
  const word = el('span', '', S.DEMO);
  const input = el('input');
  input.type = 'text';
  input.setAttribute('aria-label', S.DEMO);
  holder.append(word, input);
  parent.append(holder);
  let value = '';
  let half = null;
  let options = [];
  // The choices the box has, so an open list isn't drawn again at a render's news.
  let filled = '';
  const set = (to) => {
    value = to;
    if (half && value !== half.value) half = null;
    box.setValue(value);
  };
  const box = createSearchableSelect(input, { onPick: (to) => { set(to); onChange(); }, noMatch: S.NO_SUCH_DEMO });

  return {
    get value() { return value; },
    text: () => options.find((option) => option.value === value)?.text ?? '',
    set,
    pick({ paths, name }) {
      const demo = demoChoice(paths);
      if (paths.length > 1) half = { value: demo, text: name };
      set(demo);
    },
    /** With a clip of each demo there is to pick from. */
    fill(demos) {
      options = [
        { value: '', text: S.ALL_DEMOS },
        ...(half ? [half] : []),
        ...demos.map(({ demo }) => ({ value: demo.path, text: demo.name || demo.path, title: demo.path })),
      ];
      // Its last clip can be gone.
      if (!options.some((option) => option.value === value)) set('');
      const key = JSON.stringify(options);
      if (key !== filled) box.setOptions(options);
      filled = key;
    },
  };
}

/** One clip of each demo that has any. */
const demosOf = (clips) => [...new Map(clips.map((clip) => [clip.demo.path, clip])).values()];

/**
 * @param {HTMLElement} parent
 * @param {() => void} onChange  after each change of them
 * @returns {{ refresh: (clips) => void, value: () => object, sort: () => string, isOn: () => boolean, clear: () => void, empty: () => void, pickDemos: Function, focus: () => void }}
 *   refresh() with all the page's clips, for the players and demos to pick from; isOn():
 *   the search or a filter leaves some out; clear() takes them all off as a press would;
 *   empty() does so without a word to onChange, and so does
 *   pickDemos({ paths, name }, clips), which then shows only those demos' clips: one
 *   demo's, or a half's in parts, called `name`; focus() goes to the search.
 */
export function buildClipsFilters(parent, onChange) {
  const row = el('div', 'clips-find');
  row.setAttribute('role', 'search');
  const search = el('input', 'clips-search');
  search.type = 'search';
  search.placeholder = S.SEARCH_PLACEHOLDER;
  search.setAttribute('aria-label', S.SEARCH_LABEL);
  search.addEventListener('input', onChange);
  row.append(search);
  const sort = labelledSelect(row, 'clips-sort', S.SORT);
  sort.addEventListener('change', onChange);
  fillChoices(sort, SORTS);
  const toggle = button('clips-filters-btn');
  row.append(toggle);

  const panel = el('div', 'clips-filter-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.FILTERS_LABEL);
  const recorder = labelledSelect(panel, 'clips-filter', S.RECORDED_BY);
  recorder.addEventListener('change', onChange);
  const demo = buildDemoBox(panel, onChange);
  const clearAll = button('clips-text-btn', S.CLEAR_FILTERS, { onClick: () => { clear(); done.focus(); } });
  const done = button('clips-text-btn', S.CLOSE_FILTERS, { onClick: () => { open(false); toggle.focus(); } });
  const actions = el('div', 'clips-filter-actions');
  actions.append(clearAll, done);
  panel.append(actions);
  const open = panelOf(toggle, panel);

  const { row: onRow, refresh: refreshOnRow } = buildOnRow({
    label: S.FILTERS_ON_LABEL, removeLabel: S.removeFilter,
    // Its word is gone, and the focus with it.
    onRemove: () => { onChange(); toggle.focus(); },
  });
  parent.append(row, panel, onRow);

  const value = () => ({ search: search.value, recorder: recorder.value, demo: demo.value });

  /** Those of the panel that are on. */
  const filtersOn = () => [
    recorder.value && { label: S.recordedBy(recorder.selectedOptions[0]?.textContent ?? ''), clear: () => { recorder.value = ''; } },
    demo.value && { label: demo.text(), clear: () => demo.set('') },
  ].filter(Boolean);

  function empty() {
    search.value = '';
    recorder.value = '';
    demo.set('');
  }

  function clear() {
    empty();
    onChange();
  }

  function pickDemos(pick, clips) {
    empty();
    demo.pick(pick);
    refresh(clips);
  }

  function refresh(clips) {
    const demos = demosOf(clips);
    const players = groupPlayers(demos.filter((clip) => clip.recorder !== NO_RECORDER).map((clip) => ({ id: clip.recorder, name: clip.recorderName })));
    const unnamed = demos.find((clip) => clip.recorder === NO_RECORDER);
    fillChoices(recorder, [
      ['', S.ANYONE],
      ...players.map(({ id, names }) => [id, names[0] || id]),
      ...(unnamed ? [[NO_RECORDER, recorderText(unnamed.demo, null)]] : []),
    ]);
    demo.fill(demos);
    const on = filtersOn();
    toggle.textContent = S.filtersButton(on.length);
    toggle.classList.toggle('is-on', on.length > 0);
    clearAll.disabled = !isOn();
    refreshOnRow(on);
  }

  const isOn = () => Object.values(value()).some((text) => text.trim());

  return { refresh, value, sort: () => sort.value, isOn, clear, empty, pickDemos, focus: () => search.focus() };
}
