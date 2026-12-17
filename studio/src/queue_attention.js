// queue_attention.js
// The Master Demo Queue's "needs attention" panel (#2065): one place above
// the table that lists every queued demo needing something, naming the demo
// files, each row with its action and a dismiss. The maps part is
// map_warnings.js's banner, which sits inside the panel (index.html); this
// draws the rest: Split for two maps in one demo, Repair for a damaged one,
// the note for no camera data, and Group for the demos that may be one half
// of a match. The queue rows keep their own badges and buttons: the rows
// here reuse the same hints (queue_multimap.js, queue_repair_hint.js) and
// the group question is demo_groups.js's. What a row needs is decided in
// queue_attention_logic.js.
//
// A dismiss hides the row until the project is opened again; a group
// offer's dismiss is Not now and its Never is saved (demo_groups.js).

import { logFrontendEvent } from './ipc_bridge.js';
import { getRowActionHandlers, setQueueAttentionView } from './master_pane.js';
import { multiMapHint, isMultiMapDemo } from './queue_multimap.js';
import { damagedRepairHint } from './queue_repair_hint.js';
import { isDamagedDemo } from './repair_view.js';
import { mapsToSplit, repairableStatus } from './repair_status.js';
import { splitStatus } from './split_status.js';
import { DECISION } from './demo_groups_logic.js';
import { attentionItems, countByKind, KIND, signature } from './queue_attention_logic.js';
import { STRINGS } from './strings.js';

const A = STRINGS.QUEUE_ATTENTION;
const G = STRINGS.DEMO_GROUPS;
const ROWS = '#queue-attention-rows';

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

/** The row's sentence, naming the demo files it is about. */
function lineOf(item) {
  const [demo] = item.demos;
  if (item.kind === KIND.SPLIT) return A.splitLine(nameOf(demo), demo.signon_maps.length);
  if (item.kind === KIND.REPAIR) return A.repairLine(nameOf(demo));
  if (item.kind === KIND.CAMERA) return A.cameraLine(nameOf(demo));
  const { half } = item.set;
  return A.groupLine(item.demos.map(nameOf), half.recorder_name, half.map, half.server, half.confidence === 'Strong');
}

/**
 * Wires the panel. `getDemos()` is the queue, `groups` demo_groups.js's
 * object (`offers`, `answer`, `onLoaded`). `split` and `repairable` are the
 * status caches, swappable for tests. Returns `draw(demos)`, which the queue
 * calls with every redraw.
 */
export function createQueueAttention({ getDemos, groups, split = splitStatus, repairable = repairableStatus }) {
  const dismissed = new Set();
  let lastSignature = null;
  // Redraws a panel asked about its statuses; only the newest draw acts.
  let drawn = 0;

  groups.onLoaded(() => dismissed.clear());

  const itemsFor = (demos) => attentionItems({ demos, offers: groups.offers(), dismissed, split, repairable });

  function dismiss(item) {
    if (item.kind === KIND.GROUP) groups.answer(item.set, null);
    else {
      dismissed.add(item.id);
      logFrontendEvent(A.dismissedLog(item.kind, nameOf(item.demos[0])));
      draw(getDemos());
    }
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
    row.append(text);
    const actions = actionsOf(item);
    if (actions) row.append(actions);
    row.append(button(A.DISMISS, item.kind === KIND.GROUP ? G.NOT_NOW_TITLE : A.DISMISS_TITLE, () => dismiss(item), 'queue-attention-dismiss'));
    return row;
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
      if (token === drawn && signature(itemsFor(getDemos())) !== lastSignature) draw(getDemos());
    });
  }

  function draw(demos) {
    const rows = document.querySelector(ROWS);
    if (!rows) return;
    const token = ++drawn;
    const items = itemsFor(demos);
    const sig = signature(items);
    rows.replaceChildren(...items.map(rowOf));
    if (sig !== lastSignature) {
      lastSignature = sig;
      logFrontendEvent(A.shownLog(countByKind(items)));
    }
    recheck(demos, token);
  }

  const view = { draw };
  setQueueAttentionView(view);
  return view;
}
