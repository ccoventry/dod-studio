// clips_tick_bar.js
// The bar at the top of the new look's clip list: the box that ticks every clip shown and
// the arrow that ticks them by status, how many are ticked, and once some are, the room
// their capture needs, deleting their takes and unticking them all. A tick is the
// highlight's own for the next batch, the one Highlight Details shows, so a project keeps it.

import { button, DOWN_ICON, el, find, icon } from './shell_nodes.js';
import { deleteNotes, isRendered, takesToDelete } from './clip_takes.js';
import { clipStatus, roomTexts, takeFolderOf, tickWords } from './clips_page_logic.js';
import { createContextMenu } from './context_menu.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { finishedTakeFolders } from './render_selection.js';
import { leftForHandTick } from './same_highlight_rows.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { isSkipped } from './take_index.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const DAY_MS = 86400000;
const UNDO_TOAST_MS = 8000;

/** Capture's own two readouts, which this bar shows instead of the bottom one. */
const ROOM = ['#footer-required-space', '#export-pool-free-indicator'];
/** What capture_pane.js paints the first with when it doesn't fit. */
const TOO_LITTLE = 'var(--danger)';

/**
 * @param {HTMLElement} parent
 * @param {object} app  source (clips_source.js), getShown() the clips in the list,
 *   getTakeIndex(), same (queue_same_highlights.js), onTick() after ticks changed,
 *   renderJobs() and deleteTakes(folders, notes) of the Render tab; `undo` collects what stops it.
 * @returns {{ refresh: () => void }}
 */
