// clips_menus.js
// The new look's Clips header menus: Export, and ⋯ for looking after takes and videos.
// Both press the Render tab's own buttons where they are, and what those say of their
// work is moved to a strip over the list.

import { borrow, button, el, find } from './shell_nodes.js';
import { createContextMenu } from './context_menu.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const EXPORTS = [
  { heading: S.EXPORT_INTO_VEGAS }, '#export-project-edl-btn', '#export-vegas-edl-btn', '#vegas-script-install-btn',
  { heading: S.EXPORT_AFTER_MOVE }, '#vegas-relink-export-btn', '#vegas-relink-backup-btn',
  { heading: S.EXPORT_OTHER }, '#combine-open-btn', '#export-marker-list-btn',
];

const UPKEEP = ['#scan-render-btn', { separator: true }, '#find-moved-videos-btn', '#tidy-take-folders-btn'];

/** Each job's bar, its line and its Cancel, there only while they have something to say. */
const WORK = [
  '#take-tidy-progress', '#take-tidy-status', '#take-tidy-cancel-btn',
  '#vegas-relink-progress', '#vegas-relink-status',
  '#export-project-progress', '#export-project-status',
  '#find-moved-progress', '#find-moved-status', '#find-moved-cancel-btn',
  '#render-take-preview-progress', '#render-take-checks-progress', '#render-take-delete-progress',
  '#render-scan-progress',
];

/** Today's button `id` as a menu's line, under its own name and tooltip. */
function pressItem(id) {
  const target = find(id);
  return { label: target.textContent.trim(), title: target.title, disabled: target.disabled && (target.title || true), onSelect: () => target.click() };
}

/** A menu of `getItems()`: today's buttons by their ids, and items of its own. */
function menuOf(toggle, label, getItems) {
  const menu = createContextMenu();
  toggle.setAttribute('aria-label', label);
  toggle.setAttribute('aria-haspopup', 'menu');
  toggle.addEventListener('click', (e) => {
    const at = toggle.getBoundingClientRect();
    menu.open({
      at: { x: at.left, y: at.bottom + 4 },
      label,
      focusFirst: e.detail === 0,
      items: getItems().map((item) => (typeof item === 'string' ? pressItem(item) : item)),
    });
  });
}

/** The two menus' buttons, into the header; the answer is the ⋯. `renderList()` is its
 *  menu's line for the render list. */
export function buildClipsMenus(parent, renderList) {
  const more = button('clips-control clips-icon-btn', '⋯', { title: S.MORE_LABEL });
  menuOf(more, S.MORE_LABEL, () => [renderList(), ...UPKEEP]);
  const exports = button('clips-control', S.EXPORT);
  menuOf(exports, S.EXPORT_MENU_LABEL, () => EXPORTS);
  parent.append(more, exports);
  return more;
}

/** Marks a status line while it only says that it waits (`idle`), which this page leaves out. */
function markIdle(selector, idle, undo) {
  const line = find(selector);
  const update = () => line.classList.toggle('clips-idle', line.textContent === idle);
  const observer = new MutationObserver(update);
  observer.observe(line, { childList: true });
  undo.push(() => {
    observer.disconnect();
    line.classList.remove('clips-idle');
  });
  update();
}

/** The strip where those jobs, and the render list's own, show their work, into `parent`. */
export function buildWorkStrip(parent, undo) {
  const strip = el('div', 'clips-work');
  parent.append(strip);
  WORK.forEach((id) => undo.push(borrow(find(id), strip)));
  undo.push(borrow(find('#render-status'), strip));
  markIdle('#render-status', STRINGS.RENDER.STATUS_WAITING, undo);
  // Capture's own, in the batch's strip (clips_batch_strip.js).
  markIdle('#batch-status', STRINGS.CAPTURE_CONFIG.STATUS_WAITING, undo);
  return strip;
}
