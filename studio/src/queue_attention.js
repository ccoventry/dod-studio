// queue_attention.js
// The Master Demo Queue's "needs attention" bar and its Review & fix window
// (#2065). The bar above the queue says how many demos need something and
// has no dismiss: it shows while any row is left, so the user knows they
// should resolve them. Review & fix opens a window, as + Find by Player
// does, listing every demo as a row grouped by issue, each with its action
// and a ×: the maps (map_warnings.js's list, which sits inside the window),
// Split for two maps in one demo, Repair for a damaged one, Group for demos
// that may be one half of a match, and the note for no camera data. The
// queue rows keep their own badges and buttons: the rows here reuse the same
// hints (queue_multimap.js, queue_repair_hint.js) and the group question is
// demo_groups.js's. What a row needs is decided in queue_attention_logic.js.
//
// A × hides a row until the project is opened again or its demo leaves the
// queue; a group offer's × is Not now and its Never is saved (demo_groups.js).

import { logFrontendEvent } from './ipc_bridge.js';
import {
  focusableFromCode, focusBox, focusBoxWhenSpent, ignoreHeldPress, isOnDialogBox, returnDialogFocus, takeDialogFocus,
} from './dialog_focus.js';
import { getRowActionHandlers, removeQueuedDemo, removeQueuedDemoAsking, setQueueAttentionView } from './master_pane.js';
import { JOB, multiMapHint, isMultiMapDemo, isSplitting, startSplit } from './queue_multimap.js';
import { damagedRepairHint, isRepairing, startRepair } from './queue_repair_hint.js';
import { isDamagedDemo } from './repair_view.js';
import { mapsToSplit, offersRepair, repairableStatus } from './repair_status.js';
import { isAlreadySplit, splitStatus } from './split_status.js';
import { isDialogOpenBesides, themedConfirm } from './themed_confirm.js';
import { isDemoTracked } from './take_index.js';
import { DEMO_JOB, beginDemoJobRun, refuseBusyDemos } from './queue_demo_jobs.js';
import { showToast } from './toast.js';
import { onMapProblemsChange, visibleMapProblems } from './map_warnings.js';
import { TRASH_ICON_SVG } from './list_editor.js';
import { DECISION } from './demo_groups_logic.js';
import { attentionItems, barCounts, countByKind, KIND, sectionsOf, signature } from './queue_attention_logic.js';
import { STRINGS } from './strings.js';

const A = STRINGS.QUEUE_ATTENTION;
const G = STRINGS.DEMO_GROUPS;
const $ = (selector) => document.querySelector(selector);

function button(text, title, onClick, className) {
  const b = document.createElement('button');
  b.type = 'button';
  b.textContent = text;
  b.title = title;
  if (className) b.className = className;
  b.addEventListener('click', onClick);
  return b;
}

const nameOf = (demo) => demo.name || demo.path;

const SECTION_TITLES = {
  [KIND.SPLIT]: A.SECTION_SPLIT,
  [KIND.REPAIR]: A.SECTION_REPAIR,
  [KIND.GROUP]: A.SECTION_GROUP,
  [KIND.CAMERA]: A.SECTION_CAMERA,
};

/** What a row says is wrong. */
function problemOf(item) {
  const [demo] = item.demos;
  if (item.kind === KIND.SPLIT) return A.splitProblem(demo.signon_maps.length);
  if (item.kind === KIND.REPAIR) return A.repairProblem;
  if (item.kind === KIND.CAMERA) return A.CAMERA_PROBLEM;
  const { half } = item.set;
  return A.groupProblem({ player: half.recorder_name, map: half.map, server: half.server, sure: half.confidence === 'Strong' });
}

/** The buttons of a row or a section's heading. The × is a row's last. */
const buttonsIn = (place) => [...place.querySelectorAll('button')];

const tableWrapIn = (section) => section.querySelector('.queue-attention-table-wrap');

/** Where the focus is among the window's rows: the section, the row (none on
 *  a heading) and its place, and which button counted from the last, so the ×
 *  stays the × when a row's own buttons change. Null anywhere else. */
function focusSpot(rows) {
  const active = document.activeElement;
  if (!active || !rows.contains(active)) return null;
  const section = active.closest('.queue-attention-section');
  const row = active.closest('.queue-attention-row');
  const buttons = buttonsIn(row ?? active.closest('.queue-attention-heading') ?? section);
  return {
    kind: section.dataset.kind,
    row: row && { id: row.dataset.item, at: [...section.querySelectorAll('.queue-attention-row')].indexOf(row) },
    fromLast: buttons.length - buttons.indexOf(active),
  };
}

