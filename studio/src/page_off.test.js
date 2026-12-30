import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./info_tooltip.js', () => ({ addTooltip: vi.fn() }));

import { addTooltip } from './info_tooltip.js';
import { drawPageOff, nameOfTab } from './page_off.js';

/** A button with a name, as much of one as drawPageOff and nameOfTab use. */
function fakeButton(name) {
  const parts = [name];
  const textOf = (part) => (typeof part === 'string' ? part : part.textContent);
  const attributes = { title: name };
  return {
    attributes,
    classes: new Set(),
    classList: { add: (added) => { current.classes.add(added); } },
    setAttribute: (key, value) => { attributes[key] = value; },
    removeAttribute: (key) => { delete attributes[key]; },
    append: (...more) => parts.push(...more),
    querySelector: (selector) => parts.find((part) => `.${part.className}` === selector) ?? null,
    get textContent() { return parts.map(textOf).join(''); },
  };
}
let current;

beforeEach(() => {
  vi.stubGlobal('document', { createElement: () => ({}) });
  current = fakeButton('\n  Demo Auditor ');
});
afterEach(() => { vi.unstubAllGlobals(); vi.clearAllMocks(); });

describe('drawPageOff', () => {
  it('greys the button, keeps it in reach of the keyboard, and says why everywhere', () => {
    drawPageOff(current, 'Being tested');
    expect(current.classes).toContain('page-off');
    // Not `disabled`, which would take no focus.
    expect(current.attributes).toEqual({ 'aria-disabled': 'true', 'aria-description': 'Being tested' });
    expect(current.textContent).toMatch(/Demo Auditor\s+disabled$/);
    expect(addTooltip).toHaveBeenCalledWith(current, 'Being tested');
  });
});

describe('nameOfTab', () => {
  it('is the same before and after the tab is switched off', () => {
    expect(nameOfTab(current)).toBe('Demo Auditor');
    drawPageOff(current, 'Being tested');
    expect(nameOfTab(current)).toBe('Demo Auditor');
  });
});
