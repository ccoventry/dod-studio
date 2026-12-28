// demos_page.js
// The new look's Demos list, the left side of the Demos page: a header, the scan's
// line, the search and filters (demos_filters.js), the tick bar (demos_tick_bar.js),
// then the queue with a card per demo (demo_card.js). The queue itself is
// master_pane.js's, and every control here is today's own, moved or pressed, so what
// each does is decided in one place. Off, everything is back where it was.

import { borrow, el } from './shell_nodes.js';
import { createContextMenu } from './context_menu.js';
import { createDemoCards } from './demo_card.js';
import { createCrashedMaps } from './demos_crashed_maps.js';
import { buildDemosFilters } from './demos_filters.js';
import { buildTickBar } from './demos_tick_bar.js';
import { footText } from './demos_page_logic.js';
import { getVisibleDemos, setQueueLook } from './master_pane.js';
import { queueTotals } from './queue_totals.js';
import { clipsOf, takenUids } from './take_index.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

const box = (id) => document.querySelector(id);

function button(className, text, title) {
  const node = el('button', className, text);
  node.type = 'button';
  node.title = title;
  return node;
}

// Each part goes into the page before it borrows, so a control it has just moved
// is still found by its id.

/** "+ Add demos" and what it opens: today's three add buttons and their subfolders box. */
function buildAddMenu(parent, undo) {
  const holder = el('div', 'demos-add');
  const toggle = button('demos-control demos-add-btn', S.ADD_BUTTON, S.ADD_TITLE);
  const panel = el('div', 'demos-panel demos-add-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.ADD_PANEL_LABEL);
  const adds = ['#add-files-btn', '#add-folder-btn', '#find-by-player-btn'].map(box);
  adds.forEach((add) => undo.push(borrow(add, panel)));
  undo.push(borrow(box('#scan-include-subfolders').closest('label'), panel));
  const open = (show) => {
    panel.hidden = !show;
    toggle.setAttribute('aria-expanded', String(show));
  };
  open(false);
  toggle.addEventListener('click', () => open(panel.hidden));
  const closeAfterAdd = () => open(false);
  adds.forEach((add) => add.addEventListener('click', closeAfterAdd));
  const outside = (e) => { if (!holder.contains(e.target)) open(false); };
  document.addEventListener('pointerdown', outside, true);
  holder.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || panel.hidden) return;
    e.stopPropagation();
    open(false);
    toggle.focus();
  });
  undo.push(() => {
    document.removeEventListener('pointerdown', outside, true);
    adds.forEach((add) => add.removeEventListener('click', closeAfterAdd));
  });
  holder.append(toggle, panel);
  parent.append(holder);
}

/** The list's own ⋯ menu: today's three Clear buttons, pressed where they are. */
function buildListMenu(parent) {
  const menu = createContextMenu();
  const toggle = button('demos-control demos-icon-btn', '⋯', S.LIST_MENU_LABEL);
  toggle.setAttribute('aria-label', S.LIST_MENU_LABEL);
  toggle.setAttribute('aria-haspopup', 'menu');
  const item = (id, label, title, reason, danger = false) => {
    const target = box(id);
    return { label, title, danger, disabled: target.disabled ? reason : false, onSelect: () => target.click() };
  };
  toggle.addEventListener('click', (e) => {
    const at = toggle.getBoundingClientRect();
    menu.open({
      at: { x: at.left, y: at.bottom + 4 },
      label: S.LIST_MENU_LABEL,
      // A key press, which has no pointer to wait for.
      focusFirst: e.detail === 0,
      items: [
        item('#clear-untracked-btn', S.REMOVE_NO_WORK, S.REMOVE_NO_WORK_TITLE, S.LIST_EMPTY),
        item('#clear-selected-btn', S.REMOVE_TICKED, S.REMOVE_TICKED_TITLE, S.REMOVE_TICKED_NONE),
        { separator: true },
        item('#clear-all-btn', S.REMOVE_ALL, S.REMOVE_ALL_TITLE, S.LIST_EMPTY, true),
      ],
    });
  });
  parent.append(toggle);
}

