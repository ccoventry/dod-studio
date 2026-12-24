// overview_keys.js
// The Overviews page's edit keys (#371): Ctrl+Z takes back the last edit and
// Delete removes the picked label. Heard on the whole page, since the drawing
// itself never has the focus.

import { isAnyDialogOpen } from './themed_confirm.js';

const TEXT_CONTROLS = 'input, select, textarea';

/** Listens on `doc` for the edit keys and calls `undo()` or `deleteLabel()`.
 *  They act only while `isEditing()` (the page is showing, with a map drawn),
 *  never in a text control, whose own keys they are, and never while a dialog
 *  is open: its keys are its own, and an edit behind it would go unseen.
 *  `dialogOpen` is for tests. */
export function startOverviewKeys({ doc = document, isEditing, undo, deleteLabel, dialogOpen = () => isAnyDialogOpen(doc) }) {
  doc.addEventListener('keydown', (event) => {
    if (!isEditing() || event.target.closest(TEXT_CONTROLS) || dialogOpen()) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') {
      event.preventDefault();
      undo();
    }
    if (event.key === 'Delete') deleteLabel();
  });
}
