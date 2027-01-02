// demo_rename_ui.js
// The Demo Auditor's Rename Demos panel (#469): the two templates, the
// preview of every demo in the Target Folder, Rename, and Undo Last Rename.
// The names are built in demo_rename.js; the renames happen in
// native::demo_rename, which refuses anything but a plain rename in place.

import { listen } from '@tauri-apps/api/event';
import { placeholderDescription } from './placeholder_catalogue.js';
import { renderPlaceholderChips } from './placeholder_chips.js';
import {
  DEFAULT_POV_TEMPLATE, DEFAULT_HLTV_TEMPLATE, DEMO_PLACEHOLDERS, DEMO_PLACEHOLDER_GROUPS, WITH_FALLBACK, placeholdersFor,
  parseDemoTemplate, demoValues, planRenames, renamePairs, listProgressView, renameProgressView, renameDoneLine,
} from './demo_rename.js';
import { showBar, hideBar } from './progress_view.js';
import { durationTextMs } from './time_format.js';
import { demoRenameList, demoRenameCancel, demoRenameApply, demoRenameUndo, demoRenameUndoable } from './ipc_bridge.js';
import { parseClock } from './scan_progress.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { onUseAsChange } from './player_alias.js';
import { setAuditorFooter } from './auditor_footer.js';
import { fileNameOf, pathKey } from './path_display.js';

const $ = (selector) => document.querySelector(selector);

/** The two templates in effect: each field's, or its default while blank. */
export function getDemoRenameTemplates() {
  const value = (selector, fallback) => {
    const v = $(selector)?.value;
    return v && v.trim() ? v : fallback;
  };
  return {
    pov: value('#rename-pov-template', DEFAULT_POV_TEMPLATE),
    hltv: value('#rename-hltv-template', DEFAULT_HLTV_TEMPLATE),
    lowercase: !!$('#rename-lowercase')?.checked,
  };
}

/** Sets both fields and the lowercase box from saved settings. */
export function setDemoRenameTemplates(pov, hltv, lowercase) {
  const povInput = $('#rename-pov-template');
  const hltvInput = $('#rename-hltv-template');
  const lowerBox = $('#rename-lowercase');
  if (povInput) povInput.value = pov || DEFAULT_POV_TEMPLATE;
  if (hltvInput) hltvInput.value = hltv || DEFAULT_HLTV_TEMPLATE;
  if (lowerBox) lowerBox.checked = !!lowercase;
  refresh();
}

let facts = [];
let selected = new Set();
let rows = [];
let listing = false;
// Whether List Demos has run, so an empty table says "no demos" rather than
// how to start.
let listedOnce = false;
// The Target Folder the listed demos are in.
let listedFolder = '';
// Whether that list was cancelled, so it holds part of the folder.
let partial = false;
// Why the last Rename or Undo left a demo as it is, by its path: `{ error, to,
// asked }`: `to` the name refused, `asked` what a new name was made from
// (`templateKeys`), none for an Undo.
let failures = new Map();
let cancelRequested = false;
let busy = false;
let getProjectTeams = () => null;
// The template field the chips insert into: the last one focused.
let chipTarget = null;

// List Demos' bar: the cached demos come first and fill it fast, then the
// parses; the time left is measured from when the parses started.
const parses = parseClock();
function showListProgress(p) {
  const bar = $('#rename-progress');
  if (!p) parses.reset();
  // Before the first event the backend is still checking which demos the
  // cache has (a moment, longer for thousands of demos on a slow drive).
  const view = p
    ? listProgressView(p, parses.elapsed(p.done, p.cached))
    : { pct: 0, text: STRINGS.SCAN_PROGRESS.CHECKING_CACHE };
  if (bar) {
    bar.hidden = false;
    bar.querySelector('.progress-bar-fill').style.width = `${view.pct}%`;
  }
  setStatus(view.text);
}

function hideListProgress() {
  const bar = $('#rename-progress');
  if (bar) bar.hidden = true;
}

