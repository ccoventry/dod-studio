// A dialog that opens takes the keyboard off the page beneath it, so Enter
// can't press the button that opened it a second time, keeps Tab while it is
// open and gives the focus back as it closes.

import { readFileSync } from 'node:fs';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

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

/** An element that takes the focus as a page's does, only when shown and, for
 *  a dialog's box, only once it has a tabIndex. The element it leaves hears
 *  `change` first when it holds an edit (`edited`). */
function fakeElement({ box = null, controls = [], focusable = true } = {}) {
  const listeners = {};
  const classes = new Set();
  const el = {
    style: { display: '' },
    classList: { toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)), contains: (name) => classes.has(name) },
    isConnected: true,
    parent: null,
    addEventListener: (type, fn) => { (listeners[type] ||= []).push(fn); },
    fire: (type) => (listeners[type] || []).forEach((fn) => fn({ target: el })),
    after: () => {},
    replaceChildren: () => {},
    append: () => {},
    querySelector: (sel) => (sel === '.modal-content' ? box : null),
    querySelectorAll: () => controls,
    contains: (other) => other === el || other === box || controls.includes(other),
    getClientRects: () => (el.style.display === 'none' || el.parent?.style.display === 'none' ? [] : [{}]),
    focus: () => {
      if (!focusable && el.tabIndex === undefined) return;
      const left = document.activeElement;
      document.activeElement = el;
      if (left?.edited) {
        left.edited = false;
        left.fire('change');
      }
    },
  };
  for (const inside of [box, ...controls]) if (inside) inside.parent = el;
  return el;
}

const confirmBox = fakeElement({ focusable: false });
const unsavedBox = fakeElement({ focusable: false });
const ok = fakeElement();
const cancel = fakeElement();
const save = fakeElement();
const discard = fakeElement();
const cancelClose = fakeElement();
const confirmModal = fakeElement({ box: confirmBox, controls: [ok, cancel] });
const unsavedModal = fakeElement({ box: unsavedBox, controls: [save, discard, cancelClose] });
const els = {
  '#themed-confirm-modal': confirmModal,
  '#themed-confirm-title': fakeElement(),
  '#themed-confirm-message': fakeElement(),
  '#themed-confirm-ok-btn': ok,
  '#themed-confirm-cancel-btn': cancel,
  '#unsaved-changes-modal': unsavedModal,
  '#unsaved-changes-save-btn': save,
  '#unsaved-changes-discard-btn': discard,
  '#unsaved-changes-cancel-btn': cancelClose,
};
globalThis.document = {
  activeElement: null,
  body: fakeElement(),
  querySelector: (sel) => els[sel] || null,
  createElement: () => fakeElement(),
};
// The window's own listeners, as `[type, fn]`; adding one twice keeps one.
let windowListeners = [];
globalThis.window = {
  addEventListener: (type, fn) => {
    if (!windowListeners.some(([t, f]) => t === type && f === fn)) windowListeners.push([type, fn]);
  },
  removeEventListener: (type, fn) => { windowListeners = windowListeners.filter(([t, f]) => t !== type || f !== fn); },
};
// styles.css draws a themed confirm over the unsaved-changes prompt, unless the prompt
// opened over it.
const promptAt = (el) => (el.classList?.contains('over-question') ? '1110' : '1070');
globalThis.getComputedStyle = (el) => ({ zIndex: el.zIndex ?? (el === confirmModal ? '1100' : promptAt(el)) });
const { initThemedConfirm, isThemedConfirmOpen, themedConfirm } = await import('./themed_confirm.js');
const { createProjectSession } = await import('./project_session.js');
const { closeOnEscape, closeOnEscapeWhileOpen, focusableFromCode, takeDialogFocus, returnDialogFocus } = await import('./dialog_focus.js');
initThemedConfirm();
const session = createProjectSession({ getDemos: () => [] });

/** A key event as it reaches the window's listeners; tells whether one of
 *  them kept the page and the browser from it. */
