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
import { getRowActionHandlers, setQueueAttentionView } from './master_pane.js';
import { multiMapHint, isMultiMapDemo, isSplitting, startSplit } from './queue_multimap.js';
import { isDialogOpenBesides } from './themed_confirm.js';
import { showToast } from './toast.js';
import { damagedRepairHint } from './queue_repair_hint.js';
import { isDamagedDemo } from './repair_view.js';
import { mapsToSplit, repairableStatus } from './repair_status.js';
import { isAlreadySplit, splitStatus } from './split_status.js';
import { onMapProblemsChange, visibleMapProblems } from './map_warnings.js';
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

/** The row's sentence, naming the demo files it is about. */
function lineOf(item) {
  const [demo] = item.demos;
  if (item.kind === KIND.SPLIT) return A.splitLine(nameOf(demo), demo.signon_maps.length);
  if (item.kind === KIND.REPAIR) return A.repairLine(nameOf(demo));
  if (item.kind === KIND.CAMERA) return A.cameraLine(nameOf(demo));
  const { half } = item.set;
  return A.groupLine(item.demos.map(nameOf), {
    player: half.recorder_name, map: half.map, server: half.server, sure: half.confidence === 'Strong',
  });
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
  let lastSignature = null;
  // Redraws a draw asked about its statuses; only the newest draw acts.
  let drawn = 0;
  let splittingAll = false;
  const modal = $('#queue-attention-modal');

  const isOpen = () => !!modal && modal.style.display !== 'none';
  const itemsFor = (demos) => attentionItems({ demos, offers: groups.offers(), dismissed: new Set(dismissed.keys()), split, repairable });

  function dismiss(item) {
    if (item.kind === KIND.GROUP) {
      groups.answer(item.set, null);
      return;
    }
    dismissed.set(item.id, item.demos[0].path);
    logFrontendEvent(A.dismissedLog(item.kind, nameOf(item.demos[0])));
    draw(getDemos());
  }

  /** Runs every split in the section one after the other. */
  async function splitAll(items) {
    const handlers = getRowActionHandlers();
    const started = Date.now();
    splittingAll = true;
    logFrontendEvent(A.splitAllStartLog(items.length));
    draw(getDemos());
    const tally = { done: 0, failed: 0, skipped: 0, total: items.length };
    try {
      for (const { demos: [demo] } of items) {
        // Another split may have taken this demo since the list was made.
        if (!(await stillToSplit(demo))) {
          tally.skipped += 1;
          continue;
        }
        try {
          if (await startSplit(demo, handlers.split)) tally.done += 1;
          else tally.failed += 1;
        } catch (err) {
          tally.failed += 1;
          logFrontendEvent(A.splitAllFailedLog(nameOf(demo), err));
          showToast(A.splitAllFailedToast(nameOf(demo)), 'error');
        }
      }
    } finally {
      splittingAll = false;
      logFrontendEvent(A.splitAllEndLog(tally, Date.now() - started));
      draw(getDemos());
    }
  }

  /** Whether `demo` is still queued, not split already and not being split. */
  async function stillToSplit(demo) {
    if (!getDemos().some((d) => d.path === demo.path) || isSplitting(demo.path)) return false;
    await split.check(demo.path, demo.signon_maps);
    return !isAlreadySplit(split.last(demo.path));
  }

  function actionsOf(item) {
    const [demo] = item.demos;
    const handlers = getRowActionHandlers();
    if (item.kind === KIND.SPLIT) return multiMapHint(demo, handlers.split, split, repairable);
    if (item.kind === KIND.REPAIR) return damagedRepairHint(demo, handlers.repair, { status: split, repairable });
    if (item.kind === KIND.GROUP) {
      const box = document.createElement('span');
      box.className = 'queue-attention-actions';
      box.append(
        button(G.GROUP, A.GROUP_TITLE, () => groups.answer(item.set, DECISION.GROUPED)),
        button(G.NEVER, A.GROUP_NEVER_TITLE, () => groups.answer(item.set, DECISION.NEVER)),
      );
      return box;
    }
    return null;
  }

  function rowOf(item) {
    const row = document.createElement('div');
    row.className = 'queue-attention-row';
    row.dataset.kind = item.kind;
    const text = document.createElement('span');
    text.className = 'queue-attention-text';
    text.textContent = lineOf(item);
    if (item.kind === KIND.CAMERA) row.title = A.NO_ACTION_TITLE;
    row.append(text);
    const actions = actionsOf(item);
    if (actions) row.append(actions);
    row.append(button(A.DISMISS, item.kind === KIND.GROUP ? G.NOT_NOW_TITLE : A.DISMISS_TITLE, () => dismiss(item), 'queue-attention-dismiss'));
    return row;
  }

  function sectionOf({ kind, items }) {
    const section = document.createElement('section');
    section.className = 'queue-attention-section';
    section.dataset.kind = kind;
    const head = document.createElement('div');
    head.className = 'queue-attention-heading';
    const title = document.createElement('h3');
    title.textContent = `${SECTION_TITLES[kind]} (${items.length})`;
    head.append(title);
    if (kind === KIND.SPLIT) {
      const all = button(A.SPLIT_ALL, A.SPLIT_ALL_TITLE, () => splitAll(items), 'queue-attention-all');
      all.disabled = splittingAll;
      head.append(all);
    }
    section.append(head, ...items.map(rowOf));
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
    rows.replaceChildren(...sections);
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
    $('#queue-attention-close-btn')?.focus();
    const items = itemsFor(getDemos());
    logFrontendEvent(A.openedLog(items.length + visibleMapProblems().length));
    drawWindow(items);
  }

  const close = () => {
    if (!modal) return;
    modal.style.display = 'none';
    $('#queue-attention-review-btn')?.focus();
  };

  $('#queue-attention-review-btn')?.addEventListener('click', open);
  $('#queue-attention-close-btn')?.addEventListener('click', close);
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
      draw(getDemos());
    },
  };
  setQueueAttentionView(view);
  return view;
}
