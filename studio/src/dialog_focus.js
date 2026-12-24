// dialog_focus.js
// Takes the keyboard into a dialog as it opens. The app's dialogs are plain
// elements over the page, so opening one leaves the focus on the control
// beneath, and Enter or Space presses that control again behind the dialog.

/** Moves the focus onto the box of `modal` (a `.modal` element), not onto one
 *  of its buttons: Enter and Space then do nothing, so a key meant for the
 *  page can't answer the question, and Tab goes to the dialog's first control. */
export function focusDialogBox(modal) {
  const box = modal?.querySelector?.('.modal-content');
  if (!box) return;
  // Focusable from code only; the box is no stop of its own for Tab.
  box.tabIndex = -1;
  box.focus({ preventScroll: true });
}
