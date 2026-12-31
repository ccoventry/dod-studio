// app_shortcuts.js
// App-wide keyboard shortcuts, and Studio's text box menu in place of the
// browser's context menu. Kept out of main.js, which only wires (#683).

import { createTextBoxMenu } from './text_box_menu.js';
import { isAnyDialogOpen } from './themed_confirm.js';

/** Listens on `win` for the app's keyboard shortcuts, and for right clicks: a
 *  text box gets Studio's own menu, and the browser's never shows. Ctrl+N,
 *  Ctrl+O and Ctrl+S click the File menu's New, Load and Save Session buttons
 *  in `doc`, unless a dialog is up: its `.modal` scrim keeps the mouse off the
 *  File menu, and the keys stay off it too, so New Session can't start behind
 *  an unsaved-changes prompt (#2253). The browser's own action for those keys
 *  (WebView2's save page, open file, new window) is swallowed either way.
 *  `win`, `doc` and `dialogOpen` are for tests. */
export function startAppShortcuts({ win = window, doc = document, dialogOpen = () => isAnyDialogOpen(doc, win) } = {}) {
  win.addEventListener('keydown', (e) => {
    const mod = e.ctrlKey || e.metaKey;
    // Chromium's autofill sends keydown events with no key.
    const key = (e.key || '').toLowerCase();
    const isCtrlO = mod && key === 'o';
    const isCtrlS = mod && key === 's';
    const isCtrlN = mod && key === 'n';
    const isCtrlW = mod && key === 'w';
    // WebView2 keeps the browser's reload shortcuts live by default, and a
    // desktop app has no "refresh the page" affordance, so they're swallowed
    // outright rather than routed through close_guard.js's beforeunload
    // check (which still covers other reload paths, e.g. devtools).
    const isReload = e.key === 'F5' || (mod && key === 'r');

    if (isCtrlO || isCtrlS || isCtrlN || isCtrlW || isReload) {
      e.preventDefault();
    }

    // New/Save/Load Session work from any tab (#122): the buttons live in
    // the always-visible File menu.
    if (!(isCtrlN || isCtrlO || isCtrlS) || dialogOpen()) return;
    if (isCtrlN) doc.querySelector('#new-session-btn')?.click();
    if (isCtrlO) doc.querySelector('#load-project-btn')?.click();
    if (isCtrlS) doc.querySelector('#save-project-btn')?.click();
  });

  // WebView2's native right-click menu (Reload/Inspect/browser Cut-Copy-
  // Paste) reads as a web page, not an app. A text box gets Studio's own in
  // its place (#1111); a row with a menu has prevented the event already.
  const textBoxMenu = createTextBoxMenu({ win, doc });
  win.addEventListener('contextmenu', (e) => {
    if (!e.defaultPrevented) textBoxMenu.openFor(e);
    e.preventDefault();
  });
}
