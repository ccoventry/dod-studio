// demos_page.js
// The new look's Demos list, the left side of the Demos page: a header, the scan's
// line, the search and filters (demos_filters.js), Review (demos_review_row.js), the tick
// bar (demos_tick_bar.js), then the queue with a card per demo (demo_card.js). The queue itself is
// master_pane.js's, and every control here is today's own, moved or pressed, so what
// each does is decided in one place. Off, everything is back where it was.

import { borrow, button, el, find, panelOf, retext } from './shell_nodes.js';
import { refreshLaunchGuard } from './capture_pane.js';
import { createContextMenu } from './context_menu.js';
import { createDemoCards } from './demo_card.js';
import { sayInstead } from './instead_words.js';
import { createCrashedMaps } from './demos_crashed_maps.js';
import { buildDemosFilters } from './demos_filters.js';
import { buildReviewRow } from './demos_review_row.js';
import { buildTickBar } from './demos_tick_bar.js';
import { withCommas } from './number_text.js';
import { getVisibleDemos, setQueueLook } from './master_pane.js';
import { queueTotals } from './queue_totals.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

/** How long the scan's line says that a project opened. */
const OPENED_LINE_MS = 6000;

// Each part goes into the page before it borrows, so a control it has just moved
// is still found by its id.

/** "+ Add demos" and what it opens: today's three add buttons and their subfolders box. */
function buildAddMenu(parent, undo) {
  const holder = el('div', 'demos-add');
  const toggle = button('demos-control demos-add-btn', S.ADD_BUTTON, { title: S.ADD_TITLE });
  const panel = el('div', 'demos-panel demos-add-panel');
  panel.setAttribute('role', 'group');
  panel.setAttribute('aria-label', S.ADD_PANEL_LABEL);
  const adds = ['#add-files-btn', '#add-folder-btn', '#find-by-player-btn'].map(find);
  adds.forEach((add) => undo.push(borrow(add, panel)));
  undo.push(borrow(find('#scan-include-subfolders').closest('label'), panel));
  const open = panelOf(toggle, panel);
  const closeAfterAdd = () => {
    // Before the button that has the focus goes.
    if (panel.contains(document.activeElement)) toggle.focus();
    open(false);
  };
  // First of its listeners: today's own can disable the button, which loses the focus.
  adds.forEach((add) => add.addEventListener('click', closeAfterAdd, true));
  // It floats over the search and Review, so it goes once the pointer or Tab is elsewhere.
  const outside = (e) => { if (!holder.contains(e.target)) open(false); };
  document.addEventListener('pointerdown', outside, true);
  holder.addEventListener('focusout', (e) => { if (e.relatedTarget && !holder.contains(e.relatedTarget)) open(false); });
  undo.push(() => {
    document.removeEventListener('pointerdown', outside, true);
    adds.forEach((add) => add.removeEventListener('click', closeAfterAdd, true));
  });
  holder.append(toggle, panel);
  parent.append(holder);
}

/** The list's own ⋯ menu: Teams and today's three Clear buttons, pressed where they are. */
function buildListMenu(parent) {
  const menu = createContextMenu();
  const toggle = button('demos-control demos-icon-btn', '⋯', { title: S.LIST_MENU_LABEL });
  toggle.setAttribute('aria-label', S.LIST_MENU_LABEL);
  toggle.setAttribute('aria-haspopup', 'menu');
  const item = (id, { label, title, reason, danger = false }) => {
    const target = find(id);
    // A capture batch holds it, with its reason as the tooltip (batch_guard.js).
    const held = target.getAttribute('aria-disabled') === 'true' && target.title;
    return { label, title, danger, disabled: held || (target.disabled && reason), onSelect: () => target.click() };
  };
  toggle.addEventListener('click', (e) => {
    const at = toggle.getBoundingClientRect();
    menu.open({
      at: { x: at.left, y: at.bottom + 4 },
      label: S.LIST_MENU_LABEL,
      // A key press, which has no pointer to wait for.
      focusFirst: e.detail === 0,
      items: [
        item('#teams-btn', { label: find('#teams-btn').textContent, title: find('#teams-btn').title, reason: true }),
        { separator: true },
        item('#clear-untracked-btn', { label: S.CLEAR_NO_WORK, title: S.CLEAR_NO_WORK_TITLE, reason: S.LIST_EMPTY }),
        item('#clear-selected-btn', { label: S.CLEAR_TICKED, title: S.CLEAR_TICKED_TITLE, reason: S.CLEAR_TICKED_NONE }),
        { separator: true },
        item('#clear-all-btn', { label: S.CLEAR_ALL, title: S.CLEAR_ALL_TITLE, reason: S.LIST_EMPTY, danger: true }),
      ],
    });
  });
  parent.append(toggle);
}

