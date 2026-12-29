import { describe, it, expect, vi, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { readShowTestDemos, applyShowTestDemos, startShowTestDemos } from './test_demos_setting.js';

/** A stand-in checkbox that runs its change listener on `change()`. */
function stubBox(checked) {
  let onChange = null;
  const box = {
    checked,
    addEventListener: (type, fn) => { if (type === 'change') onChange = fn; },
    change() { onChange?.(); },
  };
  vi.stubGlobal('document', { querySelector: (sel) => (sel === '#config-show-test-demos' ? box : null) });
  return box;
}

describe('Show Test Demos (#2135)', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('starts unticked on the page, and stays off for a settings file from before it', () => {
    const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
    expect(html).toMatch(/<input type="checkbox" id="config-show-test-demos" \/>/);
    const box = stubBox(true);
    applyShowTestDemos(undefined);
    expect(box.checked).toBe(false);
  });

  it('shows the loaded value and saves the settings when the box changes, then says so', async () => {
    const box = stubBox(false);
    applyShowTestDemos(true);
    expect(box.checked).toBe(true);
    const steps = [];
    const persist = vi.fn(async () => { steps.push('saved'); });
    startShowTestDemos({ persist, onSaved: () => steps.push('told') });
    box.checked = false;
    box.change();
    await vi.waitFor(() => expect(steps).toEqual(['saved', 'told']));
    expect(persist).toHaveBeenCalledTimes(1);
    expect(readShowTestDemos()).toBe(false);
  });

  it('saves the last loaded value when the box is not on the page', () => {
    stubBox(false);
    applyShowTestDemos(true);
    vi.stubGlobal('document', { querySelector: () => null });
    expect(readShowTestDemos()).toBe(true);
  });
});
