// audit_consolidate_ui.js — Demo Auditor › Duplicates › Consolidate… (#872):
// the destination, layout and game-folder tick, the preview line, Move
// Demos with its progress and Cancel, and Undo. The pure parts are in
// audit_consolidate.js.
import { pickPath } from './pick_path.js';
import { listen } from '@tauri-apps/api/event';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { isTryBusy } from './watch_in_game_logic.js';
import { isUpdateInstalling } from './update_install_state.js';
import { STRINGS } from './strings.js';
import {
  consolidatePlan, consolidateRun, consolidateUndo, consolidateUndoable, consolidateCancel,
} from './ipc_bridge.js';
import {
  consolidateRequest, hasDemos, planView, markedDifferent, consolidateProgressView, recycledFollowPairs, movedFiles,
} from './audit_consolidate.js';

/**
 * @param {object} pane  What this needs from auditor_pane.js:
 *   getAudit() → { groups, singles, roots } the current results,
 *   isBusy() an audit or delete is running, isHeld() a capture batch is
 *   running or about to (it plays the demos where they are), setBusy(on) lock
 *   the pane's other controls, showProgress(view) / hideProgress() / setStatus(text),
 *   relocateMoved(pairs) → resolves to how many queue rows followed their demo,
 *   markNotCopies(paths) the copies found to differ from their kept demo,
 *   and onMoved() the results are stale now.
 */