export function buildClipsTickBar(parent, { source, getShown, getTakeIndex, same, onTick, renderJobs, deleteTakes, undo }) {
  const menu = createContextMenu();
  const bar = el('div', 'clips-tick-bar');
  bar.setAttribute('role', 'toolbar');
  bar.setAttribute('aria-label', S.TICK_BAR_LABEL);
  const all = el('input', 'clip-tick');
  all.type = 'checkbox';
  all.title = S.TICK_ALL;
  all.setAttribute('aria-label', S.TICK_ALL);
  const words = el('span', 'clips-tick-words');
  words.setAttribute('aria-live', 'polite');
  const room = el('span', 'clips-room');
  const byStatus = button('clip-icon-btn clips-tick-more', undefined, { title: S.TICK_MENU_LABEL, onClick: openTickMenu });
  byStatus.setAttribute('aria-label', S.TICK_MENU_LABEL);
  byStatus.append(icon(DOWN_ICON));
  byStatus.setAttribute('aria-haspopup', 'menu');
  const remove = button('clips-text-btn', S.DELETE_TAKES, { onClick: deleteTicked });
  const none = button('clips-text-btn', S.UNTICK_ALL, { title: S.UNTICK_ALL_TITLE, onClick: untickAll });
  const forTicked = el('div', 'clips-for-ticked');
  forTicked.append(room, remove, none);
  bar.append(all, byStatus, words, forTicked);
  parent.append(bar);

  // Those a Tick all may tick: not a skipped one, nor one another copy stands for.
  const free = (clips) => clips.filter(({ streak }) => !isSkipped(streak) && (streak.selected || !leftForHandTick(same, streak)));

  const setTicks = (clips, on) => {
    clips.forEach(({ streak }) => { streak.selected = on; });
    onTick();
  };

  all.addEventListener('change', () => setTicks(all.checked ? free(getShown()) : getShown(), all.checked));

  function untickAll() {
    const unticked = source.ticked();
    setTicks(unticked, false);
    // The button goes with the ticks.
    all.focus({ preventScroll: true });
    logFrontendEvent(S.untickLog(unticked.length));
    showToast(S.unticked(unticked.length), 'info', UNDO_TOAST_MS, {
      action: {
        label: S.UNDO,
        onClick: () => {
          // Another project may be open by now, or the demo scanned again.
          const back = unticked.filter(({ streak }) => !isSkipped(streak) && same.holds(streak));
          if (back.length) setTicks(back, true);
        },
      },
    });
  }

  function openTickMenu(e) {
    const clips = getShown();
    const jobs = renderJobs();
    const item = (label, wanted, reason = S.TICK_NONE_LIKE_IT) => {
      const found = clips.filter(wanted);
      return {
        label,
        title: S.TICK_MENU_TITLE,
        disabled: !found.length && reason,
        onSelect: () => {
          const more = free(found).filter(({ streak }) => !streak.selected);
          if (more.length) setTicks(more, true);
          logFrontendEvent(S.tickLog(more.length));
          showToast(S.tickedMore(more.length), 'info');
        },
      };
    };
    const is = (status) => ({ streak }) => clipStatus(streak) === status;
    const now = { byTake: source.byTake(), takeIndex: getTakeIndex(), finished: new Set(finishedTakeFolders(jobs)) };
    const renderedOver = (days) => {
      const old = new Set(finishedTakeFolders(jobs, { minAgeMs: days * DAY_MS }));
      return ({ keys }) => old.has(takeFolderOf(getTakeIndex(), keys, source.byTake())?.folder);
    };
    const reason = jobs.length ? S.TICK_NONE_LIKE_IT : S.NEEDS_SCAN;
    const at = byStatus.getBoundingClientRect();
    menu.open({
      at: { x: at.left, y: at.bottom + 4 },
      label: S.TICK_MENU_LABEL,
      focusFirst: e.detail === 0,
      items: [
        item(S.TICK_PENDING, is(HIGHLIGHT_STATUS.PENDING)),
        item(S.TICK_CAPTURED, is(HIGHLIGHT_STATUS.CAPTURED)),
        item(S.TICK_RENDERED, (clip) => isRendered(clip, now)),
        { separator: true },
        item(S.TICK_RENDERED_DAY, renderedOver(1), reason),
        item(S.TICK_RENDERED_WEEK, renderedOver(7), reason),
        item(S.TICK_RENDERED_MONTH, renderedOver(30), reason),
      ],
    });
  }

  const toDelete = () => takesToDelete(source.ticked(), { byTake: source.byTake(), jobs: renderJobs() });

  function deleteTicked() {
    const { folders } = toDelete();
    deleteTakes(folders, deleteNotes(source.ticked(), folders, { jobs: renderJobs(), takeIndex: getTakeIndex(), all: source.all() }));
  }

  function whyNoDelete(ticked, rendering) {
    if (rendering) return S.TAKE_IN_RENDER;
    return ticked.some(({ keys }) => keys.length) ? S.NEEDS_SCAN : S.NEEDS_TICK_WITH_TAKE;
  }

  function drawRoom() {
    const readouts = ROOM.map(find);
    const texts = roomTexts(...readouts.map((from) => from.textContent));
    room.replaceChildren(...readouts.map((from, i) => {
      const line = el('span', from.style.color === TOO_LITTLE ? 'clip-problem' : '', texts[i]);
      line.title = from.title;
      return line;
    }));
  }
  const observer = new MutationObserver(drawRoom);
  ROOM.forEach((id) => observer.observe(find(id), { childList: true, characterData: true, subtree: true, attributeFilter: ['style', 'title'] }));
  undo.push(() => observer.disconnect());
  drawRoom();

  function refresh() {
    const ticked = source.ticked();
    const shown = new Set(getShown());
    const open = free([...shown]);
    const tickedShown = open.filter(({ streak }) => streak.selected).length;
    all.checked = tickedShown > 0 && tickedShown === open.length;
    all.indeterminate = tickedShown > 0 && tickedShown < open.length;
    all.disabled = !open.length;
    words.textContent = tickWords({ ticked: ticked.length, hidden: ticked.filter((clip) => !shown.has(clip)).length });
    forTicked.hidden = !ticked.length;
    const { folders, rendering } = toDelete();
    remove.disabled = !folders.length;
    remove.title = remove.disabled ? whyNoDelete(ticked, rendering) : S.DELETE_TAKES_TITLE;
  }
  return { refresh };
}
