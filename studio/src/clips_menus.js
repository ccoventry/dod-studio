// clips_menus.js
// The new look's Clips header menus: Export, and ⋯ for looking after takes and videos.
// Both press the Render tab's own buttons where they are, and what those say of their
// work is moved to a strip over the list.

import { borrow, button, el, find } from './shell_nodes.js';
import { createContextMenu } from './context_menu.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

const EXPORTS = [
  '#combine-open-btn', '#export-vegas-edl-btn', '#export-project-edl-btn', '#export-marker-list-btn', null,
  '#vegas-script-install-btn', '#vegas-relink-export-btn', '#vegas-relink-backup-btn',
];

const UPKEEP = ['#find-moved-videos-btn', '#tidy-take-folders-btn'];

/** Each job's bar, its line and its Cancel, there only while they have something to say. */
const WORK = [
  '#take-tidy-progress', '#take-tidy-status', '#take-tidy-cancel-btn',
  '#vegas-relink-progress', '#vegas-relink-status',
  '#export-project-progress', '#export-project-status',
  '#find-moved-progress', '#find-moved-status', '#find-moved-cancel-btn',
  '#render-take-preview-progress', '#render-take-checks-progress', '#render-take-delete-progress',
  '#render-scan-progress',
];

/** A menu of today's buttons, each under its own name and tooltip. */
function menuOf(toggle, label, ids) {
  const menu = createContextMenu();
  toggle.setAttribute('aria-label', label);
  toggle.setAttribute('aria-haspopup', 'menu');
  toggle.addEventListener('click', (e) => {
    const at = toggle.getBoundingClientRect();
    menu.open({
      at: { x: at.left, y: at.bottom + 4 },
      label,
      focusFirst: e.detail === 0,
      items: ids.map((id) => {
        if (!id) return { separator: true };
        const target = find(id);
        return { label: target.textContent.trim(), title: target.title, disabled: target.disabled && (target.title || true), onSelect: () => target.click() };
      }),
    });
  });
}

/** The two menus' buttons, into the header, with the marks of Export's Add Scripts to
 *  VEGAS… beside it: a menu shows its buttons' names only, and only once it is open. */
export function buildClipsMenus(parent, undo) {
  const more = button('clips-control clips-icon-btn', '⋯', { title: S.MORE_LABEL });
  menuOf(more, S.MORE_LABEL, UPKEEP);
  const exports = button('clips-control', S.EXPORT);
  menuOf(exports, S.EXPORT_MENU_LABEL, EXPORTS);
  exports.setAttribute('aria-describedby', 'vegas-script-install-mark-text');
  parent.append(more, exports);
  ['#vegas-script-install-new', '#vegas-script-install-mark'].forEach((id) => undo.push(borrow(find(id), parent)));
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
