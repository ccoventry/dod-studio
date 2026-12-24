// A dialog that opens takes the keyboard off the page beneath it, so Enter
// can't press the button that opened it a second time.

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({
  filesExist: vi.fn(),
  readProjectFile: vi.fn(),
  writeProjectFile: vi.fn(),
  defaultProjectsDir: vi.fn(),
  takeCaptureStates: vi.fn(async () => []),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn(), pickSaveFile: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ updateStreakVisuals: () => {} }));
vi.mock('./master_pane.js', () => ({ clearCheckedPaths: () => {} }));
vi.mock('./nav.js', () => ({ switchNavTab: () => {} }));
vi.mock('./teams_pane.js', () => ({ refreshTeamsPane: () => {} }));

/** An element that takes the focus as a page's does: only when shown, and a
 *  box only once it has a tabIndex. */
function fakeElement({ box = null, focusable = true } = {}) {
  const el = {
    style: { display: '' },
    classList: { toggle: () => {} },
    addEventListener: () => {},
    after: () => {},
    replaceChildren: () => {},
    append: () => {},
    querySelector: (sel) => (sel === '.modal-content' ? box : null),
    focus: () => {
      if (focusable || el.tabIndex !== undefined) document.activeElement = el;
    },
  };
  return el;
}

const confirmBox = fakeElement({ focusable: false });
const unsavedBox = fakeElement({ focusable: false });
const els = {
  '#themed-confirm-modal': fakeElement({ box: confirmBox }),
  '#themed-confirm-title': fakeElement(),
  '#themed-confirm-message': fakeElement(),
  '#themed-confirm-ok-btn': fakeElement(),
  '#themed-confirm-cancel-btn': fakeElement(),
  '#unsaved-changes-modal': fakeElement({ box: unsavedBox }),
};
globalThis.document = {
  activeElement: null,
  querySelector: (sel) => els[sel] || null,
  createElement: () => fakeElement(),
};
const { initThemedConfirm, themedConfirm } = await import('./themed_confirm.js');
const { createProjectSession } = await import('./project_session.js');
initThemedConfirm();

const pageButton = fakeElement();
beforeEach(() => pageButton.focus());

describe('the keyboard focus when a dialog opens', () => {
  it('goes to a confirm box itself, not to one of its buttons', () => {
    themedConfirm('Delete 3 takes?', { destructive: true });
    expect(document.activeElement).toBe(confirmBox);
    // Reached from code only: Tab goes to the dialog's own controls.
    expect(confirmBox.tabIndex).toBe(-1);
  });

  it('goes to the confirm button where Enter may pick it', () => {
    themedConfirm('Rescan them now?', { focusConfirm: true });
    expect(document.activeElement).toBe(els['#themed-confirm-ok-btn']);
  });

  it('goes to the unsaved-changes prompt', () => {
    createProjectSession({ getDemos: () => [] }).requestUnsavedChangesConfirmation({ closing: true });
    expect(document.activeElement).toBe(unsavedBox);
  });
});
