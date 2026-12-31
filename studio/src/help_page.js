// help_page.js
// The new look's Help page: what today's Help menu holds, each with a line on what it
// is for. A button presses the menu's own item, so it does what it does there. The two
// items that are settings (updates, the activity log) are on Settings instead.

import { STRINGS } from './strings.js';
import { button, el, find } from './shell_nodes.js';
import { follow } from './follow.js';
import { switchNavTab } from './nav.js';
import { openSetting } from './capture_summary_ui.js';

const S = STRINGS.HELP_PAGE;

const ROWS = [
  { id: 'setup', text: S.SETUP, item: '#setup-menu-btn' },
  { id: 'guide', text: S.GUIDE, item: '#guide-menu-btn' },
  { id: 'commands', text: S.COMMANDS, item: '#commands-menu-btn' },
  { id: 'whats-new', text: S.WHATS_NEW, item: '#whats-new-menu-btn' },
  { id: 'report', text: S.REPORT, item: '#report-menu-btn' },
  { id: 'about', text: S.ABOUT, item: '#about-menu-btn' },
];

/** @returns {{ show: () => void, hide: () => void }}  Puts the page in the frame
 *   (page_shell.js opens it), and takes it out. */
export function createHelpPage() {
  // What hide() undoes; null while hidden.
  let undo = null;

  function addRow({ id, text, item }, rows) {
    const row = el('div', 'page-row');
    row.dataset.row = id;
    const head = el('div', 'page-row-head');
    const hint = el('p', 'page-row-hint', text.hint);
    head.append(el('h2', 'page-row-label', text.label), hint);
    const control = el('div', 'page-row-control');
    control.append(button('', text.button, { onClick: () => find(item).click() }));
    row.append(head, control);
    rows.append(row);
    return hint;
  }

  function show() {
    if (undo) return;
    const page = el('div', 'help-page shell-own-page');
    page.dataset.own = 'help';
    const card = el('section', 'page-card');
    const rows = el('div', 'page-rows');
    const hints = new Map(ROWS.map((row) => [row.id, addRow(row, rows)]));
    card.append(rows);
    const moved = el('p', 'help-moved', `${S.MOVED} `);
    moved.append(button('page-link', S.MOVED_LINK, {
      onClick: () => {
        switchNavTab('workspace');
        openSetting('tab-notifications', '#update-check-btn');
      },
    }));
    page.append(card, moved);
    find('#app-container').append(page);
    // Filled in once the backend has answered (updater_pane.js).
    const stop = follow(['#about-modal-version'], { childList: true, characterData: true, subtree: true }, () => {
      hints.get('about').textContent = find('#about-modal-version').textContent.trim() || S.ABOUT.hint;
    });
    undo = () => {
      stop();
      page.remove();
    };
  }

  function hide() {
    undo?.();
    undo = null;
  }

  return { show, hide };
}
