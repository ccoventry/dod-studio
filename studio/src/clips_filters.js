// clips_filters.js
// What is over the new look's clip list: the tabs by status in the header, then the
// search, Recorded by, Demo and Sort. They are the page's own, and forgotten with it:
// the project's clips are not changed by what is shown of them.

import { button, el } from './shell_nodes.js';
import { CLIP_SORT, CLIP_TABS, demoChoice, NO_RECORDER, tabCounts } from './clips_page_logic.js';
import { recorderText } from './demos_page_logic.js';
import { groupPlayers } from './player_filter.js';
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

/** The tabs, each with how many clips it lists. */
export function buildTabs(parent, onPick) {
  const bar = el('div', 'clips-tabs');
  bar.setAttribute('role', 'group');
  bar.setAttribute('aria-label', S.TABS_LABEL);
  const tabs = CLIP_TABS.map(({ id, label }) => {
    const count = el('span', 'clips-tab-count');
    const tab = button('clips-tab', label, { onClick: () => onPick(id) });
    if (id) tab.style.setProperty('--clip-status', statusColor(id));
    tab.append(count);
    bar.append(tab);
    return { id, tab, count };
  });
  parent.append(bar);
  return (clips, open) => {
    const counts = tabCounts(clips);
    tabs.forEach(({ id, tab, count }) => {
      count.textContent = counts[id];
      tab.setAttribute('aria-pressed', String(id === open));
    });
  };
}

/** A box with its word before it, `Demo: all demos`. */
function labelledSelect(parent, label, onChange) {
  const holder = el('label', 'clips-select');
  const select = el('select');
  select.addEventListener('change', onChange);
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

/**
 * @param {HTMLElement} parent
 * @param {() => void} onChange  after each change of them
 * @returns {{ refresh: (clips) => void, value: () => object, sort: () => string, empty: () => void, pickDemos: Function }}
 *   refresh() with all the page's clips, for the players and demos to pick from; empty()
 *   clears the search and the filters without a word to onChange, and so does
 *   pickDemos({ paths, name }, clips), which then shows only those demos' clips: one
 *   demo's, or a half's in parts, called `name`.
 */
export function buildClipsFilters(parent, onChange) {
  const row = el('div', 'clips-find');
  const search = el('input', 'clips-search');
  search.type = 'search';
  search.placeholder = S.SEARCH_PLACEHOLDER;
  search.title = S.SEARCH_TITLE;
  search.setAttribute('aria-label', S.SEARCH_PLACEHOLDER);
  search.addEventListener('input', onChange);
  row.append(search);
  const recorder = labelledSelect(row, S.RECORDED_BY, onChange);
  const demo = labelledSelect(row, S.DEMO, onChange);
  const sort = labelledSelect(row, S.SORT, onChange);
  fillChoices(sort, SORTS);
  const clearBtn = button('clips-text-btn', S.CLEAR_FILTERS, { onClick: () => { empty(); onChange(); search.focus(); } });
  row.append(clearBtn);
  parent.append(row);

  const value = () => ({ search: search.value, recorder: recorder.value, demo: demo.value });

  // A half in parts that was picked, `[value, name]`: a choice of its own until another demo is picked.
  let half = null;

  function empty() {
    [search, recorder, demo].forEach((box) => { box.value = ''; });
    half = null;
  }

  function pickDemos({ paths, name }, clips) {
    empty();
    if (paths.length > 1) half = [demoChoice(paths), name];
    fillDemos(clips);
    demo.value = demoChoice(paths);
  }

  const demosOf = (clips) => [...new Map(clips.map((clip) => [clip.demo.path, clip])).values()];

  function fillDemos(clips) {
    if (half && demo.value && demo.value !== half[0]) half = null;
    fillChoices(demo, [['', S.ALL_DEMOS], ...(half ? [half] : []), ...demosOf(clips).map((clip) => [clip.demo.path, clip.demo.name || clip.demo.path])]);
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
    fillDemos(clips);
    clearBtn.hidden = !Object.values(value()).some((text) => text.trim());
  }

  return { refresh, value, sort: () => sort.value, empty, pickDemos };
}