// Rename and Undo's bar (#958): which one runs, and how many it renames.
let renaming = null;
function showRenameProgress(p) {
  if (!renaming) return;
  const view = renameProgressView(renaming.kind, p, renaming.count);
  showBar($('#rename-progress'), view);
  setStatus(view.text);
}

/** Runs Rename (`kind` 'apply') or Undo with its bar and its last line. */
async function runRenames(kind, count, run, toast) {
  busy = true;
  updateButtons();
  renaming = { kind, count };
  const started = Date.now();
  showRenameProgress(null);
  let doneLine = '';
  const asked = kind === 'undo' ? null : templateKeys();
  try {
    const outcome = await run();
    doneLine = renameDoneLine(kind, outcome, durationTextMs(Date.now() - started));
    failures = new Map(outcome.failed.map((f) => [pathKey(f.from), { error: f.error, to: fileNameOf(f.to), asked }]));
    followRenames(outcome.renamed);
    if (outcome.renamed.length) showToast(toast(outcome.renamed.length), 'success');
    if (outcome.without_undo) showToast(STRINGS.DEMO_RENAME.noUndo(outcome.without_undo, outcome.renamed.length), 'warning', 10000);
    reportFailures(outcome.failed);
    reportGivenUp(outcome.given_up ?? []);
  } catch {
    // ipc_bridge already said why.
  } finally {
    renaming = null;
    hideBar($('#rename-progress'));
    busy = false;
    refresh();
    forgetOtherFolder();
    if (doneLine) setStatus(doneLine);
    refreshUndo();
  }
}

function setStatus(text) {
  const el = $('#rename-status');
  if (el) el.textContent = text;
}

function showErrors(selector, errors) {
  const el = $(selector);
  if (!el) return;
  el.textContent = errors.join(' ');
  el.style.display = errors.length ? '' : 'none';
}

function insertAtCursor(text) {
  const input = chipTarget || $('#rename-pov-template');
  if (!input) return;
  const start = input.selectionStart ?? input.value.length;
  const end = input.selectionEnd ?? start;
  // A modifier or a | goes inside the placeholder the cursor sits just
  // after; after a |, the cursor stays inside for the word to be typed.
  const fallback = text === '|';
  const into = (text.startsWith(':') || fallback) && start === end && input.value[end - 1] === '}';
  const from = into ? end - 1 : start;
  const to = into ? end - 1 : end;
  input.value = input.value.slice(0, from) + text + input.value.slice(to);
  const caret = from + text.length + (into && !fallback ? 1 : 0);
  input.setSelectionRange(caret, caret);
  input.focus();
  input.dispatchEvent(new Event('input'));
  input.dispatchEvent(new Event('change'));
}

/** The demo type of the template the chips insert into. */
function chipType() {
  return chipTarget?.id === 'rename-hltv-template' ? 'hltv' : 'pov';
}

let chipsKey = null;
function renderChips() {
  const box = $('#rename-chips');
  if (!box) return;
  // Every placeholder, always in the same place, one row per group of the
  // catalogue the clip name shares (#751) and a Format row for the
  // modifiers; the ones the focused template's demo type doesn't have are
  // greyed out and say why. Each shows its value for the first demo of
  // that type.
  const type = chipType();
  const first = facts.find((f) => !f.error && (f.demo_type === 'hltv' ? 'hltv' : 'pov') === type);
  const values = first ? demoValues(first, getProjectTeams()) : null;
  const key = JSON.stringify([type, values]);
  if (key === chipsKey && box.childElementCount) return;
  chipsKey = key;
  const D = STRINGS.DEMO_RENAME;
  renderPlaceholderChips(box, {
    groups: DEMO_PLACEHOLDER_GROUPS,
    titleFor: (name) => D.chipTitle(placeholderDescription('demo', name), values?.[name])
      + (WITH_FALLBACK.has(name) ? ` ${STRINGS.PLACEHOLDERS.noValueNote(name)}` : ''),
    usable: new Set(placeholdersFor(type)),
    unusableTitle: (name) => D.povOnly(`{${name}}`),
    fallbackNames: DEMO_PLACEHOLDERS,
    chipClass: 'rename-chip',
    onInsert: insertAtCursor,
  });
}

