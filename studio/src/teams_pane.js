// teams_pane.js
//
// The Teams modal (#445), opened from the Master Queue's Teams button: one
// row per team found in the queue's demos, with its demo count, an editable
// name, and a "Same team as" pick for merging. The list itself is
// project_teams.js; this only draws it and hands edits back to main.js,
// which owns the state and saves it with the project.
//
// Tags come from player names, so every one goes into the DOM as text, never
// as markup.
import { STRINGS } from './strings.js';
import { focusBox, focusBoxWhenSpent, ignoreHeldPress } from './dialog_focus.js';
import { createPlainWindow } from './plain_window.js';
import { afterMove } from './press_wait.js';
import { redrawKeepingFocus, waitsForTyping } from './redraw_focus.js';
import { buildTeamsList, renameTeam, mergeTeam, unmergeTeam, demoHasTeams } from './project_teams.js';

let modal, tableBody, unreadRow, unreadNote, readBtn;
let deps = null;
let reading = false;

/**
 * `getDemos()` and `getProjectTeams()` read main.js's current state,
 * `onChange()` is told after every edit, and `onReadMissing(paths)` scans
 * the given demos again (resolving once it has finished).
 */
export function initTeamsPane({ getDemos, getProjectTeams, onChange, onReadMissing }) {
  modal = document.querySelector('#teams-modal');
  if (!modal) return;
  deps = { getDemos, getProjectTeams, onChange, onReadMissing };
  tableBody = document.querySelector('#teams-table-body');
  unreadRow = document.querySelector('#teams-unread-row');
  unreadNote = document.querySelector('#teams-unread-note');
  readBtn = document.querySelector('#teams-read-btn');

  const view = createPlainWindow(modal, document.querySelector('#teams-close-btn'));
  document.querySelector('#teams-btn')?.addEventListener('click', () => {
    view.open();
    renderTeams();
  });
  readBtn?.addEventListener('click', readMissing);
}

/** Redraws the list if the modal is open (after a scan or a project load). */
export function refreshTeamsPane() {
  if (modal && modal.style.display !== 'none' && !waitsForTyping(tableBody, 'tr', refreshTeamsPane)) renderTeams();
}

async function readMissing() {
  if (reading || !deps?.onReadMissing) return;
  const paths = deps.getDemos().filter((d) => !demoHasTeams(d)).map((d) => d.path);
  if (paths.length === 0) return;
  reading = true;
  readBtn.disabled = true;
  readBtn.textContent = STRINGS.TEAMS.READING_BUTTON;
  focusBoxWhenSpent(modal, readBtn);
  try {
    await deps.onReadMissing(paths);
  } finally {
    reading = false;
    readBtn.disabled = false;
    readBtn.textContent = STRINGS.TEAMS.READ_BUTTON;
    refreshTeamsPane();
  }
}

/** After a merge or a split, which takes away the control it was made with: the
 *  keyboard goes on to `next()`'s, or to the window's box without one. */
function regrouped(next) {
  deps.onChange?.();
  const hadFocus = tableBody.contains(document.activeElement);
  drawTeams();
  if (!hadFocus) return;
  const control = next();
  if (!control) {
    focusBox(modal);
    return;
  }
  // The Enter or Space that made the edit may still be held.
  ignoreHeldPress();
  control.focus();
}

const rowOf = (tag) => [...tableBody.children].find((tr) => tr.dataset.tag === tag);
const splitButtonOf = (tag) => [...tableBody.querySelectorAll('.teams-split-btn')].find((btn) => btn.dataset.tag === tag);

/** Draws the list; the keyboard stays on the control it was on. */
function renderTeams() {
  redrawKeepingFocus(tableBody, 'tr', drawTeams);
}

function drawTeams() {
  if (!deps || !tableBody) return;
  const projectTeams = deps.getProjectTeams();
  const { rows, unread } = buildTeamsList(deps.getDemos(), projectTeams);

  if (unreadRow) unreadRow.hidden = unread === 0;
  if (unreadNote) unreadNote.textContent = STRINGS.TEAMS.unreadNote(unread);

  tableBody.replaceChildren();
  if (rows.length === 0) {
    const tr = document.createElement('tr');
    const td = document.createElement('td');
    td.colSpan = 5;
    td.className = 'table-empty';
    td.textContent = STRINGS.TEAMS.EMPTY;
    tr.appendChild(td);
    tableBody.appendChild(tr);
    return;
  }

  for (const row of rows) {
    const tr = document.createElement('tr');
    tr.dataset.tag = row.tag;

    const tagCell = document.createElement('td');
    tagCell.className = 'teams-tag';
    tagCell.append(row.tag);
    for (const tag of row.merged) {
      const also = document.createElement('span');
      also.className = 'teams-also';
      also.append(STRINGS.TEAMS.alsoTag(tag));
      const split = document.createElement('button');
      split.className = 'teams-split-btn';
      split.dataset.tag = tag;
      split.textContent = '×';
      split.title = STRINGS.TEAMS.splitTitle(tag);
      split.setAttribute('aria-label', STRINGS.TEAMS.splitTitle(tag));
      split.addEventListener('click', () => {
        if (unmergeTeam(projectTeams, tag)) regrouped(() => rowOf(tag)?.querySelector('.teams-name-input'));
      });
      also.appendChild(split);
      tagCell.appendChild(also);
    }

    const countCell = document.createElement('td');
    countCell.className = 'col-center teams-count';
    countCell.textContent = String(row.demoCount);
    countCell.title = row.demoNames.join('\n');

    const sidesCell = document.createElement('td');
    sidesCell.className = 'col-center teams-sides';
    sidesCell.textContent = STRINGS.TEAMS.sides(row.sides.Allied, row.sides.Axis);

    const nameCell = document.createElement('td');
    const nameInput = document.createElement('input');
    nameInput.type = 'text';
    nameInput.className = 'teams-name-input';
    // Its default too, by which a box being typed in is told (waitsForTyping).
    nameInput.defaultValue = row.customName ? row.name : '';
    nameInput.placeholder = row.tag;
    nameInput.spellcheck = false;
    const rename = (redraw) => {
      if (!renameTeam(projectTeams, row.tag, nameInput.value)) return;
      deps.onChange?.();
      redraw();
    };
    // Drawn again once the Tab or the press that leaves the box is over.
    nameInput.addEventListener('change', () => rename(() => afterMove(renderTeams)));
    nameInput.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter') return;
      e.preventDefault();
      rename(renderTeams);
    });
    nameCell.appendChild(nameInput);

    const sameCell = document.createElement('td');
    const same = document.createElement('select');
    same.className = 'teams-same-select';
    const none = document.createElement('option');
    none.value = '';
    none.textContent = STRINGS.TEAMS.SAME_AS_NONE;
    same.appendChild(none);
    for (const other of rows) {
      if (other.tag === row.tag) continue;
      const option = document.createElement('option');
      option.value = other.tag;
      option.textContent = other.customName ? `${other.name} (${other.tag})` : other.tag;
      same.appendChild(option);
    }
    same.addEventListener('change', () => {
      if (same.value && mergeTeam(projectTeams, row.tag, same.value)) regrouped(() => splitButtonOf(row.tag));
    });
    sameCell.appendChild(same);

    tr.append(tagCell, countCell, sidesCell, nameCell, sameCell);
    tableBody.appendChild(tr);
  }
}
