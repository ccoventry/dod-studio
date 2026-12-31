// text_box_menu.js
// The right-click menu of every text box: Cut, Copy, Paste, Select all
// (#1111). app_shortcuts.js opens it in place of the browser's own, which it
// keeps off the page. It works through the browser's editing commands, so
// Ctrl+Z undoes a cut or a paste and the box hears about it as typing.

import { isTextEntry } from './app_menu_logic.js';
import { createContextMenu } from './context_menu.js';
import { escapeHtml } from './html.js';
import { clipboardText } from './ipc_bridge.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';

/** `contextmenu`'s button for the mouse; the Menu key and Shift+F10 send another. */
const RIGHT_BUTTON = 2;

/**
 * The menu's items for a box in a given state. An item that can't work is
 * dimmed and says why.
 * @param {{ selected: string, empty: boolean, readOnly: boolean, secret: boolean }} box
 *   `selected` its selected text, `secret` a password box
 * @param {{ cut: Function, copy: Function, paste: Function, selectAll: Function }} act
 */
export function textBoxItems({ selected, empty, readOnly, secret }, act) {
  const S = STRINGS.TEXT_BOX_MENU;
  const cantCopy = (secret && S.SECRET) || (!selected && S.NOTHING_SELECTED);
  const cantChange = readOnly && S.READ_ONLY;
  return [
    { label: S.CUT, disabled: cantChange || cantCopy, onSelect: act.cut },
    { label: S.COPY, disabled: cantCopy, onSelect: act.copy },
    { label: S.PASTE, disabled: cantChange, onSelect: act.paste },
    { separator: true },
    { label: S.SELECT_ALL, disabled: empty && S.EMPTY, onSelect: act.selectAll },
  ];
}

/** What the clipboard's `text` becomes in `box`, as with the browser's own
 *  paste: a one-line box takes the lines side by side and drops the line break
 *  that a copied cell or line ends in, a larger one keeps them. */
export function textFor(box, text) {
  const lines = text.replace(/\r\n?/g, '\n');
  return box.tagName === 'TEXTAREA' ? lines : lines.replace(/\n+$/, '').replace(/\n/g, ' ');
}

// Chromium's own mark for a text that ends in a line break: with it the cursor
// goes after that break, as Ctrl+V leaves it, and without it before.
const ENDS_IN_LINE_BREAK = '<br class="Apple-interchange-newline">';

/**
 * Types `text` into the focused `box`, one step for Ctrl+Z. The browser's
 * insertText puts lines in one by one and lays the box out after each, which
 * hangs the window on thousands of them (2,000 lines took 4.6 s, and twice as
 * many take about four times as long). insertHTML takes them all at once, as
 * Ctrl+V does (10,000 in 0.15 s), and a text box makes plain text of it. Only a
 * box with several lines gets a line break here (`textFor`).
 * @returns {boolean} whether the box took it
 */
function typeInto(box, text) {
  const doc = box.ownerDocument;
  if (!text.includes('\n')) return doc.execCommand('insertText', false, text);
  return doc.execCommand('insertHTML', false, escapeHtml(text) + (text.endsWith('\n') ? ENDS_IN_LINE_BREAK : ''));
}

/** Puts the clipboard's text in `box` over its selected text, or says why not.
 *  `readClipboard` and `toast` are for tests. */
export async function pasteInto(box, { readClipboard = clipboardText, toast = showToast } = {}) {
  const S = STRINGS.TEXT_BOX_MENU;
  let text;
  try {
    text = textFor(box, await readClipboard() ?? '');
  } catch (err) {
    toast(S.readFailed(err), 'error');
    return;
  }
  if (!text) {
    toast(S.NO_TEXT, 'info');
    return;
  }
  // The focus may have left the box, or the box the page, during the read.
  const doc = box.ownerDocument;
  if (doc.activeElement !== box || !typeInto(box, text)) toast(S.PASTE_FAILED, 'error');
}

/** @returns {{ openFor: (e: MouseEvent) => void }} */
export function createTextBoxMenu({ win = window, doc = document } = {}) {
  const S = STRINGS.TEXT_BOX_MENU;
  const menu = createContextMenu({ doc, win, keepFocus: true });

  function clip(command) {
    if (!doc.execCommand(command)) showToast(S.COPY_FAILED, 'error');
  }

  /** Opens the menu for a `contextmenu` event in a text box; anywhere else
   *  does nothing. */
  function openFor(e) {
    const box = e.target;
    if (!isTextEntry(box) || typeof box.select !== 'function' || box.disabled) return;
    // The menu acts on the focused box, and a right press focuses it already.
    if (doc.activeElement !== box) box.focus({ preventScroll: true });
    const byKey = e.button !== RIGHT_BUTTON;
    const edge = box.getBoundingClientRect();
    menu.open({
      at: byKey ? { x: edge.left, y: edge.bottom } : { x: e.clientX, y: e.clientY },
      label: S.LABEL,
      focusFirst: byKey,
      items: textBoxItems({
        selected: String(win.getSelection()),
        empty: !box.value,
        readOnly: box.readOnly,
        secret: box.type === 'password',
      }, {
        cut: () => clip('cut'),
        copy: () => clip('copy'),
        paste: () => pasteInto(box),
        selectAll: () => box.select(),
      }),
    });
  }

  return { openFor };
}