function key(type, name, extra = {}) {
  let swallowed = false;
  let stoppedHere = false;
  const e = {
    type,
    key: name,
    shiftKey: false,
    repeat: false,
    stopPropagation: () => {},
    stopImmediatePropagation: () => { stoppedHere = true; },
    preventDefault: () => { swallowed = true; },
    ...extra,
  };
  for (const [t, fn] of [...windowListeners]) {
    if (t !== type) continue;
    fn(e);
    if (stoppedHere) break;
  }
  return swallowed;
}

const pageButton = fakeElement();
beforeEach(() => {
  // Whatever the last test left open.
  cancel.fire('click');
  cancelClose.fire('click');
  key('keyup', 'Enter');
  pageButton.style.display = '';
  pageButton.isConnected = true;
  pageButton.focus();
});

describe('the keyboard focus when a dialog opens', () => {
  it('goes to a confirm box itself, not to one of its buttons', () => {
    themedConfirm('Delete 3 takes?', { destructive: true });
    expect(document.activeElement).toBe(confirmBox);
    // Reached from code only: Tab goes to the dialog's own controls.
    expect(confirmBox.tabIndex).toBe(-1);
  });

  it('goes to the confirm button where Enter may pick it', () => {
    themedConfirm('Rescan them now?', { focusConfirm: true });
    expect(document.activeElement).toBe(ok);
  });

  it('goes to the unsaved-changes prompt', () => {
    session.requestUnsavedChangesConfirmation({ closing: true });
    expect(document.activeElement).toBe(unsavedBox);
  });

  it('goes to the unsaved-changes prompt that opens over a confirm, and back to the confirm', () => {
    themedConfirm('Delete 3 takes?');
    session.requestUnsavedChangesConfirmation({ closing: true });
    expect(document.activeElement).toBe(unsavedBox);
    cancelClose.focus();
    key('keydown', 'Tab');
    expect(document.activeElement).toBe(save);
    cancelClose.fire('click');
    expect(document.activeElement).toBe(confirmBox);
    cancel.fire('click');
    expect(document.activeElement).toBe(pageButton);
  });

  it('goes to a confirm that opens over the prompt, and back to the prompt', () => {
    session.requestUnsavedChangesConfirmation({ closing: true });
    themedConfirm('Save a copy instead?');
    expect(document.activeElement).toBe(confirmBox);
    cancel.fire('click');
    expect(document.activeElement).toBe(unsavedBox);
    cancelClose.fire('click');
    expect(document.activeElement).toBe(pageButton);
  });

  it('stays in the prompt while the confirm beneath is drawn again with more in it', () => {
    themedConfirm('Remove 2 copies?', { replacedAnswer: null });
    session.requestUnsavedChangesConfirmation({ closing: true });
    themedConfirm('Remove 3 copies?', { replacedAnswer: null, redraw: true });
    expect(unsavedModal.classList.contains('over-question')).toBe(true);
    expect(document.activeElement).toBe(unsavedBox);
  });

  it('leaves a field whose change handler finds the dialog open and can answer it', async () => {
    for (const [open, isOpen, answer] of [
      [() => themedConfirm('Close?'), isThemedConfirmOpen, cancel],
      [() => session.requestUnsavedChangesConfirmation(), () => unsavedModal.style.display === 'flex', cancelClose],
    ]) {
      const field = fakeElement();
      field.edited = true;
      const seen = [];
      field.addEventListener('change', () => {
        seen.push(isOpen());
        answer.fire('click');
      });
      field.focus();
      expect(await open()).toBe(false);
      expect(seen).toEqual([true]);
    }
  });
});

