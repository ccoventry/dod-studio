// The Render Batch Interrupted dialog is answered only by Recover or Discard:
// it holds the keyboard while it is open, keeps the toasts' buttons off, and
// nothing else (Escape, a click beside the box) closes it.

import { readFileSync } from 'node:fs';
import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./dialog_focus.js', () => ({ takeDialogFocus: vi.fn(), returnDialogFocus: vi.fn() }));

import { takeDialogFocus, returnDialogFocus } from './dialog_focus.js';
import { askRenderRecovery, RECOVERY_ANSWER } from './render_recovery_prompt.js';

function fakeElement() {
  const listeners = {};
  return {
    style: { display: 'none' },
    textContent: '',
    addEventListener: (type, fn) => { (listeners[type] ||= []).push(fn); },
    removeEventListener: (type, fn) => { listeners[type] = (listeners[type] || []).filter((f) => f !== fn); },
    fire: (type, init = {}) => [...(listeners[type] || [])].forEach((fn) => fn({ type, ...init })),
    listenerCount: (type) => (listeners[type] || []).length,
  };
}

let els;
let bodyClasses;
beforeEach(() => {
  vi.clearAllMocks();
  els = Object.fromEntries([
    '#render-recovery-modal', '#render-recovery-recover-btn', '#render-recovery-discard-btn',
    '#render-recovery-source', '#render-recovery-completed', '#render-recovery-pending',
  ].map((sel) => [sel, fakeElement()]));
  bodyClasses = new Set();
  vi.stubGlobal('document', {
    querySelector: (sel) => els[sel] || null,
    body: { classList: { add: (c) => bodyClasses.add(c), remove: (c) => bodyClasses.delete(c) } },
  });
});

const SUMMARY = { source_folder: 'D:\\captures', completed_count: 3, pending_count: 2 };
const modal = () => els['#render-recovery-modal'];
const recoverBtn = () => els['#render-recovery-recover-btn'];
const discardBtn = () => els['#render-recovery-discard-btn'];

describe('askRenderRecovery', () => {
  it('shows the batch, takes the keyboard into the dialog and keeps the toasts\' buttons off', () => {
    askRenderRecovery(SUMMARY);
    expect(modal().style.display).toBe('flex');
    expect(els['#render-recovery-source'].textContent).toBe('D:\\captures');
    expect(els['#render-recovery-completed'].textContent).toBe('3');
    expect(els['#render-recovery-pending'].textContent).toBe('2');
    expect(takeDialogFocus).toHaveBeenCalledWith(modal());
    expect(bodyClasses.has('render-recovery-open')).toBe(true);
  });

  it('answers Recover on the Recover button, closes and gives the keyboard back', async () => {
    const answer = askRenderRecovery(SUMMARY);
    recoverBtn().fire('click');
    await expect(answer).resolves.toBe(RECOVERY_ANSWER.RECOVER);
    expect(modal().style.display).toBe('none');
    expect(returnDialogFocus).toHaveBeenCalledWith(modal());
    expect(bodyClasses.has('render-recovery-open')).toBe(false);
  });

  it('answers Discard on the Discard button', async () => {
    const answer = askRenderRecovery(SUMMARY);
    discardBtn().fire('click');
    await expect(answer).resolves.toBe(RECOVERY_ANSWER.DISCARD);
    expect(modal().style.display).toBe('none');
  });

  it('stays open, unanswered, on Escape and on a click beside the box', async () => {
    let settled = false;
    askRenderRecovery(SUMMARY).then(() => { settled = true; });
    modal().fire('click');
    modal().fire('keydown', { key: 'Escape' });
    await Promise.resolve();
    expect(settled).toBe(false);
    expect(modal().style.display).toBe('flex');
    expect(returnDialogFocus).not.toHaveBeenCalled();
  });

  it('keeps the focus where it is on a press beside the box, and leaves one inside it alone', () => {
    askRenderRecovery(SUMMARY);
    const press = (target) => {
      const preventDefault = vi.fn();
      modal().fire('mousedown', { target, currentTarget: modal(), preventDefault });
      return preventDefault;
    };
    expect(press(modal())).toHaveBeenCalledTimes(1);
    expect(press(discardBtn())).not.toHaveBeenCalled();
  });

  it('takes its listeners off once answered, so a second press does nothing', async () => {
    const answer = askRenderRecovery(SUMMARY);
    discardBtn().fire('click');
    await answer;
    expect(recoverBtn().listenerCount('click')).toBe(0);
    expect(discardBtn().listenerCount('click')).toBe(0);
    expect(modal().listenerCount('mousedown')).toBe(0);
  });

  it('names an unknown source folder rather than leaving it blank', () => {
    askRenderRecovery({ ...SUMMARY, source_folder: '' });
    expect(els['#render-recovery-source'].textContent).not.toBe('');
  });

  it('shows nothing and answers null on a page without the dialog', async () => {
    delete els['#render-recovery-modal'];
    await expect(askRenderRecovery(SUMMARY)).resolves.toBeNull();
    expect(takeDialogFocus).not.toHaveBeenCalled();
    expect(bodyClasses.size).toBe(0);
  });
});

describe('the page around the dialog', () => {
  const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');

  it("keeps the toasts' buttons from being pressed while it is open", () => {
    expect(read('./styles.css')).toMatch(/body\.render-recovery-open #toast-container \{\s*pointer-events: none;/);
  });

  it('has Discard in red, as other buttons that throw work away (part of #2273)', () => {
    expect(read('../index.html')).toContain('<button id="render-recovery-discard-btn" class="danger-btn"');
  });

  it('is a modal dialog with a name and a description for a screen reader', () => {
    const html = read('../index.html');
    const box = html.slice(html.indexOf('id="render-recovery-modal"'), html.indexOf('<h2', html.indexOf('id="render-recovery-modal"')));
    expect(box).toContain('role="dialog"');
    expect(box).toContain('aria-modal="true"');
    expect(box).toContain('data-str-aria-label="RENDER_RECOVERY_MODAL.DIALOG_LABEL"');
    for (const id of box.match(/aria-describedby="([^"]+)"/)[1].split(' ')) expect(html).toContain(`id="${id}"`);
  });
});
