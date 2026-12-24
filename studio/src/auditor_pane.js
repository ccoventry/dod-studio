import { pickPath } from './pick_path.js';
import { themedConfirm } from './themed_confirm.js';
import { listen } from '@tauri-apps/api/event';
import { runDemoAudit, deleteAuditFiles, cancelAudit, revealInExplorer, openRecycleBin } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { createAuditFolders } from './audit_folders.js';
import { createAuditConsolidate } from './audit_consolidate_ui.js';
import { singlesAfterDelete } from './audit_consolidate.js';
import { setAuditorFooter } from './auditor_footer.js';
import {
  shownPath, auditProgressView, deleteProgressView, startsTicked, withoutDeleted,
  auditTotals, wastedSizeText, fileStatus, keepFile, keepPicksIn,
  withAuditOrder, shownFiles, keptChanged, markNotCopies, isNotCopy,
  auditFoldersKey, canDelete, copiesToDelete, backupChip, backedUpWithout,
} from './audit_duplicates.js';
import { createClock, readLastRun, rememberLastRun, showBar } from './progress_view.js';
import { durationTextMs } from './time_format.js';
import { BYTES_PER_MB } from './byte_size.js';

/// Demo Auditor › Duplicates (#844). `getDemos` is the project's queue:
/// copies in it are kept first and never start ticked. `relocateMoved(pairs)`
/// points queued demos at the files Consolidate moved (#872), and `isHeld`
/// says a capture batch is running or about to, when it moves none. Returns
/// Consolidate's isMovingDemos, moveKind, onMovingChange and stopMoving.
/// `onSettingsChange` saves the app settings when "Show demos backed up in
/// archives" changes (#929).
export function initAuditorPane({ getDemos = () => [], relocateMoved = () => 0, isHeld = () => false, onSettingsChange = () => {} } = {}) {
  let currentAuditResults = [];
  // Demos without copies and the folders walked, for Consolidate (#872).
  let currentSingles = [];
  let currentRoots = [];
  let consolidating = false;
  let consolidate = null;
  // Every loose demo an archive holds a copy of (#929), in a group or not:
  // listed in a section of its own below the groups.
  let backedUp = [];
  let backedUpExpanded = true;
  // Groups default to expanded; this tracks the exceptions. Reset on every
  // new audit run so a fresh result set always starts fully expanded.
  let collapsedGroups = new Set();
  let running = false;
  let deleting = null; // { permanent } while a delete runs

  const targetFolderInput = document.querySelector('#audit-target-folder-input');
  const browseFolderBtn = document.querySelector('#audit-browse-folder-btn');
  const runAuditBtn = document.querySelector('#run-audit-btn');
  const cancelAuditBtn = document.querySelector('#cancel-audit-btn');
  const deleteBtn = document.querySelector('#delete-selected-audits-btn');
  const deletePermanentBtn = document.querySelector('#delete-permanent-audits-btn');
  const preferFolderBtn = document.querySelector('#audit-prefer-folder-btn');
  const selectAllCb = document.querySelector('#audit-select-all');
  const progressEl = document.querySelector('#audit-progress');
  const statusTextEl = document.querySelector('#audit-status-text');
  const currentEl = document.querySelector('#audit-status-current');
  const footerEl = document.querySelector('#audit-list-footer');
  const tbody = document.querySelector('#audit-results-body');

  const folders = createAuditFolders({ onChange: () => refreshStartButtonState(), onSettingsChange });

  // To see or restore what a delete moved there.
  document.querySelector('#open-recycle-bin-btn')
    ?.addEventListener('click', () => { openRecycleBin(); });

  function setAuditFooterSummary(text) {
    if (footerEl) footerEl.textContent = text;
    setAuditorFooter('duplicates', text);
  }

  function refreshStartButtonState() {
    if (!runAuditBtn) return;
    runAuditBtn.disabled = running || !!deleting || consolidating || !folders.canStart();
    consolidate?.refreshButtons();
  }
  refreshStartButtonState();

  function setStatus(text, current = '') {
    if (statusTextEl) statusTextEl.textContent = text;
    if (currentEl) currentEl.textContent = current;
  }

  // The running audit: when it started, how many folders the last audit of
  // the same folders listed (the walk's bar measures against it), the most
  // this one has listed so far, and the last view drawn, which the clock
  // redraws every second.
  let expectedFolders = 0;
  let foldersSeen = 0;
  let lastView = null;
  const clock = createClock({ redraw: () => { if (lastView) showProgress(lastView); } });

  function showProgress(view) {
    if (!progressEl) return;
    lastView = view;
    showBar(progressEl, view);
    setStatus(view.text + (running ? clock.suffix() : ''), view.current);
  }

  function hideProgress() {
    if (progressEl) progressEl.hidden = true;
  }

  if (browseFolderBtn) {
    browseFolderBtn.addEventListener('click', async () => {
      try {
        const selected = await pickPath({
          field: 'auditor.target_folder',
          current: targetFolderInput?.value?.trim(),
          directory: true,
          multiple: false,
          title: STRINGS.AUDITOR.SELECT_FOLDER_DIALOG_TITLE,
        });
        if (selected) {
          const path = Array.isArray(selected) ? selected[0] : selected;
          if (targetFolderInput) {
            targetFolderInput.value = path;
            // The other tabs follow the folder too (#624).
            targetFolderInput.dispatchEvent(new Event('input'));
          }
          refreshStartButtonState();
        }
      } catch (err) {
        console.error('Error selecting audit target folder:', err);
      }
    });
  }

  listen('audit_progress', (event) => {
    if (!running) return;
    foldersSeen = Math.max(foldersSeen, event.payload?.folders ?? 0);
    showProgress(auditProgressView(event.payload, expectedFolders));
  });
  listen('audit_delete_progress', (event) => {
    if (deleting) showProgress(deleteProgressView(event.payload, deleting.permanent));
  });

  if (runAuditBtn) {
    runAuditBtn.addEventListener('click', async () => {
      if (!folders.canStart()) {
        showToast(STRINGS.AUDITOR.CHOOSE_FOLDER_FIRST, 'error');
        return;
      }
      const { paths, allDrives, lookInZips } = folders.getRequest();
      const queued = (getDemos() || []).map((d) => d?.path).filter(Boolean);

      running = true;
      collapsedGroups = new Set();
      currentAuditResults = [];
      currentSingles = [];
      backedUp = [];
      backedUpExpanded = true;
      refreshStartButtonState();
      folders.setLocked(true);
      if (cancelAuditBtn) cancelAuditBtn.disabled = false;
      setDeleteButtons(0);
      const foldersKey = auditFoldersKey(paths, allDrives);
      expectedFolders = readLastRun(foldersKey);
      foldersSeen = 0;
      clock.start();
      showProgress(auditProgressView(null, expectedFolders));
      if (tbody) tbody.innerHTML = `<tr><td colspan="5" class="table-empty">${STRINGS.AUDITOR.AUDITING_IN_PROGRESS_ROW}</td></tr>`;

      try {
        const outcome = await runDemoAudit(paths, allDrives, queued, lookInZips);
        const seconds = durationTextMs(clock.ms());
        currentAuditResults = withAuditOrder(outcome?.groups);
        currentSingles = outcome?.singles ?? [];
        currentRoots = outcome?.roots ?? [];
        backedUp = outcome?.cancelled ? [] : (outcome?.backed_up ?? []);
        renderAuditResults({ resetTicks: true });
        if (!outcome?.cancelled) rememberLastRun(foldersKey, foldersSeen);
        setStatus(outcome?.cancelled
          ? STRINGS.AUDITOR.CANCELLED_STATUS
          : STRINGS.AUDITOR.doneStatus(outcome?.demos ?? 0, currentAuditResults.length, seconds, outcome?.archive_demos ?? 0));
        if (outcome?.cancelled && tbody) {
          tbody.innerHTML = `<tr><td colspan="5" class="table-empty">${STRINGS.AUDITOR.CANCELLED_ROW}</td></tr>`;
        }
      } catch (e) {
        setStatus(STRINGS.AUDITOR.auditFailedRow(e));
        if (tbody) {
          tbody.innerHTML = '';
          const tr = document.createElement('tr');
          const td = document.createElement('td');
          td.colSpan = 5;
          td.className = 'table-empty';
          td.textContent = STRINGS.AUDITOR.auditFailedRow(e);
          tr.appendChild(td);
          tbody.appendChild(tr);
        }
      } finally {
        running = false;
        clock.stop();
        lastView = null;
        hideProgress();
        folders.setLocked(false);
        if (cancelAuditBtn) cancelAuditBtn.disabled = true;
        refreshStartButtonState();
        updateDeleteButtonState();
        consolidate?.resultsChanged();
      }
    });
  }

  if (cancelAuditBtn) {
    cancelAuditBtn.addEventListener('click', async () => {
      cancelAuditBtn.disabled = true;
      setStatus(STRINGS.AUDITOR.CANCELLING_STATUS);
      try {
        await cancelAudit();
      } catch {
        // ipc_bridge already toasts; leave the in-flight audit to resolve
        // on its own and re-enable buttons via the runAuditBtn handler's
        // finally block.
      }
    });
  }

  function toggleGroup(groupIdx) {
    if (collapsedGroups.has(groupIdx)) {
      collapsedGroups.delete(groupIdx);
    } else {
      collapsedGroups.add(groupIdx);
    }
    renderAuditResults();
  }

  // Ticks survive collapsing a group and re-rendering.
  let ticked = new Set();

  function renderAuditResults({ resetTicks = false } = {}) {
    if (!tbody) return;

    const backedUpNote = backedUp.length ? STRINGS.AUDITOR.footerBackedUp(backedUp.length) : '';
    if (currentAuditResults.length === 0) {
      tbody.innerHTML = `<tr><td colspan="5" class="table-empty">${STRINGS.AUDITOR.NO_DUPLICATES_ROW}</td></tr>`;
      renderBackedUp();
      setDeleteButtons(0);
      setAuditFooterSummary(STRINGS.AUDITOR.FOOTER_DEFAULT + backedUpNote);
      return;
    }
    if (resetTicks) {
      ticked = new Set();
      currentAuditResults.forEach((g) => g.files.forEach((f, i) => { if (startsTicked(f, i)) ticked.add(f.path); }));
    }

    tbody.innerHTML = '';
    currentAuditResults.forEach((group, groupIdx) => {
      const sizeMb = (group.size / BYTES_PER_MB).toFixed(2);
      const hashStr = group.header_hash.toString(16);
      const isExpanded = !collapsedGroups.has(groupIdx);

      const groupRow = document.createElement('tr');
      groupRow.className = 'audit-group-row';
      groupRow.innerHTML = `
        <td></td>
        <td><button class="group-toggle-btn" type="button">${STRINGS.AUDITOR.groupToggleLabel(isExpanded, group.files.length)}</button></td>
        <td>-</td>
        <td class="text-muted">${STRINGS.AUDITOR.identicalHash(hashStr)}</td>
        <td></td>
      `;
      groupRow.querySelector('.group-toggle-btn').addEventListener('click', () => toggleGroup(groupIdx));
      // A kept copy picked by hand says so, with the way back to the
      // audit's pick, so a stray click is easy to see and undo.
      if (keptChanged(group)) {
        const cell = groupRow.lastElementChild;
        cell.className = 'audit-keep-changed';
        const note = document.createElement('span');
        note.textContent = STRINGS.AUDITOR.KEEP_CHANGED_NOTE;
        note.style.color = 'var(--warn-note)';
        const reset = document.createElement('button');
        reset.type = 'button';
        reset.className = 'audit-keep-reset-btn';
        reset.textContent = STRINGS.AUDITOR.KEEP_RESET_BUTTON;
        reset.title = STRINGS.AUDITOR.keepResetTitle(shownPath(group.auditPick));
        reset.disabled = running || !!deleting;
        reset.addEventListener('click', () => keepInstead(groupIdx, group.auditPick));
        cell.append(note, ' ', reset);
      }
      tbody.appendChild(groupRow);

      if (!isExpanded) return;

      shownFiles(group).forEach(({ file, kept }) => {
        const fileIdx = kept ? 0 : 1;
        const notCopy = !kept && isNotCopy(group, file.path);
        const tr = document.createElement('tr');
        tr.className = kept ? 'audit-file-row audit-kept' : 'audit-file-row';
        // The kept copy stands out where it is: rows don't move when
        // another copy is picked.
        if (kept) tr.style.background = 'var(--keep-wash)';

        const tdCb = document.createElement('td');
        const cb = document.createElement('input');
        cb.type = 'checkbox';
        cb.className = 'audit-row-cb';
        cb.dataset.file = file.path;
        if (fileIdx === 0) {
          cb.disabled = true; // The kept copy is never deleted.
          cb.title = STRINGS.AUDITOR.ORIGINAL_FILE_TITLE;
        } else if (notCopy) {
          cb.disabled = true; // A different demo: nothing to delete.
          cb.title = STRINGS.AUDITOR.NOT_A_COPY_TITLE;
        } else {
          cb.checked = ticked.has(file.path);
          if (file.in_use) cb.title = STRINGS.AUDITOR.IN_USE_TITLE;
        }
        cb.addEventListener('change', () => {
          if (cb.checked) ticked.add(file.path); else ticked.delete(file.path);
          updateDeleteButtonState();
        });
        tdCb.appendChild(cb);

        // Which copy to keep: the audit's pick, or any other one (#844).
        const tdStatus = document.createElement('td');
        tdStatus.className = 'audit-file-status';
        const keepLabel = document.createElement('label');
        keepLabel.className = 'audit-keep';
        keepLabel.title = fileIdx === 0 ? STRINGS.AUDITOR.ORIGINAL_FILE_TITLE : STRINGS.AUDITOR.KEEP_THIS_TITLE;
        const keepRadio = document.createElement('input');
        keepRadio.type = 'radio';
        keepRadio.name = `audit-keep-${groupIdx}`;
        keepRadio.checked = fileIdx === 0;
        keepRadio.addEventListener('change', () => keepInstead(groupIdx, file.path));
        const status = notCopy ? STRINGS.AUDITOR.NOT_A_COPY_LABEL : fileStatus(file, fileIdx);
        keepLabel.append(keepRadio, document.createTextNode(` ${status.trim()}`));
        if (notCopy) {
          keepLabel.title = STRINGS.AUDITOR.NOT_A_COPY_TITLE;
          keepLabel.style.color = 'var(--warn-note)';
        }
        tdStatus.appendChild(keepLabel);

        const tdSize = document.createElement('td');
        tdSize.textContent = STRINGS.AUDITOR.megabytesLabel(sizeMb);

        const displayPath = shownPath(file.path);
        const tdPath = pathCell(file);
        if (notCopy) {
          tdPath.style.color = 'var(--warn-note)';
        } else if (fileIdx > 0) {
          tdPath.style.color = 'var(--danger-pale)';
        } else {
          tdPath.style.fontWeight = 'bold';
          tdPath.style.color = 'var(--ok-keep)';
          keepLabel.style.color = 'var(--ok-keep)';
          keepLabel.style.fontWeight = 'bold';
        }

        tr.appendChild(tdCb);
        tr.appendChild(tdStatus);
        tr.appendChild(tdSize);
        tr.appendChild(tdPath);
        tr.appendChild(actionCell(displayPath));
        tbody.appendChild(tr);
      });
    });
    renderBackedUp();

    const { copies, wastedBytes } = auditTotals(currentAuditResults);
    setAuditFooterSummary(STRINGS.AUDITOR.footerSummary(copies, wastedSizeText(wastedBytes)) + backedUpNote);

    updateDeleteButtonState();
  }

  /// A row's File Path cell: the path, and the backed-up chip when an
  /// archive holds a copy (#929).
  function pathCell(file) {
    const td = document.createElement('td');
    td.className = 'audit-file-path';
    td.textContent = shownPath(file.path);
    const chip = backupChip(file);
    if (chip) {
      const span = document.createElement('span');
      span.className = 'audit-backup-chip';
      span.textContent = chip.text;
      span.title = chip.title;
      td.append(' ', span);
    }
    return td;
  }

  /// A row's Action cell: Copy Path and Open Folder.
  function actionCell(displayPath) {
    const td = document.createElement('td');
    const copyBtn = document.createElement('button');
    copyBtn.type = 'button';
    copyBtn.textContent = STRINGS.AUDITOR.COPY_PATH_BUTTON;
    copyBtn.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(displayPath);
        showToast(STRINGS.AUDITOR.PATH_COPIED_TOAST, 'info');
      } catch (err) {
        console.error('Clipboard write failed:', err);
        showToast(STRINGS.AUDITOR.COPY_PATH_FAILED_TOAST, 'error');
      }
    });
    const openBtn = document.createElement('button');
    openBtn.type = 'button';
    openBtn.textContent = STRINGS.AUDITOR.OPEN_FOLDER_BUTTON;
    openBtn.addEventListener('click', () => {
      revealInExplorer(displayPath).catch(() => {}); // revealInExplorer already toasts and logs the failure
    });
    td.append(copyBtn, openBtn);
    return td;
  }

  /// Below the groups: every loose demo an archive holds a copy of (#929),
  /// with or without loose copies, so a demo in no group still shows it is
  /// backed up. Nothing here can be ticked.
  function renderBackedUp() {
    if (!tbody || !backedUp.length) return;
    const head = document.createElement('tr');
    head.className = 'audit-group-row audit-backed-up-row';
    head.innerHTML = '<td></td><td><button class="group-toggle-btn" type="button"></button></td><td>-</td><td class="text-muted"></td><td></td>';
    const toggle = head.querySelector('.group-toggle-btn');
    toggle.textContent = STRINGS.AUDITOR.backedUpSectionLabel(backedUpExpanded, backedUp.length);
    toggle.addEventListener('click', () => {
      backedUpExpanded = !backedUpExpanded;
      renderAuditResults();
    });
    head.children[3].textContent = STRINGS.AUDITOR.BACKED_UP_SECTION_NOTE;
    tbody.appendChild(head);
    if (!backedUpExpanded) return;
    backedUp.forEach((file) => {
      const tr = document.createElement('tr');
      tr.className = 'audit-file-row audit-backed-up-file';
      const tdStatus = document.createElement('td');
      tdStatus.className = 'audit-file-status';
      if (file.in_use) tdStatus.textContent = STRINGS.AUDITOR.IN_USE[file.in_use];
      const tdSize = document.createElement('td');
      tdSize.textContent = '-';
      tr.append(document.createElement('td'), tdStatus, tdSize, pathCell(file), actionCell(shownPath(file.path)));
      tbody.appendChild(tr);
    });
  }

  /// Keeps `path` instead of group `groupIdx`'s current pick.
  function applyKeep(groupIdx, path) {
    const { groups, untick, tick } = keepFile(currentAuditResults, groupIdx, path);
    currentAuditResults = groups;
    if (untick) ticked.delete(untick);
    if (tick) ticked.add(tick);
    return !!untick;
  }

  function keepInstead(groupIdx, path) {
    applyKeep(groupIdx, path);
    renderAuditResults();
    consolidate?.resultsChanged();
  }

  // Keep the copies in one folder, over every group at once: a long list
  // needs no row-by-row picking (#844).
  preferFolderBtn?.addEventListener('click', async () => {
    let folder;
    try {
      folder = await pickPath({ field: 'auditor.keep_folder', directory: true, multiple: false, title: STRINGS.AUDITOR.PREFER_FOLDER_DIALOG_TITLE });
    } catch (err) {
      console.error('Error picking the folder to keep:', err);
      return;
    }
    if (!folder) return;
    folder = Array.isArray(folder) ? folder[0] : folder;
    let changed = 0;
    let found = 0;
    keepPicksIn(currentAuditResults, folder).forEach(({ groupIdx, path, already }) => {
      found += 1;
      if (!already && applyKeep(groupIdx, path)) changed += 1;
    });
    renderAuditResults();
    consolidate?.resultsChanged();
    showToast(STRINGS.AUDITOR.preferFolderToast(found, changed, folder), found ? 'success' : 'info');
  });

  /// The ticked copies still in the results (a collapsed group's count too),
  /// each with the copy its group keeps, which the delete compares it to.
  function tickedCopies() {
    return copiesToDelete(currentAuditResults, ticked);
  }

  function tickedFiles() {
    return tickedCopies().map((c) => c.path);
  }

  function setDeleteButtons(n) {
    const busy = running || !!deleting || consolidating;
    if (preferFolderBtn) preferFolderBtn.disabled = busy || currentAuditResults.length === 0;
    if (deleteBtn) {
      deleteBtn.disabled = busy || n === 0;
      deleteBtn.textContent = STRINGS.AUDITOR.recycleNSelectedFiles(n);
    }
    if (deletePermanentBtn) {
      deletePermanentBtn.disabled = busy || n === 0;
      deletePermanentBtn.textContent = STRINGS.AUDITOR.deleteNPermanently(n);
    }
  }

  function updateDeleteButtonState() {
    setDeleteButtons(tickedFiles().length);
  }

  if (selectAllCb) {
    selectAllCb.addEventListener('change', (e) => {
      const isChecked = e.target.checked;
      currentAuditResults.forEach((g) => g.files.slice(1).forEach((f) => {
        if (isChecked && canDelete(g, f)) ticked.add(f.path); else ticked.delete(f.path);
      }));
      renderAuditResults();
    });
  }

  async function deleteTicked(permanent) {
    const copies = tickedCopies();
    const filesToDelete = copies.map((c) => c.path);
    if (filesToDelete.length === 0) return;
    const question = permanent
      ? STRINGS.AUDITOR.deletePermanentlyConfirm(filesToDelete.length)
      : STRINGS.AUDITOR.recycleConfirm(filesToDelete.length);
    if (!(await themedConfirm(question, { destructive: true }))) return;

    deleting = { permanent };
    setDeleteButtons(filesToDelete.length);
    refreshStartButtonState();
    showProgress(deleteProgressView({ step: 'checking', done: 0, total: filesToDelete.length }, permanent));
    try {
      const { deleted = [], failed = [] } = (await deleteAuditFiles(copies, permanent)) ?? {};
      if (deleted.length) {
        showToast(permanent
          ? STRINGS.AUDITOR.deletedFilesToast(deleted.length)
          : STRINGS.AUDITOR.recycledFilesToast(deleted.length), 'success');
      }
      if (failed.length) {
        showToast(STRINGS.AUDITOR.someNotDeletedToast(failed.length, failed[0].error), 'error');
      }
      deleted.forEach((p) => ticked.delete(p));
      // A group left with one file has no copies now: Consolidate moves it.
      currentSingles = [...currentSingles, ...singlesAfterDelete(currentAuditResults, deleted)];
      currentAuditResults = withoutDeleted(currentAuditResults, deleted);
      backedUp = backedUpWithout(backedUp, deleted);
      // A copy with other bytes is a different demo: marked, never ticked again.
      const notCopies = failed.filter((f) => f.not_a_copy).map((f) => f.path);
      notCopies.forEach((p) => ticked.delete(p));
      currentAuditResults = markNotCopies(currentAuditResults, notCopies);
      setStatus(STRINGS.AUDITOR.deletedStatus(deleted.length, failed.length, permanent));
      if (selectAllCb) selectAllCb.checked = false;
    } catch (e) {
      // ipc_bridge toasts the error.
      setStatus(STRINGS.AUDITOR.deletionFailedToast(e));
    } finally {
      deleting = null;
      if (progressEl) progressEl.hidden = true;
      renderAuditResults();
      refreshStartButtonState();
      consolidate?.resultsChanged();
    }
  }

  deleteBtn?.addEventListener('click', () => deleteTicked(false));
  deletePermanentBtn?.addEventListener('click', () => deleteTicked(true));

  // Consolidate… (#872): audit_consolidate_ui.js.
  consolidate = createAuditConsolidate({
    getAudit: () => ({ groups: currentAuditResults, singles: currentSingles, roots: currentRoots }),
    isBusy: () => running || !!deleting,
    isHeld,
    setBusy: (on) => {
      consolidating = on;
      folders.setLocked(on);
      refreshStartButtonState();
      updateDeleteButtonState();
    },
    showProgress,
    hideProgress,
    setStatus: (text) => setStatus(text),
    relocateMoved,
    markNotCopies: (paths) => {
      paths.forEach((p) => ticked.delete(p));
      currentAuditResults = markNotCopies(currentAuditResults, paths);
      renderAuditResults();
    },
    // The list names files that have moved: it's stale until the next audit.
    onMoved: () => {
      currentAuditResults = [];
      currentSingles = [];
      backedUp = [];
      ticked = new Set();
      renderAuditResults();
      if (tbody) tbody.innerHTML = `<tr><td colspan="5" class="table-empty">${STRINGS.AUDITOR.CONSOLIDATED_ROW}</td></tr>`;
    },
  });
  const { isMovingDemos, moveKind, onMovingChange, stopMoving } = consolidate;
  return { isMovingDemos, moveKind, onMovingChange, stopMoving };
}