describe('the keyboard focus when a dialog closes', () => {
  it('goes back to the control that had it', async () => {
    const answer = themedConfirm('Delete 3 takes?');
    ok.focus();
    ok.fire('click');
    expect(await answer).toBe(true);
    expect(document.activeElement).toBe(pageButton);
    for (const button of [cancelClose, discard]) {
      session.requestUnsavedChangesConfirmation();
      button.focus();
      button.fire('click');
      expect(document.activeElement).toBe(pageButton);
    }
  });

  it('goes back past a question that replaced another', () => {
    themedConfirm('Delete 3 takes?');
    ok.focus();
    themedConfirm('Rescan them now?');
    cancel.fire('click');
    expect(document.activeElement).toBe(pageButton);
  });

  it('goes back to the prompt button that opened a question over it', () => {
    session.requestUnsavedChangesConfirmation();
    save.focus();
    themedConfirm('Save a copy instead?');
    cancel.fire('click');
    expect(document.activeElement).toBe(save);
  });

  it('goes to the prompt beneath when the button there that opened it is disabled or gone', () => {
    for (const lose of [() => { save.disabled = true; }, () => { save.isConnected = false; }]) {
      session.requestUnsavedChangesConfirmation();
      save.focus();
      themedConfirm('Save a copy instead?');
      lose();
      cancel.fire('click');
      expect(document.activeElement).toBe(unsavedBox);
      save.disabled = false;
      save.isConnected = true;
      cancelClose.fire('click');
    }
  });

  it('goes to the control drawn again in the prompt beneath, in place of the one that opened it (#2273)', () => {
    session.requestUnsavedChangesConfirmation();
    save.focus();
    themedConfirm('Save a copy instead?', { returnTo: () => discard });
    save.isConnected = false;
    cancel.fire('click');
    expect(document.activeElement).toBe(discard);
    save.isConnected = true;
  });

  it('is not sent to a control that has gone or is hidden', () => {
    for (const hide of [() => { pageButton.isConnected = false; }, () => { pageButton.style.display = 'none'; }]) {
      themedConfirm('Remove the demo?');
      hide();
      cancel.fire('click');
      expect(document.activeElement).toBe(confirmBox);
      pageButton.isConnected = true;
      pageButton.style.display = '';
      pageButton.focus();
    }
  });

  it('is left alone where something else has taken it', () => {
    themedConfirm('Remove the demo?');
    const other = fakeElement();
    other.focus();
    cancel.fire('click');
    expect(document.activeElement).toBe(other);
  });

  it("a held Enter's repeats press nothing until it is let go", () => {
    themedConfirm('Delete 3 takes?');
    cancel.focus();
    cancel.fire('click');
    expect(key('keydown', 'Enter', { repeat: true })).toBe(true);
    expect(key('keydown', 'ArrowDown', { repeat: true })).toBe(false);
    expect(key('keydown', 'Enter', { repeat: true })).toBe(true);
    key('keyup', 'Enter');
    expect(key('keydown', 'Enter')).toBe(false);
    expect(windowListeners).toEqual([]);
  });
  it("a held Esc's repeats reach no dialog beneath until it is let go", () => {
    themedConfirm('Delete 3 takes?');
    expect(key('keydown', 'Escape')).toBe(true);
    expect(isThemedConfirmOpen()).toBe(false);
    const stopPropagation = vi.fn();
    expect(key('keydown', 'Escape', { repeat: true, stopPropagation })).toBe(true);
    expect(stopPropagation).toHaveBeenCalled();
    key('keyup', 'Escape');
    expect(key('keydown', 'Escape')).toBe(false);
    expect(windowListeners).toEqual([]);
  });
});

describe('a press beside a question (#2273)', () => {
  const press = (target) => key('mousedown', undefined, { target });

  it('on the dark area leaves the focus on its button', () => {
    themedConfirm('Capture the rest?');
    expect(press(confirmModal)).toBe(true);
    // In the box the browser's own rules hold: a text box takes the focus.
    expect(press(ok)).toBe(false);
    expect(press(confirmBox)).toBe(false);
    cancel.fire('click');
    expect(press(confirmModal)).toBe(false);
  });
});

