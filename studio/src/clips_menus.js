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

/** The two menus' buttons, into the header. */
export function buildClipsMenus(parent) {
  const more = button('clips-control clips-icon-btn', '⋯', { title: S.MORE_LABEL });
  menuOf(more, S.MORE_LABEL, UPKEEP);
  const exports = button('clips-control', S.EXPORT);
  menuOf(exports, S.EXPORT_MENU_LABEL, EXPORTS);
  parent.append(more, exports);
}

/** The strip where those jobs, and the render list's own, show their work, into `parent`. */
export function buildWorkStrip(parent, undo) {
  const strip = el('div', 'clips-work');
  parent.append(strip);
  WORK.forEach((id) => undo.push(borrow(find(id), strip)));
  // What a scan or a delete came to; nothing until there was one.
  const status = find('#render-status');
  const update = () => status.classList.toggle('clips-idle', status.textContent === STRINGS.RENDER.STATUS_WAITING);
  const observer = new MutationObserver(update);
  observer.observe(status, { childList: true });
  undo.push(borrow(status, strip), () => {
    observer.disconnect();
    status.classList.remove('clips-idle');
  });
  update();
  return strip;
}
