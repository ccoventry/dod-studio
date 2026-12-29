// queue_heading.js
// The Master Demo Queue's heading line over a group (#685, #823) with a
// checkbox that ticks or unticks the shown demos under it (#2063). Its state
// is worked out from the row ticks (all, some, none), so a row's own tick
// moves it too (syncHeadingChecks). Only the demos shown under the heading
// are touched: filters and the player filter already left the others out of
// `header.demos`.

import { STRINGS } from './strings.js';
import { checkState } from './queue_group_row.js';
import { rowMenuButton } from './row_menu_button.js';

// Each heading checkbox's demo paths, to work its state out again.
const pathsOf = new WeakMap();
// Each heading row's `{ paths, label }` for its menu (queue_heading_menu.js).
const menuFacts = new WeakMap();

function setState(cb, state) {
  cb.checked = state === 'all';
  cb.indeterminate = state === 'some';
}

/**
 * The heading's `<tr>`. `header` is queue_group_by.js's `{ text, label, title, demos }`;
 * `index` its place among the headings (to find it again after a redraw);
 * `isChecked(path)` whether a demo is ticked; `onTick(paths, ticked)` runs
 * on a click of the box with the paths it covers. `drawn` are the paths of the demos
 * drawn under it, which its menu is about.
 */
export function headingRow(header, { index, drawn, isChecked, onTick }) {
  const W = STRINGS.WORKSPACE;
  const tr = document.createElement('tr');
  tr.className = 'queue-match-header';
  const td = document.createElement('td');
  td.colSpan = 7;
  if (header.title) td.title = header.title;
  const paths = header.demos.map((d) => d.path);
  const cb = document.createElement('input');
  cb.type = 'checkbox';
  cb.className = 'queue-heading-cb';
  cb.dataset.headingIndex = String(index);
  cb.title = W.HEADING_CHECK_TITLE;
  cb.setAttribute('aria-label', W.headingCheckLabel(header.text));
  cb.style.marginRight = '8px';
  cb.style.verticalAlign = 'middle';
  setState(cb, checkState(paths, isChecked));
  pathsOf.set(cb, paths);
  cb.addEventListener('click', (e) => e.stopPropagation());
  cb.addEventListener('change', () => onTick(paths, cb.checked));
  const label = document.createElement('span');
  label.textContent = header.text;
  label.className = 'queue-heading-text';
  td.append(cb, label, rowMenuButton(tr, W.headingMenuButton(header.text)));
  tr.appendChild(td);
  menuFacts.set(tr, { paths: drawn, label: header.label });
  return tr;
}

/** The paths of the demos drawn under the heading `tr`, and what it calls the group. */
export const underHeading = (tr) => menuFacts.get(tr);

/** Works every heading checkbox's state out again from the row ticks. */
export function syncHeadingChecks(tableBody, isChecked) {
  tableBody.querySelectorAll('.queue-heading-cb').forEach((cb) => {
    const paths = pathsOf.get(cb);
    if (paths) setState(cb, checkState(paths, isChecked));
  });
}