function cell(className) {
  const td = document.createElement('td');
  if (className) td.className = className;
  return td;
}

/**
 * Wires the bar and the window. `getDemos()` is the queue, `groups`
 * demo_groups.js's object (`offers`, `answer`). `split` and `repairable` are
 * the status caches, swappable for tests. Returns `draw(demos)`, which the
 * queue calls with every redraw, and `reset()` for a project opened.
 */
export function createQueueAttention({ getDemos, groups, split = splitStatus, repairable = repairableStatus }) {
  // Hidden rows, by row id, with the demo path each is about: one whose demo
  // leaves the queue is forgotten, so it shows again if the demo comes back.
  const dismissed = new Map();
  // The row whose × was just pressed, or the kind whose Dismiss all was, until
  // the rows are drawn again: only then the focus goes on to another button.
  let lastHidden = null;
  let lastSignature = null;
  // Redraws a draw asked about its statuses; only the newest draw acts.
  let drawn = 0;
  // The heading buttons running now ('Split', 'Repair', 'Remove'): disabled
  // across redraws and while the window is closed and opened again.
  const running = new Set();
  const modal = $('#queue-attention-modal');

  const isOpen = () => !!modal && modal.style.display !== 'none';
  const itemsFor = (demos) => attentionItems({ demos, offers: groups.offers(), dismissed: new Set(dismissed.keys()), split, repairable });

  function dismiss(item) {
    lastHidden = item.id;
    if (item.kind === KIND.GROUP) {
      groups.answer(item.set, null);
      return;
    }
    dismissed.set(item.id, item.demos[0].path);
    logFrontendEvent(A.dismissedLog(item.kind, nameOf(item.demos[0])));
    draw(getDemos());
  }

  /** Hides every row of a section until the project is opened again. */
  function dismissAll(kind, items) {
    logFrontendEvent(A.dismissAllLog(kind, items.length));
    if (kind === KIND.GROUP) {
      items.forEach((item) => {
        lastHidden = kind;
        groups.answer(item.set, null);
      });
      return;
    }
    lastHidden = kind;
    items.forEach((item) => dismissed.set(item.id, item.demos[0].path));
    draw(getDemos());
  }

  /** Whether `demo` is still queued, not split already and not being split. */
  async function stillToSplit(demo) {
    if (!getDemos().some((d) => d.path === demo.path) || isSplitting(demo.path)) return false;
    await split.check(demo.path, demo.signon_maps);
    return !isAlreadySplit(split.last(demo.path));
  }

  /** Whether `demo` is still queued, still damaged, not repaired or split and not being repaired. */
  async function stillToRepair(demo) {
    if (!getDemos().some((d) => d.path === demo.path) || isRepairing(demo.path)) return false;
    await repairable.checkMaps(demo.path, demo.signon_maps || []);
    return offersRepair(demo, repairable.last(demo.path)) && !isAlreadySplit(split.last(demo.path));
  }

  const ALL = {
    [KIND.SPLIT]: { what: 'Split', job: DEMO_JOB.SPLIT, eligible: stillToSplit, start: (demo) => startSplit(demo, getRowActionHandlers().split) },
    [KIND.REPAIR]: { what: 'Repair', job: DEMO_JOB.REPAIR, eligible: stillToRepair, start: (demo) => startRepair(demo, getRowActionHandlers().repair.repair) },
  };

  /** Runs one job per demo of the section, one after the other: each demo is
   *  checked again just before its turn, a throw ends only its own job. The
   *  project stays open for the whole run, the checks between two demos
   *  included, since the run goes on with this project's list (#2262). */
  async function runAll(kind, items) {
    const { what, job, eligible, start } = ALL[kind];
    const started = Date.now();
    const endRun = beginDemoJobRun(job);
    running.add(what);
    logFrontendEvent(A.allStartLog(what, items.length));
    draw(getDemos());
    const tally = { done: 0, failed: 0, cancelled: 0, skipped: 0, total: items.length };
    const count = { [JOB.DONE]: 'done', [JOB.CANCELLED]: 'cancelled', [JOB.BUSY]: 'skipped', [JOB.FAILED]: 'failed' };
    try {
      for (const { demos: [demo] } of items) {
        // Another job may have taken this demo since the list was made.
        if (!(await eligible(demo))) {
          tally.skipped += 1;
          continue;
        }
        try {
          tally[count[await start(demo)]] += 1;
        } catch (err) {
          tally.failed += 1;
          logFrontendEvent(A.allFailedLog(what, nameOf(demo), err));
          showToast(A.allFailedToast(what, nameOf(demo)), 'error');
        }
      }
    } finally {
      endRun();
      running.delete(what);
      logFrontendEvent(A.allEndLog(what, tally, Date.now() - started));
      draw(getDemos());
    }
  }

  /** Takes demos out of the queue and the project (the files stay), asking
   *  first when one has work on it. */
  async function removeDemos(demos, { all }) {
    if (!all) {
      // The queue row's own garbage-can path, Save Session First included.
      if (await removeQueuedDemoAsking(demos[0])) {
        logFrontendEvent(A.removeLog(nameOf(demos[0])));
        draw(getDemos());
      }
      keepFocusInWindow(KIND.CAMERA);
      return;
    }
    // A demo being split or repaired stays, and a toast says so (#2137).
    demos = refuseBusyDemos(demos);
    if (!demos.length) return;
    const tracked = demos.filter(isDemoTracked).length;
    // Disabled before the confirm opens, so a second click can't stack another.
    running.add('Remove');
    draw(getDemos());
    const yes = await themedConfirm(A.removeAllConfirm(demos.length, tracked), { destructive: true });
    // Split all or Repair all may have started one during the confirm: one
    // toast for them all, as the Clear buttons give.
    if (yes) demos = refuseBusyDemos(demos);
    if (!yes || !demos.length) {
      running.delete('Remove');
      draw(getDemos());
      keepFocusInWindow(KIND.CAMERA);
      return;
    }
    logFrontendEvent(A.removeAllStartLog(demos.length, demos.filter(isDemoTracked).length));
    let removed = 0;
    for (const demo of demos) {
      if (removeQueuedDemo(demo)) removed += 1;
    }
    running.delete('Remove');
    logFrontendEvent(A.removeAllEndLog(removed, demos.length));
    draw(getDemos());
    keepFocusInWindow(KIND.CAMERA);
  }

  /** A redraw replaces every button in the window, the one a confirm gives
   *  the focus back to included (Remove all is redrawn disabled while its
   *  confirm is open; a removed demo's row is gone), so the focus would be
   *  left on nothing (#2418), or on the window's box. It goes to the section's
   *  own do-all button, or to Close once the section is gone or that button is
   *  disabled. Does nothing while a control of the window has the focus or
   *  another dialog is open. */
  function keepFocusInWindow(kind) {
    if (!isOpen() || isDialogOpenBesides(modal)) return;
    if (modal.contains(document.activeElement) && !isOnDialogBox(modal)) return;
    const section = [...($('#queue-attention-rows')?.children || [])].find((s) => s.dataset?.kind === kind);
    const doAll = section?.querySelector('.queue-attention-all');
    ignoreHeldPress();
    (doAll && !doAll.disabled ? doAll : $('#queue-attention-close-btn'))?.focus();
  }

  /** Puts the focus back where it was (`spot`, focusSpot's) after the rows
   *  were drawn again. A × just pressed leaves it to the × of the row that
   *  took its place, and with the section's last, as Dismiss all does, to
   *  Close. Any other button that is gone or disabled leaves it to the
   *  window's box, so an Enter meant for it presses nothing. */
  function restoreFocus(rows, spot) {
    const section = [...rows.children].find((s) => s.dataset.kind === spot.kind);
    const pressed = spot.fromLast === 1 && lastHidden === (spot.row ? spot.row.id : spot.kind);
    ignoreHeldPress();
    if (!section && pressed) {
      keepFocusInWindow(spot.kind);
      return;
    }
    const drawnRows = [...(section?.querySelectorAll('.queue-attention-row') ?? [])];
    let place = section?.querySelector('.queue-attention-heading');
    if (spot.row) {
      place = drawnRows.find((r) => r.dataset.item === spot.row.id);
      if (!place && pressed) place = drawnRows[Math.min(spot.row.at, drawnRows.length - 1)];
    }
    const target = place && buttonsIn(place).at(-spot.fromLast);
    // Only a press may scroll the window: a redraw from elsewhere leaves it.
    if (target && !target.disabled) target.focus({ preventScroll: !pressed });
    else focusBox(modal);
  }

  function actionsOf(item) {
    const [demo] = item.demos;
    const handlers = getRowActionHandlers();
    if (item.kind === KIND.SPLIT) return multiMapHint(demo, handlers.split, { status: split, repairable, label: A.SPLIT_BUTTON });
    if (item.kind === KIND.REPAIR) return damagedRepairHint(demo, handlers.repair, { status: split, repairable, repairLabel: A.REPAIR_BUTTON });
    if (item.kind === KIND.GROUP) {
      const box = document.createElement('span');
      box.className = 'queue-attention-actions';
      box.append(
        button(G.GROUP, A.GROUP_TITLE, () => groups.answer(item.set, DECISION.GROUPED)),
        button(G.NEVER, A.GROUP_NEVER_TITLE, () => groups.answer(item.set, DECISION.NEVER)),
      );
      return box;
    }
    // No camera data: the demo is no use in the project, so it can go.
    const remove = button('', A.REMOVE_TITLE, () => removeDemos([demo], { all: false }), 'list-editor-remove-btn');
    remove.innerHTML = TRASH_ICON_SVG;
    remove.setAttribute('aria-label', A.REMOVE_TITLE);
    return remove;
  }

  function rowOf(item) {
    const row = document.createElement('tr');
    row.className = 'queue-attention-row';
    row.dataset.kind = item.kind;
    row.dataset.item = item.id;
    // Its menu is one demo's (demo_file_menu.js); a group's row is about two.
    if (item.demos.length === 1) row.dataset.demoPath = item.demos[0].path;
    const name = cell('queue-attention-demo');
    name.textContent = item.demos.map(nameOf).join(', ');
    name.title = item.demos.map(nameOf).join('\n');
    const problem = cell('queue-attention-text');
    problem.textContent = problemOf(item);
    const action = cell('queue-attention-action');
    action.append(actionsOf(item));
    const hide = cell('queue-attention-x');
    hide.append(button(A.DISMISS, item.kind === KIND.GROUP ? G.NOT_NOW_TITLE : A.DISMISS_TITLE, () => dismiss(item), 'queue-attention-dismiss'));
    row.append(name, problem, action, hide);
    if (item.kind === KIND.CAMERA) problem.title = A.NO_ACTION_TITLE;
    return row;
  }

  /** The heading's buttons: the section's own do-all, then Dismiss all. */
  function headingButtons(kind, items) {
    const buttons = [];
    const all = (what, label, title, run) => {
      const b = button(label, title, run, 'queue-attention-all');
      b.disabled = running.has(what);
      buttons.push(b);
    };
    if (kind === KIND.SPLIT) all('Split', A.SPLIT_ALL, A.SPLIT_ALL_TITLE, () => runAll(KIND.SPLIT, items));
    if (kind === KIND.REPAIR) all('Repair', A.REPAIR_ALL, A.REPAIR_ALL_TITLE, () => runAll(KIND.REPAIR, items));
    if (kind === KIND.CAMERA) all('Remove', A.REMOVE_ALL, A.REMOVE_ALL_TITLE, () => removeDemos(items.map((i) => i.demos[0]), { all: true }));
    buttons.push(button(A.DISMISS_ALL, A.DISMISS_ALL_TITLE, () => dismissAll(kind, items), 'queue-attention-dismiss-all'));
    return buttons;
  }

  /** The section's table, in the look of Find by Player's results: the
   *  header stays put and about eight rows show before it scrolls. */
  function tableOf(items) {
    const wrap = document.createElement('div');
    wrap.className = 'table-wrapper queue-attention-table-wrap';
    const table = document.createElement('table');
    table.className = 'queue-attention-table';
    const head = table.createTHead().insertRow();
    for (const text of [A.COLUMN_DEMO, A.COLUMN_PROBLEM, A.COLUMN_ACTION, A.COLUMN_DISMISS]) {
      const th = document.createElement('th');
      th.textContent = text;
      head.append(th);
    }
    table.createTBody().append(...items.map(rowOf));
    wrap.append(table);
    return wrap;
  }

  function sectionOf({ kind, items }) {
    const section = document.createElement('section');
    section.className = 'queue-attention-section';
    section.dataset.kind = kind;
    const head = document.createElement('div');
    head.className = 'queue-attention-heading';
    const title = document.createElement('h3');
    title.textContent = `${SECTION_TITLES[kind]} (${items.length})`;
    head.append(title, ...headingButtons(kind, items));
    section.append(head, tableOf(items));
    return section;
  }

  /** Statuses that arrive after the draw can end a row (a split that was
   *  already made): ask, and draw again when the rows changed. */
  function recheck(demos, token) {
    const asks = demos
      .filter((d) => !d.missing && (isMultiMapDemo(d) || isDamagedDemo(d)))
      .map(async (d) => {
        const maps = await mapsToSplit(d.path, d.signon_maps || [], isDamagedDemo(d), repairable);
        if (maps.length > 1) await split.check(d.path, maps);
      });
    if (asks.length === 0) return;
    Promise.all(asks).then(() => {
      if (token === drawn && stateOf(itemsFor(getDemos())) !== lastSignature) draw(getDemos());
    });
  }

  function drawBar(summary) {
    const bar = $('#queue-attention-bar');
    if (!bar) return;
    bar.hidden = summary.total === 0;
    const text = $('#queue-attention-text');
    if (text) text.textContent = summary.total === 0 ? '' : A.barText(summary.demos, summary.counts);
  }

  function drawWindow(items) {
    const rows = $('#queue-attention-rows');
    if (!rows) return;
    const sections = sectionsOf(items).map(sectionOf);
    const spot = focusSpot(rows);
    // Each section's table is new and would start at its top.
    const scrolled = new Map([...rows.children].map((s) => [s.dataset.kind, tableWrapIn(s)?.scrollTop]));
    rows.replaceChildren(...sections);
    for (const s of sections) if (scrolled.get(s.dataset.kind)) tableWrapIn(s).scrollTop = scrolled.get(s.dataset.kind);
    if (spot) restoreFocus(rows, spot);
    lastHidden = null;
    const empty = $('#queue-attention-clear');
    if (empty) empty.hidden = items.length > 0 || visibleMapProblems().length > 0;
  }

  /** One text that changes when the rows or the map problems do. */
  const stateOf = (items) => `${signature(items)}\n${visibleMapProblems().length}`;

  function forgetGoneDemos(demos) {
    const present = new Set(demos.map((d) => d.path));
    for (const [id, path] of dismissed) if (!present.has(path)) dismissed.delete(id);
  }

  function draw(demos) {
    const token = ++drawn;
    forgetGoneDemos(demos);
    const items = itemsFor(demos);
    const summary = barCounts(items, visibleMapProblems());
    drawBar(summary);
    if (isOpen()) drawWindow(items);
    const sig = stateOf(items);
    if (sig !== lastSignature) {
      lastSignature = sig;
      logFrontendEvent(A.shownLog(summary.demos, { ...(summary.counts.maps ? { maps: summary.counts.maps } : {}), ...countByKind(items) }));
    }
    recheck(demos, token);
  }

  function open() {
    if (!modal) return;
    modal.style.display = 'flex';
    const box = modal.querySelector('.modal-content');
    if (box) box.scrollTop = 0; // a low window kept its place while closed
    // An Enter held on Review & fix must not press Close.
    ignoreHeldPress();
    // Tab stays inside until it closes. Back to Review & fix then; when the
    // last row was fixed the bar is gone, so the queue takes the focus instead
    // of the page's top.
    takeDialogFocus(modal, $('#queue-attention-close-btn'), {
      returnTo: () => ($('#queue-attention-bar')?.hidden
        ? focusableFromCode($('#master-demo-table')) : $('#queue-attention-review-btn')),
    });
    const items = itemsFor(getDemos());
    logFrontendEvent(A.openedLog(items.length + visibleMapProblems().length));
    drawWindow(items);
  }

  const close = () => {
    if (!modal) return;
    modal.style.display = 'none';
    returnDialogFocus(modal);
  };

  $('#queue-attention-review-btn')?.addEventListener('click', open);
  $('#queue-attention-close-btn')?.addEventListener('click', close);
  // Split and Repair, and the map list's downloads, are disabled where they
  // stand. Caught on the way down, as a row's button stops its click there,
  // and looked at once that button has done its work.
  modal?.addEventListener('click', (e) => {
    const pressed = e.target.closest?.('button');
    if (pressed) setTimeout(() => { if (isOpen()) focusBoxWhenSpent(modal, pressed); });
  }, true);
  // Esc is for the dialog on top.
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && isOpen() && !isDialogOpenBesides(modal)) close();
  });
  // A map row fixed or hidden changes the bar's count.
  onMapProblemsChange(() => draw(getDemos()));

  const view = {
    draw,
    /** A project was opened: hidden rows come back. */
    reset() {
      dismissed.clear();
      lastHidden = null;
      draw(getDemos());
    },
  };
  setQueueAttentionView(view);
  return view;
}