function statusNote(row) {
  const D = STRINGS.DEMO_RENAME;
  switch (row.status) {
    case 'same': return D.STATUS_SAME;
    case 'skipped': return D.STATUS_SKIPPED;
    case 'unreadable': return D.statusUnreadable(row.error);
    case 'template': return D.STATUS_TEMPLATE;
    case 'partial': return D.STATUS_PARTIAL;
    case 'toolong': return D.STATUS_TOO_LONG;
    default: return '';
  }
}

/** What each demo type's new names are made from. */
function templateKeys() {
  const { pov, hltv, lowercase } = getDemoRenameTemplates();
  return { pov: `${lowercase} ${pov}`, hltv: `${lowercase} ${hltv}` };
}

/** Why the last Rename or Undo left `row`'s demo, until another name is asked
 *  for; '' for none. Not told by the name itself: the rest of the batch can
 *  free a better one for the demo. */
function failureNote(row) {
  const failed = failures.get(pathKey(row.path));
  if (!failed) return '';
  if (failed.asked === null) return STRINGS.DEMO_RENAME.notPutBack(failed.error);
  if (failed.asked[row.demoType] !== templateKeys()[row.demoType]) return '';
  return row.to === failed.to || row.to === row.from
    ? STRINGS.DEMO_RENAME.keptItsName(failed.error) : STRINGS.DEMO_RENAME.notRenamedTo(failed.to, failed.error);
}

function renderTable() {
  const body = $('#rename-body');
  if (!body) return;
  const cell = (text, className) => {
    const td = document.createElement('td');
    td.textContent = text;
    if (className) td.className = className;
    return td;
  };
  if (!facts.length) {
    const td = cell(listing ? '' : (listedOnce ? STRINGS.DEMO_RENAME.NO_DEMOS : STRINGS.DEMO_RENAME.TABLE_EMPTY), 'table-empty');
    td.colSpan = 4;
    const tr = document.createElement('tr');
    tr.append(td);
    body.replaceChildren(tr);
    return;
  }
  body.replaceChildren(...rows.map((row) => {
    const tr = document.createElement('tr');
    // An unticked row stays listed, dimmed: it's left as it is.
    tr.classList.toggle('rename-unticked', !selected.has(row.path));
    const tdCb = document.createElement('td');
    tdCb.className = 'rename-center';
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = selected.has(row.path);
    cb.disabled = busy;
    cb.addEventListener('change', () => {
      if (cb.checked) selected.add(row.path); else selected.delete(row.path);
      refresh();
    });
    tdCb.append(cb);
    const current = cell(row.from);
    current.title = row.path;
    const renamed = row.status === 'rename';
    const next = cell(renamed ? row.to : statusNote(row), renamed ? 'rename-new' : 'rename-note');
    next.title = next.textContent;
    if (row.numbered) {
      next.classList.add('rename-numbered');
      next.title = STRINGS.DEMO_RENAME.NUMBERED_TITLE;
    }
    if (row.scoreBefore && renamed) {
      next.textContent += ' *';
      next.title = [row.numbered ? STRINGS.DEMO_RENAME.NUMBERED_TITLE : '', STRINGS.DEMO_RENAME.SCORE_BEFORE_TITLE].join(' ').trim();
    }
    const failed = failureNote(row);
    if (failed) {
      const why = document.createElement('div');
      why.className = 'rename-note';
      why.textContent = failed;
      next.append(why);
    }
    const type = cell('', 'rename-center');
    const chip = document.createElement('span');
    chip.className = `rename-type rename-type-${row.demoType.toLowerCase()}`;
    chip.textContent = row.demoType.toUpperCase();
    type.append(chip);
    tr.append(tdCb, current, next, type);
    return tr;
  }));
}