// What's new, Report a problem, Find by Player, Take pictures and the running game question.
describe('Esc in a window with a Close button (#2273)', () => {
  const [low, high] = ['1000', '1000'].map((zIndex) => Object.assign(fakeElement({ box: fakeElement() }), { zIndex }));
  low.compareDocumentPosition = () => 4; // `high` follows it in the page
  high.compareDocumentPosition = () => 2;
  const closed = [];
  let listeners = [];
  const esc = (extra = {}) => {
    let stopped = false;
    const e = { key: 'Escape', repeat: false, defaultPrevented: false, stopImmediatePropagation: () => { stopped = true; }, ...extra };
    for (const fn of listeners) if (!stopped) fn(e);
  };

  beforeEach(() => {
    closed.length = 0;
    listeners = [];
    document.addEventListener = (type, fn) => listeners.push(fn);
    document.querySelectorAll = () => [low, high, confirmModal];
    for (const [name, modal] of Object.entries({ high, low })) {
      modal.style.display = 'flex';
      closeOnEscape(modal, () => {
        modal.style.display = 'none';
        closed.push(name);
      });
    }
  });
  afterEach(() => {
    delete document.addEventListener;
    delete document.querySelectorAll;
  });

  it('closes the one on top, one window a press', () => {
    esc();
    expect(closed).toEqual(['high']);
    esc();
    expect(closed).toEqual(['high', 'low']);
    esc();
    expect(closed).toEqual(['high', 'low']);
  });

  it('is not theirs under a question, held down, or taken by a control inside', () => {
    themedConfirm('Delete 3 takes?');
    esc();
    cancel.fire('click');
    esc({ repeat: true });
    esc({ defaultPrevented: true });
    expect(closed).toEqual([]);
  });

  it('is the key of a window made as it opens too, until it closes, and no window beneath hears it', () => {
    const made = Object.assign(fakeElement({ box: fakeElement() }), { zIndex: '1001' });
    document.querySelectorAll = () => [low, high, made];
    const stop = closeOnEscapeWhileOpen(made, () => {
      made.style.display = 'none';
      closed.push('made');
      stop();
    });
    const stopImmediatePropagation = vi.fn();
    key('keydown', 'Escape', { stopImmediatePropagation });
    expect(closed).toEqual(['made']);
    expect(stopImmediatePropagation).toHaveBeenCalled();
    expect(windowListeners).toEqual([]);
  });
});

describe('Tab while a dialog is open', () => {
  const tab = (shiftKey = false) => key('keydown', 'Tab', { shiftKey });

  it('goes round the controls, both ways', () => {
    themedConfirm('Delete 3 takes?');
    cancel.focus();
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(ok);
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(cancel);
    // Between two of them the browser moves it.
    expect(tab(true)).toBe(false);
  });

  it('goes from the box to the last control backwards, and on by itself forwards', () => {
    session.requestUnsavedChangesConfirmation();
    expect(tab()).toBe(false);
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(cancelClose);
  });

  it('comes back in from the page, and passes over a hidden button', () => {
    themedConfirm('One of each was added.', { hideCancel: true });
    pageButton.focus();
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(ok);
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(ok);
  });

  it('is the page\'s again once the dialog has closed', () => {
    themedConfirm('Delete 3 takes?');
    cancel.fire('click');
    expect(tab()).toBe(false);
  });
});

describe('Tab in a dialog with tick boxes (the moved-demos list, part of #2273)', () => {
  const tab = (shiftKey = false) => key('keydown', 'Tab', { shiftKey });
  // querySelectorAll finds only the kinds of control the selector names.
  const tick = Object.assign(fakeElement(), { tag: 'input' });
  const use = Object.assign(fakeElement(), { tag: 'button' });
  const box = fakeElement({ focusable: false });
  const list = fakeElement({ box, controls: [tick, use] });
  list.querySelectorAll = (sel) => [tick, use].filter((c) => sel.includes(c.tag));
  list.zIndex = '999';

  it('stops at a dropdown and a text box too', () => {
    const kind = Object.assign(fakeElement(), { tag: 'select' });
    const note = Object.assign(fakeElement(), { tag: 'textarea' });
    const form = fakeElement({ box: fakeElement({ focusable: false }), controls: [kind, use, note] });
    form.querySelectorAll = (sel) => [kind, use, note].filter((c) => sel.includes(c.tag));
    takeDialogFocus(form, note);
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(kind);
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(note);
    returnDialogFocus(form);
  });

  it('goes round to the first tick box, and back from it to the last button', () => {
    takeDialogFocus(list, use);
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(tick);
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(use);
    returnDialogFocus(list);
  });
});