function buildHeader(parent, undo) {
  const header = el('div', 'demos-header');
  parent.append(header);
  header.append(el('h1', 'demos-title', STRINGS.NEW_UI.PAGES.DEMOS));
  buildListMenu(header);
  buildAddMenu(header, undo);
}

/** Has the app say this page's words, with the capture bar's sizes said again in them:
 *  they are otherwise only drawn with the next change to the queue or the folders. The
 *  free space is changed where it stands: folder_pools.js would ask the drives again,
 *  and a drive that is asleep or on a network answers late. */
function sayPageWords(undo) {
  const free = find('#export-pool-free-indicator');
  // Last of what is undone, so after today's words are back.
  undo.push(() => {
    refreshLaunchGuard();
    free.textContent = free.textContent.replace(/(\d),(?=\d{3})/g, '$1');
  });
  undo.push(sayInstead(S.INSTEAD));
  refreshLaunchGuard();
  free.textContent = free.textContent.replace(/\d{4,}/, withCommas);
}

/** Cancel goes when the scan ends or is cancelled: a focus it had goes to the search. */
function keepCancelFocus(undo) {
  const cancel = find('#cancel-scan-btn');
  let onCancel = false;
  // Leaving it is a blur too, but not one that comes of the button going off, or of
  // another window coming up: there the button is still the page's focus.
  const stillOn = () => cancel.disabled || document.activeElement === cancel;
  const setOnCancel = (e) => { onCancel = e.type === 'focus' || (onCancel && stillOn()); };
  ['focus', 'blur'].forEach((type) => cancel.addEventListener(type, setOnCancel));
  const observer = new MutationObserver(() => {
    if (!cancel.disabled || !onCancel) return;
    find('#demo-search-input').focus();
    onCancel = false;
  });
  observer.observe(cancel, { attributeFilter: ['disabled'] });
  undo.push(() => {
    observer.disconnect();
    ['focus', 'blur'].forEach((type) => cancel.removeEventListener(type, setOnCancel));
  });
}

/**
 * The scan's line and bar, there while a scan runs and with what it found until
 * that is closed. `onStep(busy)` hears of each change, `busy` while it runs.
 */
function buildScanLine(parent, { getDemos, undo, onStep }) {
  const area = el('div', 'demos-scan');
  parent.append(area);
  const status = find('#scan-status');
  const line = status.closest('.scan-status-row');
  undo.push(borrow(line, area), borrow(find('#cancel-scan-btn'), line), borrow(find('#scan-progress'), area));
  const spinner = find('#scan-spinner');
  keepCancelFocus(undo);
  const close = button('demos-text-btn demos-scan-close', '×', { title: S.HIDE_SCAN_LINE });
  close.setAttribute('aria-label', S.HIDE_SCAN_LINE);
  let leaving = null;
  /** That a project opened needs no press to go away. */
  const leaveSoon = () => {
    clearTimeout(leaving);
    const text = STRINGS.MAIN.projectOpenedLine(getDemos().length);
    if (status.textContent !== text) return;
    leaving = setTimeout(() => {
      if (status.textContent !== text || spinner.style.display !== 'none') return;
      status.textContent = STRINGS.WORKSPACE.SCAN_STATUS_READY;
      update();
    }, OPENED_LINE_MS);
  };
  undo.push(() => clearTimeout(leaving));
  const update = () => {
    const busy = spinner.style.display !== 'none';
    area.hidden = !busy && status.textContent === STRINGS.WORKSPACE.SCAN_STATUS_READY;
    close.hidden = busy;
    if (!busy) leaveSoon();
    onStep(busy);
  };
  close.addEventListener('click', () => {
    // For good: a job that ends with no words of its own puts back the ones before it.
    status.textContent = STRINGS.WORKSPACE.SCAN_STATUS_READY;
    update();
    // The button is gone, and the focus with it.
    find('#demo-search-input').focus();
  });
  line.append(close);
  undo.push(() => close.remove());
  const observer = new MutationObserver(update);
  observer.observe(status, { childList: true });
  observer.observe(spinner, { attributeFilter: ['style'] });
  undo.push(() => observer.disconnect());
  update();
}

