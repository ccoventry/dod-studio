// queue_group_row.js
// The Master Demo Queue's row for a demo group (#1646): the parts of one
// half split by a crash and reconnect, shown as one demo. Its columns add
// up the parts' own rows (queue_counts.js), a ▸ / ▾ opens the parts under
// it, and a click shows all the parts' highlights in Highlight Details
// (detail_pane.js). The parts stay separate demos everywhere else: capture
// plays each highlight from the part it is in.

import { listedStreaks } from './queue_filters.js';
import { countsCell, statusCounts, reviewCounts } from './queue_counts.js';
import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';

/** The highlights every part lists, first part first. */
export function groupStreaks(parts) {
  return parts.flatMap((demo) => listedStreaks(demo));
}

function cell(text, { center = true } = {}) {
  const td = document.createElement('td');
  td.style.padding = '6px 8px';
  if (center) td.style.textAlign = 'center';
  if (text !== undefined) td.textContent = text;
  return td;
}

/**
 * The group's row. `parts` are its demos, first part first; `same` the
 * queue's same-highlight lookups (for the Review column); `selected`
 * whether a part is the selected demo; `expanded` whether its parts show;
 * `attention` how many parts show a problem badge on their own rows.
 * `onSelect()` runs on a click, `onToggle()` on the ▸ / ▾ (and not as a
 * select). Returns the `<tr>`.
 */
export function groupRow(parts, { same, selected, expanded, attention = 0, onSelect, onToggle }) {
  const W = STRINGS.DEMO_GROUPS;
  const streaks = groupStreaks(parts);
  const tr = document.createElement('tr');
  tr.className = 'queue-group-row';
  tr.style.borderBottom = '1px solid var(--border-soft)';
  tr.style.cursor = 'pointer';
  if (selected) tr.classList.add('table-row-selected');

  const tdCheck = cell();
  const tdName = cell(undefined, { center: false });
  tdName.className = 'queue-name-cell';
  tdName.style.fontWeight = 'bold';
  tdName.style.display = 'flex';
  tdName.style.alignItems = 'center';
  tdName.style.gap = '5px';
  const toggle = document.createElement('button');
  toggle.type = 'button';
  toggle.className = 'demo-group-toggle';
  toggle.textContent = expanded ? '▾' : '▸';
  toggle.title = expanded ? W.HIDE_PARTS : W.SHOW_PARTS;
  toggle.setAttribute('aria-expanded', String(expanded));
  toggle.style.cssText = 'background:transparent;border:none;color:inherit;cursor:pointer;padding:0 2px;';
  toggle.addEventListener('click', (e) => {
    e.stopPropagation();
    onToggle();
  });
  const name = document.createElement('span');
  name.style.cssText = 'min-width:0;flex:1 1 auto;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;';
  name.textContent = W.groupName(parts[0].name || parts[0].path, parts.length);
  name.title = W.badgeTitle(parts.map((d) => d.name || d.path));
  tdName.append(toggle, name);
  if (attention > 0) {
    const flag = document.createElement('span');
    flag.className = 'demo-group-attention';
    flag.textContent = W.attention(attention);
    flag.title = W.ATTENTION_TITLE;
    flag.style.cssText = 'flex-shrink:0;font-size:0.75em;font-weight:normal;color:var(--warn-deep);border:1px solid var(--warn-deep);border-radius:2px;padding:0 4px;cursor:help;';
    tdName.appendChild(flag);
  }

  const selectedCount = streaks.filter((s) => s.selected === true).length;
  const tdSelected = cell(String(selectedCount));
  tdSelected.style.color = selectedCount > 0 ? 'var(--info-light)' : 'var(--text-dim)';
  tr.append(
    tdCheck,
    tdName,
    cell(String(streaks.length)),
    tdSelected,
    countsCell(statusCounts(streaks)),
    countsCell(reviewCounts(streaks, (s) => !!same.repeatOf(s), same.markOf)),
    cell(),
  );
  tr.addEventListener('click', onSelect);
  return tr;
}

/** Highlight Details' chip naming the part a group's highlight comes from
 *  (`partIdx` from 0, of `count`), as HTML for its Kills cell. */
export function partChipHtml(part, partIdx, count) {
  const W = STRINGS.DEMO_GROUPS;
  return `<span class="group-part-chip" title="${escapeHtml(W.partChipTitle(part.name || part.path))}" `
    + 'style="margin-left:6px;font-size:0.75em;color:var(--info-light);border:1px solid var(--info-light);border-radius:2px;padding:0 4px;cursor:help;">'
    + `${escapeHtml(W.partChip(partIdx + 1, count))}</span>`;
}