// Look again greys itself out while it looks, and the toast button that opens
// Find Moved Videos' list is gone once it is pressed: the focus still comes
// back to something (#2420).
describe('the keyboard focus when what opened a dialog is disabled or gone', () => {
  const box = fakeElement({ focusable: false });
  const use = fakeElement();
  const list = fakeElement({ box, controls: [use] });
  list.zIndex = '999';
  const fallback = fakeElement();
  const close = () => {
    list.style.display = 'none';
    returnDialogFocus(list);
    list.style.display = '';
  };

  beforeEach(() => {
    vi.useFakeTimers();
    pageButton.disabled = false;
    fallback.style.display = '';
  });
  afterEach(() => {
    vi.useRealTimers();
    pageButton.disabled = false;
  });

  it('waits for a disabled opener to be enabled again, then gives it the focus', () => {
    pageButton.disabled = true;
    takeDialogFocus(list, use);
    close();
    expect(document.activeElement).toBe(use);
    document.activeElement = document.body;
    vi.advanceTimersByTime(1000);
    expect(document.activeElement).toBe(document.body);
    pageButton.disabled = false;
    vi.advanceTimersByTime(100);
    expect(document.activeElement).toBe(pageButton);
  });

  it('goes to returnTo when the opener had already lost the focus to the page', () => {
    document.activeElement = document.body;
    takeDialogFocus(list, use, { returnTo: () => [null, fallback] });
    close();
    expect(document.activeElement).toBe(fallback);
  });

  it("a question goes back to the button that asked, greyed out before it and enabled after the answer (#2608)", () => {
    pageButton.disabled = true;
    document.activeElement = document.body;
    themedConfirm('Close it and start again?', { returnTo: () => pageButton });
    cancel.fire('click');
    document.activeElement = document.body;
    pageButton.disabled = false;
    vi.advanceTimersByTime(100);
    expect(document.activeElement).toBe(pageButton);
  });

  it("goes to returnTo's first one on screen when the opener has gone", () => {
    const hidden = fakeElement();
    hidden.style.display = 'none';
    takeDialogFocus(list, use, { returnTo: () => [hidden, fallback] });
    pageButton.isConnected = false;
    close();
    expect(document.activeElement).toBe(fallback);
  });

  it('moves to returnTo when the disabled opener goes while it waits', () => {
    pageButton.disabled = true;
    takeDialogFocus(list, use, { returnTo: () => fallback });
    close();
    document.activeElement = document.body;
    pageButton.isConnected = false;
    vi.advanceTimersByTime(100);
    expect(document.activeElement).toBe(fallback);
  });

  it('stops waiting once something else has the focus, or a dialog opens', () => {
    pageButton.disabled = true;
    takeDialogFocus(list, use);
    close();
    const other = fakeElement();
    other.focus();
    pageButton.disabled = false;
    vi.advanceTimersByTime(500);
    expect(document.activeElement).toBe(other);

    pageButton.focus();
    pageButton.disabled = true;
    takeDialogFocus(list, use);
    close();
    document.activeElement = document.body;
    themedConfirm('Delete 3 takes?');
    pageButton.disabled = false;
    vi.advanceTimersByTime(500);
    expect(document.activeElement).toBe(confirmBox);
  });

  // A window that opens from code without taking the focus (Needs
  // attention, the Analyzer's demo choice) leaves it on the page: the wait
  // stops, so Enter meant for that window can't press the opener behind it.
  it('stops waiting once a window is on screen, even one that took no focus', () => {
    pageButton.disabled = true;
    takeDialogFocus(list, use);
    close();
    document.activeElement = document.body;
    const needsAttention = fakeElement();
    document.querySelectorAll = (sel) => (sel === '.modal' ? [needsAttention] : []);
    try {
      pageButton.disabled = false;
      vi.advanceTimersByTime(500);
      expect(document.activeElement).toBe(document.body);
    } finally {
      delete document.querySelectorAll;
    }
  });

  // A confirm opened from inside the list takes over the list's way back
  // when the list closes first (#2420).
  it("hands the list's returnTo to a dialog opened over it", () => {
    document.activeElement = document.body;
    takeDialogFocus(list, use, { returnTo: () => fallback });
    themedConfirm('Delete 3 takes?');
    close();
    expect(document.activeElement).toBe(confirmBox);
    cancel.fire('click');
    expect(document.activeElement).toBe(fallback);
  });

  it('gives up after a minute', () => {
    pageButton.disabled = true;
    takeDialogFocus(list, use);
    close();
    document.activeElement = document.body;
    vi.advanceTimersByTime(61000);
    pageButton.disabled = false;
    vi.advanceTimersByTime(1000);
    expect(document.activeElement).toBe(document.body);
  });
});

