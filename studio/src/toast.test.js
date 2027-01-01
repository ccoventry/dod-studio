import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

const { logFrontendEvent } = await import('./ipc_bridge.js');
const { showToast, toastLogLine, setClosing } = await import('./toast.js');
const { STRINGS } = await import('./strings.js');

/** Just enough DOM for showToast: elements that take children and styles. */
function fakeElement() {
  return {
    style: {},
    classList: { add() {} },
    children: [],
    // Like the DOM: a parent's text includes its children's.
    ownText: '',
    get textContent() { return this.ownText + this.children.map((c) => c.textContent).join(''); },
    set textContent(value) { this.ownText = String(value); },
    appendChild(child) { this.children.push(child); child.parentNode = this; },
    removeChild(child) { this.children = this.children.filter((c) => c !== child); child.parentNode = null; },
    listeners: {},
    addEventListener(type, fn) { this.listeners[type] = fn; },
    setAttribute() {},
  };
}

describe('toast logging (#873)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    logFrontendEvent.mockClear();
    const body = fakeElement();
    globalThis.document = {
      body,
      querySelector: () => body.children.find((c) => c.id === 'toast-container') || null,
      createElement: () => fakeElement(),
    };
  });

  afterEach(() => {
    vi.useRealTimers();
    delete globalThis.document;
  });

  it('puts the kind and the text on one line', () => {
    expect(toastLogLine('Saved.', 'success')).toBe('[toast success] Saved.');
    expect(toastLogLine('Could not save:\n  disk full\n', 'error')).toBe('[toast error] Could not save: disk full');
    expect(toastLogLine('Plain')).toBe('[toast info] Plain');
  });

  it('logs every toast as it shows, once', () => {
    showToast('Render failed: no ffmpeg', 'error');
    showToast('Copied');
    expect(logFrontendEvent.mock.calls).toEqual([
      ['[toast error] Render failed: no ffmpeg'],
      ['[toast info] Copied'],
    ]);
    vi.runAllTimers();
    expect(logFrontendEvent).toHaveBeenCalledTimes(2);
  });

  it('shows the same text and kind once while it is on screen (#1097)', () => {
    const shown = () => document.querySelector().children.map((t) => `${t.className}: ${t.textContent}`);
    showToast('No takes were deleted.', 'warning');
    showToast('No takes were deleted.', 'warning');
    showToast('No takes were deleted.', 'error');
    expect(shown()).toEqual([
      'toast toast-warning: No takes were deleted.',
      'toast toast-error: No takes were deleted.',
    ]);
    expect(logFrontendEvent).toHaveBeenCalledTimes(2);
    vi.runAllTimers();
    showToast('No takes were deleted.', 'warning');
    expect(shown()).toEqual(['toast toast-warning: No takes were deleted.']);
  });

  it('keeps a sticky toast up until its close button is clicked (#1373)', () => {
    const toast = showToast('A demo is damaged.', 'warning', 0, { sticky: true });
    vi.runAllTimers();
    const container = document.querySelector();
    expect(container.children).toEqual([toast]);
    const close = toast.children.find((c) => c.className === 'toast-close');
    close.listeners.click();
    expect(container.children).toEqual([]);
  });

  it('gives the focus back from its button before its work runs, so a question it opens can too (#2273)', () => {
    const toast = showToast('A demo is damaged.', 'warning', 0, { sticky: true, action: { label: 'Repair', onClick: () => seen.push(document.activeElement) } });
    const container = document.querySelector();
    container.contains = (el) => toast.children.includes(el);
    const seen = [];
    const box = { isConnected: true, focus: () => { document.activeElement = box; } };
    const press = (button) => {
      container.listeners.focusin({ relatedTarget: box });
      document.activeElement = button;
      button.listeners.click();
    };
    press(toast.children[0]);
    expect(seen).toEqual([box]);
    press(toast.children[1]);
    expect(document.activeElement).toBe(box);
    // A list box would open its list; one that has gone takes no focus.
    box.getAttribute = () => 'combobox';
    press(toast.children[1]);
    expect(document.activeElement).toBe(toast.children[1]);
    box.getAttribute = () => null;
    box.isConnected = false;
    press(toast.children[1]);
    expect(document.activeElement).toBe(toast.children[1]);
  });

  it('while Studio closes, an error toast is logged as not shown and other kinds still show (#2012)', () => {
    setClosing(true);
    try {
      expect(showToast('IPC Execution Error: failed to send message to the webview', 'error')).toBeUndefined();
      showToast('Saved.', 'success');
      expect(document.querySelector().children.map((t) => t.className)).toEqual(['toast toast-success']);
      expect(logFrontendEvent.mock.calls).toEqual([
        [`[toast error] IPC Execution Error: failed to send message to the webview ${STRINGS.TOAST_NOT_SHOWN_CLOSING}`],
        ['[toast success] Saved.'],
      ]);
    } finally {
      setClosing(false);
    }
  });

  it('shows error toasts again once a close that failed clears the flag (#2012)', () => {
    setClosing(true);
    setClosing(false);
    showToast('Could not save.', 'error');
    expect(document.querySelector().children.map((t) => t.className)).toEqual(['toast toast-error']);
  });

  it('shows the same sticky toast once while it is on screen (#1835)', () => {
    const first = showToast('Could not cancel the batch.', 'error', 0, { sticky: true });
    const second = showToast('Could not cancel the batch.', 'error', 0, { sticky: true });
    expect(second).toBeUndefined();
    expect(document.querySelector().children).toEqual([first]);
  });
});
