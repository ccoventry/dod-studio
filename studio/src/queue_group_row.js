// queue_group_row.js
// The Master Demo Queue's row for a demo group (#1646): the parts of one
// half split by a crash and reconnect, shown as one demo. Its columns add
// up the shown parts' own rows (queue_counts.js), its checkbox ticks every
// part, a ▸ / ▾ opens the parts under it, a right-click opens its menu, and
// a click shows all the parts' highlights in Highlight Details
// (detail_pane.js). The parts stay separate demos everywhere else: capture
// plays each highlight from the part it is in.

import { listedStreaks } from './queue_filters.js';
import { countsCell, statusCounts, reviewCounts } from './queue_counts.js';
import { ZERO_COUNT_COLOR } from './status_colors.js';
import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';

function cell(text, { center = true } = {}) {
  const td = document.createElement('td');
  td.style.padding = '6px 8px';
  if (center) td.style.textAlign = 'center';
  if (text !== undefined) td.textContent = text;
  return td;
}

/** The group's name: its first part's, how many parts the half has, and
 *  how many of them aren't in the queue. */
export function groupName(view) {
  const W = STRINGS.DEMO_GROUPS;
  const first = view.parts[0];
  const name = W.groupName(first.name || first.path, view.count);
  const absent = view.count - view.parts.length;
  return absent > 0 ? `${name} ${W.partsNotQueued(absent)}` : name;
}

/** The group's checkbox state from its parts' ticks: 'all', 'some' or 'none'. */
export function checkState(parts, isChecked) {
  const ticked = parts.filter(isChecked).length;
  if (ticked === 0) return 'none';
  return ticked === parts.length ? 'all' : 'some';
}

function nameCell(view, { expanded, attention, onToggle, onUngroup }) {
  const W = STRINGS.DEMO_GROUPS;
  const td = cell(undefined, { center: false });
  td.className = 'queue-name-cell';
  td.style.fontWeight = 'bold';
  td.style.display = 'flex';
  td.style.alignItems = 'center';
  td.style.gap = '5px';
  const toggle = document.createElement('button');
  toggle.type = 'button';
  toggle.className = 'demo-group-toggle';
  toggle.textContent = expanded ? '▾' : '▸';
  toggle.title = expanded ? W.HIDE_PARTS : W.SHOW_PARTS;
  toggle.setAttribute('aria-label', toggle.title);
  toggle.setAttribute('aria-expanded', String(expanded));
  toggle.style.cssText = 'background:transparent;border:none;color:inherit;cursor:pointer;padding:0 2px;';
  toggle.addEventListener('click', (e) => {
    e.stopPropagation();
    onToggle();
  });
  const name = document.createElement('span');
  // All but the arrow and its gap (2em): asking for more, a long name would wrap under the
  // arrow (styles.css), and this way the badges still drop to a line of their own.
  name.style.cssText = 'min-width:0;max-width:calc(100% - 2em);flex:1 1 auto;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;';
  name.textContent = groupName(view);
  name.title = W.badgeTitle(view.parts.map((d) => d.name || d.path));
  td.append(toggle, name);
  if (attention > 0) {
    const flag = document.createElement('span');
    flag.className = 'demo-group-attention';
    flag.textContent = W.attention(attention);
    flag.title = W.ATTENTION_TITLE;
    flag.style.cssText = 'flex-shrink:0;font-size:0.75em;font-weight:normal;color:var(--warn-deep);border:1px solid var(--warn-deep);border-radius:2px;padding:0 4px;cursor:help;';
    td.appendChild(flag);
  }
  if (onUngroup) {
    // A visible way out when the guess was wrong (#2065); the menu has it too.
    const ungroup = document.createElement('button');
    ungroup.type = 'button';
    ungroup.className = 'demo-group-ungroup-btn';
    ungroup.textContent = W.UNGROUP_BUTTON;
    ungroup.title = W.UNGROUP_TITLE;
    ungroup.addEventListener('click', (e) => {
      e.stopPropagation(); // do not select the row
      onUngroup();
    });
    td.appendChild(ungroup);
  }
  return td;
}

function checkCell(checked, onCheck) {
  const td = cell();
  const cb = document.createElement('input');
  cb.type = 'checkbox';
  cb.className = 'demo-group-cb';
  cb.checked = checked === 'all';
  cb.indeterminate = checked === 'some';
  cb.title = STRINGS.DEMO_GROUPS.CHECK_TITLE;
  cb.addEventListener('click', (e) => e.stopPropagation());
  cb.addEventListener('change', (e) => onCheck(e.target.checked));
  td.appendChild(cb);
  return td;
}

/**
 * The group's row. `view` is demo_groups_logic.js's groupView; `shown` the
 * parts the filters show, which the columns add up. `same` is the queue's
 * same-highlight lookups (for the Review column); `selected` whether the row
 * stands for the selected demo; `expanded` whether its parts show;
 * `attention` how many parts show a warning on their own rows; `checked`
 * its checkbox ('all', 'some', 'none'). `onSelect()` runs on a click,
 * `onToggle()` on the ▸ / ▾, `onUngroup()` on its Ungroup button, `onCheck(ticked)` on the checkbox and
 * `onMenu(event, fromKeyboard)` on a right-click or the Menu key. Returns
 * the `<tr>`.
 */
export function groupRow(view, { shown, same, selected, expanded, attention = 0, checked, onSelect, onToggle, onCheck, onMenu, onUngroup }) {
  const streaks = shown.flatMap((demo) => listedStreaks(demo));
  const tr = document.createElement('tr');
  tr.className = 'queue-group-row';
  tr.classList.toggle('queue-group-open', expanded);
  tr.style.borderBottom = '1px solid var(--border-soft)';
  tr.style.cursor = 'pointer';
  tr.tabIndex = -1;
  if (selected) tr.classList.add('table-row-selected');

  const selectedCount = streaks.filter((s) => s.selected === true).length;
  const tdSelected = cell(String(selectedCount));
  tdSelected.style.color = selectedCount > 0 ? 'var(--info-light)' : ZERO_COUNT_COLOR;
  tr.append(
    checkCell(checked, onCheck),
    nameCell(view, { expanded, attention, onToggle, onUngroup }),
    cell(String(streaks.length)),
    tdSelected,
    countsCell(statusCounts(streaks)),
    countsCell(reviewCounts(streaks, (s) => !!same.repeatOf(s), same.markOf)),
    cell(),
  );
  tr.addEventListener('click', onSelect);
  tr.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    onMenu(e, e.clientX === 0 && e.clientY === 0);
  });
  tr.addEventListener('keydown', (e) => {
    if (e.key !== 'ContextMenu' && !(e.shiftKey && e.key === 'F10')) return;
    e.preventDefault();
    onMenu(e, true);
  });
  return tr;
}

/** Highlight Details' chip naming the part a group's highlight comes from
 *  (`number` its place in the half, of `count`), as HTML for its Kills cell. */
export function partChipHtml(part, number, count) {
  const W = STRINGS.DEMO_GROUPS;
  return `<span class="group-part-chip" title="${escapeHtml(W.partChipTitle(part.name || part.path))}" `
    + 'style="margin-left:6px;font-size:0.75em;color:var(--info-light);border:1px solid var(--info-light);border-radius:2px;padding:0 4px;cursor:help;">'
    + `${escapeHtml(W.partChip(number, count))}</span>`;
}