export function createAuditConsolidate({
  getAudit, isBusy = () => false, isHeld = () => false, setBusy = () => {}, showProgress = () => {}, hideProgress = () => {},
  setStatus = () => {}, relocateMoved = () => 0, markNotCopies = () => {}, onMoved = () => {},
}) {
  const toggleBtn = document.querySelector('#audit-consolidate-btn');
  const panel = document.querySelector('#audit-consolidate-panel');
  const destInput = document.querySelector('#audit-consolidate-dest');
  const browseBtn = document.querySelector('#audit-consolidate-browse');
  const gameCb = document.querySelector('#audit-consolidate-game');
  const previewEl = document.querySelector('#audit-consolidate-preview');
  const startBtn = document.querySelector('#audit-consolidate-start');
  const cancelBtn = document.querySelector('#audit-consolidate-cancel');
  const undoBtn = document.querySelector('#audit-consolidate-undo');
  const layoutRadios = () => [...document.querySelectorAll('input[name="audit-consolidate-layout"]')];

  // While a run or its Undo moves demos: `{ kind: 'run' | 'undo', done }`,
  // `done` resolving once it has ended and the queue has followed.
  let working = null;
  const movingListeners = [];
  let ready = false;
  let undoable = null;
  let planSeq = 0;

  const layout = () => layoutRadios().find((r) => r.checked)?.value ?? 'flat';

  function request() {
    const { groups, singles, roots } = getAudit();
    return consolidateRequest({
      groups, singles, roots,
      destination: destInput?.value ?? '',
      layout: layout(),
      includeGameFolders: !!gameCb?.checked,
    });
  }

  function refreshButtons() {
    const busy = isBusy() || !!working;
    if (toggleBtn) toggleBtn.disabled = busy;
    if (browseBtn) browseBtn.disabled = busy;
    if (gameCb) gameCb.disabled = busy;
    layoutRadios().forEach((r) => { r.disabled = busy; });
    if (startBtn) startBtn.disabled = busy || !ready;
    if (cancelBtn) cancelBtn.disabled = !working;
    if (undoBtn) {
      undoBtn.disabled = busy || !undoable;
      undoBtn.title = undoable ? STRINGS.AUDITOR.consolidateUndoTitle(undoable.count, undoable.destination) : '';
    }
  }

  function setPreview(text) {
    if (previewEl) previewEl.textContent = text;
  }

  /// Asks the backend what would happen; a newer ask wins over a slower one.
  async function refreshPreview() {
    ready = false;
    refreshButtons();
    const { groups, singles } = getAudit();
    const seq = ++planSeq;
    if (!hasDemos(groups, singles)) {
      setPreview(STRINGS.AUDITOR.CONSOLIDATE_NEEDS_AUDIT);
      return;
    }
    if (!destInput?.value.trim()) {
      setPreview(STRINGS.AUDITOR.CONSOLIDATE_NEEDS_DEST);
      return;
    }
    setPreview(STRINGS.AUDITOR.CONSOLIDATE_PLANNING);
    try {
      const plan = await consolidatePlan(request());
      if (seq !== planSeq) return;
      const view = planView(plan, markedDifferent(groups));
      ready = view.ready;
      setPreview(view.text);
      if (startBtn) startBtn.dataset.moves = String(plan.moves.length);
    } catch (e) {
      if (seq === planSeq) setPreview(STRINGS.AUDITOR.consolidatePlanFailed(e));
    }
    refreshButtons();
  }

  async function refreshUndoable() {
    try {
      undoable = await consolidateUndoable();
    } catch {
      undoable = null;
    }
    refreshButtons();
  }

  listen('consolidate_progress', (event) => {
    if (working) showProgress(consolidateProgressView(event.payload));
  });

  toggleBtn?.addEventListener('click', () => {
    if (!panel) return;
    panel.hidden = !panel.hidden;
    if (!panel.hidden) {
      refreshPreview();
      refreshUndoable();
    }
  });

  browseBtn?.addEventListener('click', async () => {
    let folder;
    try {
      folder = await pickPath({
        field: 'auditor.consolidate_folder',
        current: destInput?.value,
        directory: true,
        multiple: false,
        title: STRINGS.AUDITOR.CONSOLIDATE_DIALOG_TITLE,
      });
    } catch (err) {
      console.error('Error picking the folder to consolidate into:', err);
      return;
    }
    if (!folder) return;
    if (destInput) destInput.value = Array.isArray(folder) ? folder[0] : folder;
    refreshPreview();
  });
  gameCb?.addEventListener('change', () => refreshPreview());
  layoutRadios().forEach((r) => r.addEventListener('change', () => refreshPreview()));

  function reportFailures(kind, outcome) {
    const failed = [...(outcome.failed ?? []), ...(outcome.recycle_failed ?? [])];
    const text = kind === 'undo' ? STRINGS.AUDITOR.undoFailedToast : STRINGS.AUDITOR.consolidateFailedToast;
    if (failed.length) showToast(text(failed.length, failed[0].error), 'error', 12000);
  }

  function setWorking(next) {
    working = next;
    movingListeners.forEach((listener) => listener(!!working));
  }

  /// While a capture batch, Watch in Game or Test Capture runs or starts, or an update that will close
  /// Studio installs: says why nothing moves, and returns true for the caller to stop.
  function refuseWhileHeld() {
    const updating = isUpdateInstalling();
    if (!updating && !isHeld() && !isTryBusy()) return false;
    showToast(updating ? STRINGS.AUDITOR.CONSOLIDATE_UPDATING : STRINGS.AUDITOR.CONSOLIDATE_HELD, 'info');
    return true;
  }

  async function runJob(kind, job, status, followPairs = () => []) {
    let ended;
    setWorking({ kind, done: new Promise((resolve) => { ended = resolve; }) });
    setBusy(true);
    refreshButtons();
    showProgress(consolidateProgressView({ step: kind === 'undo' ? 'undoing' : 'moving' }));
    try {
      const outcome = await job();
      const queued = await relocateMoved([...movedFiles(outcome), ...followPairs(outcome)]);
      setStatus(status(outcome, queued));
      reportFailures(kind, outcome);
      // A copy with other bytes is a different demo: marked, as the delete does.
      const notCopies = (outcome.recycle_failed ?? []).filter((f) => f.not_a_copy).map((f) => f.path);
      if (notCopies.length) markNotCopies(notCopies);
      if ((outcome.moved?.length ?? 0) + (outcome.recycled?.length ?? 0) > 0) onMoved();
    } catch (e) {
      // ipc_bridge toasts the error.
      setStatus(kind === 'undo' ? STRINGS.AUDITOR.consolidateUndoFailed(e) : STRINGS.AUDITOR.consolidatePlanFailed(e));
    } finally {
      setWorking(null);
      ended();
      hideProgress();
      setBusy(false);
      await refreshUndoable();
      refreshPreview();
    }
  }

  startBtn?.addEventListener('click', async () => {
    if (!ready || working || refuseWhileHeld()) return;
    const n = Number(startBtn.dataset.moves || 0);
    const ok = await themedConfirm(previewEl?.textContent ?? '', {
      title: STRINGS.AUDITOR.CONSOLIDATE_CONFIRM_TITLE,
      confirmLabel: STRINGS.AUDITOR.consolidateConfirmLabel(n),
      footer: STRINGS.AUDITOR.CONSOLIDATE_CONFIRM_FOOTER,
    });
    // The question can stay open for long: a batch or an update may have started since.
    if (!ok || refuseWhileHeld()) return;
    const req = request();
    await runJob('run', () => consolidateRun(req), STRINGS.AUDITOR.consolidatedStatus,
      (outcome) => recycledFollowPairs(req, outcome));
  });

  cancelBtn?.addEventListener('click', async () => {
    cancelBtn.disabled = true;
    setStatus(STRINGS.AUDITOR.CONSOLIDATE_CANCELLING);
    try {
      await consolidateCancel();
    } catch {
      // The job resolves on its own.
    }
  });

  undoBtn?.addEventListener('click', async () => {
    if (!undoable || working || refuseWhileHeld()) return;
    if (!(await themedConfirm(STRINGS.AUDITOR.CONSOLIDATE_UNDO_CONFIRM)) || refuseWhileHeld()) return;
    await runJob('undo', () => consolidateUndo(), STRINGS.AUDITOR.undoneStatus);
  });

  refreshButtons();
  return {
    /// The results changed (a new audit, a delete): the preview follows.
    resultsChanged: () => {
      if (panel && !panel.hidden) refreshPreview();
      else refreshButtons();
    },
    refreshButtons,
    /// Whether demos are being moved now, by a run or its Undo, and which.
    isMovingDemos: () => !!working,
    moveKind: () => working?.kind ?? null,
    /// Calls `listener(moving)` each time a run or an Undo starts or ends.
    onMovingChange: (listener) => { movingListeners.push(listener); },
    /// Stops a run or an Undo after the demo it is on; resolves once it has
    /// ended and the queue has followed.
    stopMoving: async () => {
      if (!working) return;
      const { done } = working;
      await consolidateCancel().catch(() => {}); // logged by ipc_bridge
      await done;
    },
  };
}
