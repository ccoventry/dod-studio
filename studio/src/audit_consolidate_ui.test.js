import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn(async () => true) }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({
  consolidatePlan: vi.fn(),
  consolidateRun: vi.fn(),
  consolidateUndo: vi.fn(),
  consolidateUndoable: vi.fn(async () => ({ count: 1, destination: 'F:\\All' })),
  consolidateCancel: vi.fn(async () => {}),
}));

const { createAuditConsolidate } = await import('./audit_consolidate_ui.js');
const { consolidateUndo, consolidateCancel } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');
const { themedConfirm } = await import('./themed_confirm.js');
const { setTryBusy } = await import('./watch_in_game_logic.js');
const { setUpdateInstalling } = await import('./update_install_state.js');
const { STRINGS } = await import('./strings.js');

/** The page's controls, each with what the module uses of an element. */
function page() {
  const els = new Map();
  const element = (selector) => {
    if (!els.has(selector)) {
      const handlers = {};
      els.set(selector, {
        dataset: {},
        hidden: true,
        value: '',
        addEventListener: (type, handler) => { handlers[type] = handler; },
        click: () => handlers.click?.(),
      });
    }
    return els.get(selector);
  };
  vi.stubGlobal('document', { querySelector: element, querySelectorAll: () => [] });
  return element;
}

const outcome = (over = {}) => ({ moved: [], failed: [], recycled: [], recycle_failed: [], cancelled: false, ...over });

/** Consolidate with its panel open and an Undo to offer. */
async function openPane(over = {}) {
  const $ = page();
  const pane = createAuditConsolidate({ getAudit: () => ({ groups: [], singles: [], roots: [] }), ...over });
  $('#audit-consolidate-btn').click();
  await vi.waitFor(() => expect($('#audit-consolidate-undo').disabled).toBe(false));
  return { pane, clickUndo: () => $('#audit-consolidate-undo').click() };
}

beforeEach(() => {
  vi.clearAllMocks();
  setTryBusy(false);
  setUpdateInstalling(false);
});

describe('Consolidate and its Undo while they move demos (#872)', () => {
  it('stopMoving asks for the stop, and resolves only once the queue has followed', async () => {
    let finish;
    consolidateUndo.mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
    const order = [];
    const { pane, clickUndo } = await openPane({ relocateMoved: async () => { await null; order.push('queue followed'); return 1; } });
    pane.onMovingChange((moving) => order.push(moving));
    clickUndo();
    await vi.waitFor(() => expect(pane.moveKind()).toBe('undo'));
    const stopped = pane.stopMoving().then(() => order.push('stopped'));
    await vi.waitFor(() => expect(consolidateCancel).toHaveBeenCalledOnce());
    finish(outcome({ cancelled: true }));
    await stopped;
    expect(order).toEqual([true, 'queue followed', false, 'stopped']);
    expect(pane.isMovingDemos()).toBe(false);
  });

  it('does not start while a Watch in Game or Test Capture is starting', async () => {
    const { clickUndo } = await openPane();
    setTryBusy(true);
    clickUndo();
    await vi.waitFor(() => expect(showToast).toHaveBeenCalledWith(STRINGS.AUDITOR.CONSOLIDATE_HELD, 'info'));
    expect(consolidateUndo).not.toHaveBeenCalled();
  });

  it('does not start while an update installs, not even one begun behind the question', async () => {
    const { clickUndo } = await openPane();
    themedConfirm.mockImplementationOnce(async () => { setUpdateInstalling(true); return true; });
    clickUndo();
    await vi.waitFor(() => expect(showToast).toHaveBeenCalledWith(STRINGS.AUDITOR.CONSOLIDATE_UPDATING, 'info'));
    clickUndo();
    await vi.waitFor(() => expect(showToast).toHaveBeenCalledTimes(2));
    expect(themedConfirm).toHaveBeenCalledOnce();
    expect(consolidateUndo).not.toHaveBeenCalled();
  });

  it('a failed Undo says what could not be put back', async () => {
    consolidateUndo.mockResolvedValueOnce(outcome({ failed: [{ path: 'F:\\a.dem', error: 'Not put back: F:\\a.dem: why' }] }));
    const { clickUndo } = await openPane();
    clickUndo();
    await vi.waitFor(() => expect(showToast).toHaveBeenCalled());
    expect(showToast.mock.calls[0][0]).toBe('1 demo could not be put back. Not put back: F:\\a.dem: why');
  });
});