// The windows of one layer lie in page order, whichever opened first.
describe('a window that opens beneath another (#2273)', () => {
  const [beneath, over] = [0, 1].map(() => {
    const field = fakeElement();
    return Object.assign(fakeElement({ box: fakeElement({ focusable: false }), controls: [field] }), { zIndex: '1000', field });
  });
  beneath.compareDocumentPosition = () => 4; // `over` follows it in the page
  over.compareDocumentPosition = () => 2;

  it('leaves the keyboard in the one on top, and gets it once that closes', () => {
    takeDialogFocus(over, over.field);
    takeDialogFocus(beneath);
    expect(document.activeElement).toBe(over.field);
    expect(key('keydown', 'Tab')).toBe(true);
    expect(document.activeElement).toBe(over.field);
    returnDialogFocus(over);
    expect(document.activeElement).not.toBe(over.field);
    expect(beneath.contains(document.activeElement)).toBe(true);
    returnDialogFocus(beneath);
  });

  it('still gives the focus back to its own button once both have closed', () => {
    const start = fakeElement();
    const gone = Object.assign(fakeElement(), { isConnected: false });
    document.activeElement = gone;
    takeDialogFocus(over, over.field);
    takeDialogFocus(beneath, null, { returnTo: () => start });
    returnDialogFocus(over);
    returnDialogFocus(beneath);
    expect(document.activeElement).toBe(start);
  });
});

describe('Tab with a dialog drawn over these that keeps its own', () => {
  it.each([['1200', false], ['1000', true]])('at z-index %s: taken by this one is %s', (zIndex, taken) => {
    themedConfirm('Delete 3 takes?');
    const over = Object.assign(fakeElement(), { zIndex, hasAttribute: (name) => name === 'data-keeps-tab' });
    document.activeElement = Object.assign(fakeElement(), { closest: () => over });
    expect(key('keydown', 'Tab')).toBe(taken);
  });
});