function updateButtons() {
  const count = rows.filter((r) => r.status === 'rename').length;
  const apply = $('#rename-apply-btn');
  if (apply) {
    apply.disabled = busy || listing || count === 0;
    apply.textContent = count ? STRINGS.DEMO_RENAME.applyButton(count) : STRINGS.DEMO_RENAME.APPLY_BUTTON;
  }
  const list = $('#rename-list-btn');
  if (list) list.disabled = busy || listing;
  const cancel = $('#rename-cancel-btn');
  if (cancel) cancel.disabled = !listing;
  const all = $('#rename-select-all');
  if (all) {
    all.checked = facts.length > 0 && facts.every((f) => selected.has(f.path));
    all.disabled = busy || listing;
  }
}

/** Re-checks both templates and rebuilds the preview. */
function refresh() {
  const templates = getDemoRenameTemplates();
  showErrors('#rename-pov-errors', parseDemoTemplate(templates.pov, 'pov').errors);
  showErrors('#rename-hltv-errors', parseDemoTemplate(templates.hltv, 'hltv').errors);
  rows = planRenames(facts, {
    povTemplate: templates.pov,
    hltvTemplate: templates.hltv,
    lowercase: templates.lowercase,
    projectTeams: getProjectTeams(),
    selected,
    partial,
  });
  renderChips();
  renderTable();
  updateButtons();
  // A tick or a template edit changes how many will be renamed.
  if (listedOnce && !listing) showListed();
}

async function refreshUndo() {
  const btn = $('#rename-undo-btn');
  if (!btn) return;
  const batch = await demoRenameUndoable();
  btn.disabled = busy || !batch;
  btn.title = batch
    ? STRINGS.DEMO_RENAME.undoTitle(batch.count, batch.folders ?? [], new Date(batch.created_unix_secs * 1000).toLocaleString())
    : STRINGS.DEMO_RENAME.NOTHING_TO_UNDO;
}

async function listDemos() {
  const folder = $('#audit-target-folder-input')?.value?.trim();
  if (!folder) {
    showToast(STRINGS.DEMO_RENAME.CHOOSE_FOLDER_FIRST, 'error');
    return;
  }
  listing = true;
  facts = [];
  failures = new Map();
  partial = false;
  listedFolder = folder;
  refresh();
  showListProgress(null);
  let cancelled = false;
  let failed = false;
  try {
    facts = await demoRenameList(folder);
    cancelled = cancelRequested;
  } catch {
    // ipc_bridge already said why.
    facts = [];
    failed = true;
  } finally {
    listing = false;
    cancelRequested = false;
    hideListProgress();
  }
  partial = cancelled;
  selected = new Set(facts.map((f) => f.path));
  listedOnce = !failed;
  refresh();
  if (failed) showNoList();
  if (cancelled) setStatus(STRINGS.DEMO_RENAME.CANCELLED);
  forgetOtherFolder();
}

/** Empties the list once the Target Folder is another one: the page showed
 *  the new folder over the old one's demos, and Rename renamed those. */
function forgetOtherFolder() {
  if (listing || busy || !listedOnce || $('#audit-target-folder-input')?.value?.trim() === listedFolder) return;
  facts = [];
  selected = new Set();
  failures = new Map();
  listedOnce = false;
  refresh();
  showNoList();
}

function showNoList() {
  setStatus('');
  setAuditorFooter('rename', STRINGS.DEMO_RENAME.footer(0, 0));
}

function showListed() {
  const renames = rows.filter((r) => r.status === 'rename').length;
  setStatus(STRINGS.DEMO_RENAME.listed(facts.length, renames));
  setAuditorFooter('rename', STRINGS.DEMO_RENAME.footer(facts.length, renames));
}

/** Points each listed demo at its new path, so the preview stays right
 *  without reading the folder again. Its folder stays as it was listed: an
 *  older batch can spell it another way, and the plan would take it for a
 *  second folder with its own free names. */
