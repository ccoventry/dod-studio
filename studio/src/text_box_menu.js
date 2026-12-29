// text_box_menu.js
// The right-click menu of every text box: Cut, Copy, Paste, Select all
// (#1111). app_shortcuts.js opens it in place of the browser's own, which it
// keeps off the page. It works through the browser's editing commands, so
// Ctrl+Z undoes a cut or a paste and the box hears about it as typing.

import { isTextEntry } from './app_menu_logic.js';
import { createContextMenu } from './context_menu.js';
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

/** What `text` becomes in `box`: a one-line box takes its lines side by side,
 *  as the browser's own paste does. */
export function textFor(box, text) {
  return box.tagName === 'TEXTAREA' ? text : text.replace(/\r\n|\r|\n/g, ' ');
}

/** `readClipboard` and `toast` are for tests. */
export function createTextBoxMenu({ win = window, doc = document, readClipboard = clipboardText, toast = showToast } = {}) {
  const S = STRINGS.TEXT_BOX_MENU;
  const menu = createContextMenu({ doc, win, keepFocus: true });

  function clip(command) {
    if (!doc.execCommand(command)) toast(S.COPY_FAILED, 'error');
  }

  async function paste(box) {
    let text;
    try {
      text = await readClipboard();
    } catch (err) {
      toast(S.pasteFailed(err), 'error');
      return;
    }
    if (!text) {
      toast(S.NO_TEXT, 'info');
      return;
    }
    // The box went, or the person moved on to another, during the read.
    if (doc.activeElement !== box) return;
    doc.execCommand('insertText', false, textFor(box, text));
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
        paste: () => paste(box),
        selectAll: () => box.select(),
      }),
    });
  }

  return { openFor };
}