// Setup and the update window never take the focus from code, and lie in the
// same layer as Needs attention, over it.
describe('Tab with a plain window opened over a dialog (#2273)', () => {
  const tab = (shiftKey = false) => key('keydown', 'Tab', { shiftKey });
  const inDialog = fakeElement();
  const dialog = Object.assign(fakeElement({ box: fakeElement({ focusable: false }), controls: [inDialog] }), { zIndex: '1000' });
  const [first, last] = [fakeElement(), fakeElement()];
  const plain = Object.assign(fakeElement({ controls: [first, last] }), { zIndex: '1000' });
  first.closest = () => plain;
  last.closest = () => plain;
  afterEach(() => returnDialogFocus(dialog));

  it('goes round in the window, not behind it', () => {
    dialog.compareDocumentPosition = () => 4; // the window follows the dialog
    takeDialogFocus(dialog, inDialog);
    last.focus();
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(first);
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(last);
  });

  it('comes into the window from the page, where opening it left the focus', () => {
    dialog.compareDocumentPosition = () => 4;
    document.querySelectorAll = () => [dialog, plain];
    try {
      takeDialogFocus(dialog, inDialog);
      pageButton.focus();
      expect(tab()).toBe(true);
      expect(document.activeElement).toBe(first);
    } finally {
      delete document.querySelectorAll;
    }
  });

  it('comes into it over a dialog in a lower layer too (the moved-demos list)', () => {
    dialog.zIndex = '999';
    takeDialogFocus(dialog, inDialog);
    last.focus();
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(first);
    dialog.zIndex = '1000';
  });

  it('counts a radio group as one stop, its picked one', () => {
    const radio = (checked) => Object.assign(fakeElement(), { type: 'radio', name: 'kind', checked, closest: () => plain });
    const [bug, idea] = [radio(false), radio(true)];
    plain.querySelectorAll = () => [bug, idea, last];
    dialog.compareDocumentPosition = () => 4;
    takeDialogFocus(dialog, inDialog);
    idea.focus();
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(last);
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(idea);
    plain.querySelectorAll = () => [first, last];
  });

  it('comes to the dialog from a window that lies beneath it', () => {
    dialog.compareDocumentPosition = () => 2;
    takeDialogFocus(dialog, inDialog);
    last.focus();
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(inDialog);
  });
});

describe('something made focusable from code only', () => {
  const table = () => Object.assign(fakeElement(), {
    removeAttribute: vi.fn(function remove() { this.tabIndex = undefined; }), removeEventListener: vi.fn(),
  });

  it('stays so while the app itself is left, and not once the focus goes elsewhere', () => {
    const el = focusableFromCode(table());
    el.focus();
    el.fire('blur'); // Alt+Tab: the page still has it as its focused element.
    expect(el.tabIndex).toBe(-1);
    pageButton.focus();
    el.fire('blur');
    expect(el.tabIndex).toBeUndefined();
  });

  it('is left as it is while hidden, which takes no focus', () => {
    const el = table();
    el.style.display = 'none';
    expect(focusableFromCode(el)).toBe(el);
    expect(el.tabIndex).toBeUndefined();
  });
});

describe('what a screen reader is told', () => {
  const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');

  it.each(['themed-confirm-modal', 'unsaved-changes-modal', 'clear-all-modal'])('#%s is a dialog named by its title and described by its message', (id) => {
    const box = html.split(`<div id="${id}"`)[1].match(/<div class="modal-content"[^>]*>/)[0];
    expect(box).toContain('role="dialog"');
    expect(box).toContain('aria-modal="true"');
    const ids = [...box.matchAll(/aria-(?:labelledby|describedby)="([^"]+)"/g)].flatMap((m) => m[1].split(' '));
    expect(ids.length).toBeGreaterThan(1);
    for (const named of ids) expect(html).toContain(`id="${named}"`);
  });

  it.each([
    'queue-attention-modal', 'find-by-player-modal', 'whats-new-modal', 'report-modal', 'process-detector-modal', 'take-sheet-modal',
    'setting-values-modal', 'render-error-log-modal', 'update-modal',
  ])('#%s is a dialog named by its heading (#2273)', (id) => {
    const inside = html.split(`<div id="${id}"`)[1];
    const box = inside.match(/<div class="modal-content[^>]*>/)[0];
    expect(box).toContain('role="dialog"');
    expect(box).toContain('aria-modal="true"');
    expect(inside.match(/<h2 id="([^"]+)"/)[1]).toBe(box.match(/aria-labelledby="([^"]+)"/)[1]);
  });
});
