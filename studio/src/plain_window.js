// plain_window.js — one of the page's windows (`.modal`) with a Close or
// Cancel button: open, it holds the keyboard (dialog_focus.js); the button and
// Esc close it, and the focus goes back to what opened it.

import { closeOnEscape, returnDialogFocus, takeDialogFocus } from './dialog_focus.js';

/** Wires `modal` and its `closeBtn`. Called once per window.
 *  `onClose()` runs as the button or Esc closes it, not for a `close()` from code.
 *  @returns {{ open: (control?: Element | null, returnTo?: () => Element | null) => void, close: () => void }}
 *   `open` puts the focus on `control`, else on the box; `returnTo` is
 *   takeDialogFocus's. */
export function createPlainWindow(modal, closeBtn, { onClose } = {}) {
  function open(control = null, returnTo = null) {
    modal.style.display = 'flex';
    takeDialogFocus(modal, control, { returnTo });
  }

  function close() {
    modal.style.display = 'none';
    returnDialogFocus(modal);
  }

  function closeByUser() {
    onClose?.();
    close();
  }

  closeBtn?.addEventListener('click', closeByUser);
  closeOnEscape(modal, closeByUser);
  return { open, close };
}
