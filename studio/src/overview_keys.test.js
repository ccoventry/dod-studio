import { describe, it, expect, vi } from 'vitest';
import { startOverviewKeys } from './overview_keys.js';

/** The page's edit keys on a page with one `.modal`, shown when `dialogOpen`.
 *  `press` sends a key from a control matching `tag`. */
function page({ dialogOpen = false, editing = true } = {}) {
  let listener = null;
  const dialog = { style: { display: dialogOpen ? 'flex' : 'none' } };
  const doc = {
    addEventListener: (type, fn) => { if (type === 'keydown') listener = fn; },
    querySelectorAll: (sel) => (sel === '.modal' ? [dialog] : []),
  };
  const undo = vi.fn();
  const deleteLabel = vi.fn();
  startOverviewKeys({ doc, isEditing: () => editing, undo, deleteLabel });
  const press = (key, { tag = 'button', ctrlKey = false } = {}) => {
    const preventDefault = vi.fn();
    const target = { closest: (sel) => (sel.split(', ').includes(tag) ? target : null) };
    listener({ key, ctrlKey, metaKey: false, target, preventDefault });
    return preventDefault.mock.calls.length > 0;
  };
  return { press, undo, deleteLabel };
}

describe("the Overviews page's edit keys", () => {
  it('Ctrl+Z takes back an edit and Delete removes the picked label', () => {
    const { press, undo, deleteLabel } = page();
    expect(press('z', { ctrlKey: true })).toBe(true);
    expect(undo).toHaveBeenCalledTimes(1);
    expect(deleteLabel).not.toHaveBeenCalled();
    press('Delete');
    expect(deleteLabel).toHaveBeenCalledTimes(1);
  });

  it('neither edits the map behind an open dialog', () => {
    const { press, undo, deleteLabel } = page({ dialogOpen: true });
    expect(press('z', { ctrlKey: true })).toBe(false);
    press('Delete');
    expect(undo).not.toHaveBeenCalled();
    expect(deleteLabel).not.toHaveBeenCalled();
  });

  it('a text field keeps both keys', () => {
    const { press, undo, deleteLabel } = page();
    expect(press('z', { tag: 'input', ctrlKey: true })).toBe(false);
    press('Delete', { tag: 'input' });
    expect(undo).not.toHaveBeenCalled();
    expect(deleteLabel).not.toHaveBeenCalled();
  });

  it('neither does anything with no map drawn or another page showing', () => {
    const { press, undo, deleteLabel } = page({ editing: false });
    press('z', { ctrlKey: true });
    press('Delete');
    expect(undo).not.toHaveBeenCalled();
    expect(deleteLabel).not.toHaveBeenCalled();
  });
});