function buildHeader(parent, undo) {
  const header = el('div', 'demos-header');
  parent.append(header);
  header.append(el('h1', 'demos-title', STRINGS.NEW_UI.PAGES.DEMOS));
  undo.push(borrow(box('#teams-btn'), header));
  buildListMenu(header);
  buildAddMenu(header, undo);
}

/** The scan's line and bar, there while a scan runs and with what it found until that is closed. */
function buildScanLine(parent, undo) {
  const area = el('div', 'demos-scan');
  parent.append(area);
  const status = box('#scan-status');
  const line = status.closest('.scan-status-row');
  undo.push(borrow(line, area), borrow(box('#cancel-scan-btn'), line), borrow(box('#scan-progress'), area));
  const spinner = box('#scan-spinner');
  // What the closed line said: it comes back with other words.
  let closed = STRINGS.WORKSPACE.SCAN_STATUS_READY;
  const close = button('demos-text-btn demos-scan-close', '×', S.HIDE_SCAN_LINE);
  close.setAttribute('aria-label', S.HIDE_SCAN_LINE);
  const update = () => {
    const busy = spinner.style.display !== 'none';
    const text = status.textContent;
    if (busy || text !== closed) closed = STRINGS.WORKSPACE.SCAN_STATUS_READY;
    area.hidden = !busy && text === closed;
    close.hidden = busy;
  };
  close.addEventListener('click', () => {
    closed = status.textContent;
    update();
  });
  line.append(close);
  undo.push(() => close.remove());
  const observer = new MutationObserver(update);
  observer.observe(status, { childList: true });
  observer.observe(spinner, { attributeFilter: ['style'] });
  undo.push(() => observer.disconnect());
  update();
}

/**
 * @param {object} app  getDemos() the queue, getTakeIndex() the project's takes.
 * @returns {{ show: () => void, hide: () => void }}  Each does nothing when the
 *   page is already that way.
 */
export function createDemosPage({ getDemos, getTakeIndex }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;

  function show() {
    if (undo) return;
    undo = [];
    const pane = box('#master-pane');
    const list = pane.querySelector('.table-wrapper');
    const page = el('div', 'demos-page');
    pane.prepend(page);
    buildHeader(page, undo);
    buildScanLine(page, undo);
    const filters = buildDemosFilters(page, undo);
    const tickBar = buildTickBar(page, { getDemos, undo });
    const drop = el('div', 'demos-drop');
    const foot = el('div', 'demos-foot');
    list.append(drop);
    list.after(foot);
    undo.push(() => [page, drop, foot].forEach((node) => node.remove()));

    // The take index as a set, made once per draw.
    let taken = null;
    const clips = (demo) => clipsOf(demo, taken ??= takenUids(getTakeIndex()));
    const crashed = createCrashedMaps({ redraw: () => { if (undo) setQueueLook(look); } });
    let waiting = false;
    function refresh(same) {
      waiting = false;
      if (!undo) return;
      const total = getDemos().length;
      filters.refresh();
      tickBar.refresh();
      const shown = getVisibleDemos();
      const words = footText({ totals: queueTotals(shown, same), total, clips: shown.reduce((sum, d) => sum + clips(d).length, 0) });
      foot.textContent = words.text;
      foot.title = words.title;
      foot.hidden = total === 0;
      drop.textContent = total ? S.DROP_HERE : S.EMPTY;
      pane.classList.toggle('demos-none', total === 0);
      crashed.look(getDemos());
    }
    const look = {
      ...createDemoCards({ clipsOf: clips, crashedMap: crashed.chipFor }),
      // Once after the draw or the ticks it heard of, however many there were.
      changed({ same }) {
        taken = null;
        if (waiting) return;
        waiting = true;
        queueMicrotask(() => refresh(same));
      },
    };
    // A crash is remembered when Studio is back in front after it.
    const lookAgain = () => crashed.look(getDemos(), { again: true });
    window.addEventListener('focus', lookAgain);
    undo.push(() => {
      window.removeEventListener('focus', lookAgain);
      pane.classList.remove('demos-none');
    });
    setQueueLook(look);
    refresh(undefined);
  }

  function hide() {
    if (!undo) return;
    const steps = undo.reverse();
    undo = null;
    steps.forEach((step) => step());
    setQueueLook(null);
  }

  return { show, hide };
}