function followRenames(renamed) {
  const byOld = new Map(renamed.map((r) => [pathKey(r.from), r.to]));
  facts = facts.map((f) => {
    const to = byOld.get(pathKey(f.path));
    if (!to) return f;
    const fileName = fileNameOf(to);
    const path = f.path.slice(0, f.path.length - f.file_name.length) + fileName;
    if (selected.delete(f.path)) selected.add(path);
    return { ...f, path, file_name: fileName };
  });
}

function reportFailures(failed) {
  if (!failed.length) return;
  console.error('Demo renames that failed:', failed);
  const first = failed[0];
  showToast(STRINGS.DEMO_RENAME.failedToast(failed.length, `${first.from}: ${first.error}`), 'error');
}

/** Renames Undo gave up putting back: their demos keep their new names. */
function reportGivenUp(givenUp) {
  if (!givenUp.length) return;
  const first = givenUp[0];
  showToast(STRINGS.DEMO_RENAME.givenUpToast(givenUp.length, `${fileNameOf(first.to)} (was ${fileNameOf(first.from)})`), 'warning');
}

async function applyRenames() {
  const pairs = renamePairs(rows);
  if (!pairs.length) return;
  const ok = await themedConfirm(STRINGS.DEMO_RENAME.confirmMessage(listedFolder), {
    title: STRINGS.DEMO_RENAME.confirmTitle(pairs.length),
    confirmLabel: STRINGS.DEMO_RENAME.CONFIRM_OK,
  });
  if (!ok) return;
  await runRenames('apply', pairs.length, () => demoRenameApply(pairs), STRINGS.DEMO_RENAME.renamedToast);
}

async function undoLast() {
  await runRenames('undo', 0, () => demoRenameUndo(), STRINGS.DEMO_RENAME.undoneToast);
}

/**
 * Wires the panel. `projectTeams()` gives the loaded project's Teams list
 * (#445) for the team placeholders; `onChange()` runs when a template
 * settles (blur, Enter, a chip, Default), to save it.
 */
export function initDemoRenamePane({ projectTeams, onChange } = {}) {
  if (projectTeams) getProjectTeams = projectTeams;
  // A Use as name edited on the Players tab (#686) changes the new names.
  onUseAsChange(refresh);
  const inputs = [
    ['#rename-pov-template', '#rename-pov-reset', DEFAULT_POV_TEMPLATE],
    ['#rename-hltv-template', '#rename-hltv-reset', DEFAULT_HLTV_TEMPLATE],
  ];
  for (const [inputSel, resetSel, fallback] of inputs) {
    const input = $(inputSel);
    if (!input) return;
    if (!input.value) input.value = fallback;
    input.addEventListener('focus', () => {
      chipTarget = input;
      renderChips();
    });
    input.addEventListener('input', refresh);
    input.addEventListener('change', () => {
      refresh();
      if (onChange) onChange();
    });
    $(resetSel)?.addEventListener('click', () => {
      input.value = fallback;
      refresh();
      if (onChange) onChange();
    });
  }
  $('#rename-lowercase')?.addEventListener('change', () => {
    refresh();
    if (onChange) onChange();
  });
  $('#rename-select-all')?.addEventListener('change', (e) => {
    selected = e.target.checked ? new Set(facts.map((f) => f.path)) : new Set();
    refresh();
  });
  $('#rename-list-btn')?.addEventListener('click', listDemos);
  $('#audit-target-folder-input')?.addEventListener('input', forgetOtherFolder);
  $('#rename-cancel-btn')?.addEventListener('click', () => {
    cancelRequested = true;
    demoRenameCancel().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
  });
  $('#rename-apply-btn')?.addEventListener('click', applyRenames);
  $('#rename-undo-btn')?.addEventListener('click', undoLast);
  listen('demo_rename_progress', (event) => {
    if (listing) showListProgress(event.payload);
  });
  listen('demo_rename_apply_progress', (event) => showRenameProgress(event.payload))
    .catch((err) => console.error('Failed to register demo_rename_apply_progress listener:', err));
  refresh();
  refreshUndo();
}