/** Keeps the arrow keys of a menu, a dropdown, a note or a number box from also opening the
 *  next demo, as they do from anywhere on the page (master_pane.js). */
function keepArrows(undo) {
  const keep = (e) => {
    if (!['ArrowUp', 'ArrowDown'].includes(e.key)) return;
    if (e.target.closest?.('.context-menu, select, textarea, input[type="number"]')) e.stopPropagation();
  };
  document.addEventListener('keydown', keep);
  undo.push(() => document.removeEventListener('keydown', keep));
}

/**
 * @param {object} app  getDemos() the queue, reviewMode is review_mode.js's, for the Review
 *   button's count, copies.betterOf(demo) says which better copy there is of a demo and
 *   copies.onOutsideChange(listener) when that may have changed (queue_covered_demos.js),
 *   and persist() saves the settings file.
 * @returns {{ show: () => void, hide: () => void }}  Each does nothing when the
 *   page is already that way.
 */
export function createDemosPage({ getDemos, reviewMode, copies, persist }) {
  // What hide() undoes, last first; null while hidden.
  let undo = null;

  function show() {
    if (undo) return;
    undo = [];
    // This show's own: an answer that comes after hide() finds another, or none.
    const mine = undo;
    sayPageWords(undo);
    const pane = find('#master-pane');
    const list = pane.querySelector('.table-wrapper');
    const page = el('div', 'demos-page');
    pane.prepend(page);
    buildHeader(page, undo);
    const drop = el('div', 'demos-drop');
    let reading = false;
    const sayDrop = () => {
      const empty = reading ? S.READING : S.EMPTY;
      drop.textContent = getDemos().length ? S.DROP_HERE : empty;
    };
    buildScanLine(page, { getDemos, undo, onStep: (busy) => { reading = busy; sayDrop(); } });
    const filters = buildDemosFilters(page, undo);
    const reviewRow = buildReviewRow(page, { getDemos, reviewMode, persist, undo });
    const tickBar = buildTickBar(list, undo);
    undo.push(retext(find('#queue-attention-review-btn'), S.FIX));
    keepArrows(undo);
    list.append(drop);
    undo.push(() => [page, drop].forEach((node) => node.remove()));

    const crashed = createCrashedMaps({ redraw: () => { if (undo === mine) setQueueLook(look); } });
    let waiting = false;
    function refresh(same) {
      waiting = false;
      if (undo !== mine) return;
      const total = getDemos().length;
      filters.refresh();
      reviewRow.refresh();
      const shown = getVisibleDemos();
      tickBar.refresh({ shown, totals: queueTotals(shown, same), total });
      sayDrop();
      pane.classList.toggle('demos-none', total === 0);
      crashed.look(getDemos());
    }
    const look = {
      ...createDemoCards({ crashedMap: crashed.chipFor, betterOf: copies.betterOf }),
      // Once after the draw or the ticks it heard of, however many there were.
      changed({ same }) {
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
    undo.push(copies.onOutsideChange(() => setQueueLook(look)));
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
